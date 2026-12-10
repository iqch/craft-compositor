#![forbid(unsafe_code)]

//! Filesystem adapters for the three-node ComposeCraft prototype.
//! Reader exposes raster metadata separately from ROI pixels. Writer accepts
//! stripes; JPEG encoding is finalized once all rows are available.

use composition_core::{AlphaMode, Graph, NodeId, NodeOp, Pixel, PreparedGraph, RasterFormat, SampleFormat};
use composition_node_api::{Channel, ExternalSink, ExternalSource, Packet, Raster, RenderRequest, RASTER_CHANNEL};
use image::{DynamicImage, ImageBuffer, ImageFormat, Rgba};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::io::Cursor;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;


type FrameKey = (NodeId, i32);

fn path_format(path: &Path) -> Result<ImageFormat, String> {
    match path.extension().and_then(|value| value.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => Ok(ImageFormat::Png),
        "jpg" | "jpeg" => Ok(ImageFormat::Jpeg),
        "bmp" => Ok(ImageFormat::Bmp),
        "tif" | "tiff" => Ok(ImageFormat::Tiff),
        "tga" => Ok(ImageFormat::Tga),
        "webp" => Ok(ImageFormat::WebP),
        "exr" => Ok(ImageFormat::OpenExr),
        _ => Err(format!("unsupported raster file format: {}", path.display())),
    }
}

pub fn source_path(template: &str, frame: i32) -> Result<PathBuf, String> {
    let expanded = if let Some(suffix) = template.strip_prefix("$PHC_DOCPATH") {
        let directory = std::env::var_os("PHC_DOCPATH").ok_or("$PHC_DOCPATH is unavailable until the PhotoCraft document is saved")?;
        PathBuf::from(directory).join(suffix.trim_start_matches(|character| character == '/' || character == '\\')).to_string_lossy().to_string()
    } else { template.to_owned() };
    let normalized = expanded.replace("%V", "left").replace("%v", "l");
    if let Some(first) = normalized.find('#') {
        let count = normalized[first..].chars().take_while(|character| *character == '#').count();
        let padded = format!("{frame:0width$}", width = count);
        return Ok(PathBuf::from(format!("{}{}{}", &normalized[..first], padded, &normalized[first + count..])));
    }
    if let Some(first) = normalized.find('%') {
        let tail = &normalized[first + 1..];
        let digits = tail.chars().take_while(char::is_ascii_digit).count();
        if tail[digits..].starts_with('d') {
            let width = if digits == 0 { 1 } else { tail[..digits].parse::<usize>().map_err(|error| error.to_string())?.min(12) };
            return Ok(PathBuf::from(format!("{}{}{}", &normalized[..first], format!("{frame:0width$}"), &tail[digits + 1..])));
        }
    }
    Ok(PathBuf::from(normalized))
}

#[derive(Clone)]
struct DecodedRaster {
    dimensions: [u32; 2],
    pixels: Arc<[Pixel]>,
    source_sample_format: SampleFormat,
}

impl DecodedRaster {
    fn from_svg(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|error| format!("SVG Reader {}: {error}", path.display()))?;
        if bytes.len() > 16 * 1024 * 1024 { return Err("SVG Reader source exceeds 16 MiB".into()); }
        let options = resvg::usvg::Options::default();
        let tree = resvg::usvg::Tree::from_data(&bytes, &options).map_err(|error| format!("SVG Reader {}: {error}", path.display()))?;
        let size = tree.size().to_int_size();
        let dimensions = [size.width(), size.height()];
        if dimensions[0] == 0 || dimensions[1] == 0 || dimensions[0] > 16384 || dimensions[1] > 16384 || (dimensions[0] as u64 * dimensions[1] as u64) > 16_777_216 {
            return Err("SVG Reader dimensions exceed safe raster budget".into());
        }
        let mut pixmap = resvg::tiny_skia::Pixmap::new(dimensions[0], dimensions[1]).ok_or("SVG Reader cannot allocate pixmap")?;
        resvg::render(&tree, resvg::tiny_skia::Transform::identity(), &mut pixmap.as_mut());
        let pixels = pixmap.data().chunks_exact(4).map(|rgba| {
            let alpha = rgba[3] as f32 / 255.0;
            if alpha <= 0.0 { return Pixel { rgba: [0.0; 4] }; }
            let mut linear = [0.0; 4];
            for i in 0..3 {
                let srgb = (rgba[i] as f32 / 255.0 / alpha).clamp(0.0, 1.0);
                linear[i] = if srgb <= 0.04045 { srgb / 12.92 } else { ((srgb + 0.055) / 1.055).powf(2.4) };
            }
            linear[3] = alpha;
            Pixel::from_straight(linear)
        }).collect::<Vec<_>>().into();
        Ok(Self { dimensions, pixels, source_sample_format: SampleFormat::Unsigned8 })
    }

    fn from_image(image: DynamicImage) -> Self {
        let source_sample_format = match image.color() {
            image::ColorType::L16 | image::ColorType::La16 | image::ColorType::Rgb16 | image::ColorType::Rgba16 => SampleFormat::Unsigned16,
            image::ColorType::Rgb32F | image::ColorType::Rgba32F => SampleFormat::Float32,
            _ => SampleFormat::Unsigned8,
        };
        let rgba = image.to_rgba32f();
        let dimensions = [rgba.width(), rgba.height()];
        let pixels = rgba.pixels().map(|pixel| {
            let mut values = pixel.0;
            if source_sample_format != SampleFormat::Float32 {
                for value in &mut values[..3] {
                    *value = if *value <= 0.04045 { *value / 12.92 } else { ((*value + 0.055) / 1.055).powf(2.4) };
                }
            }
            Pixel::from_straight(values)
        }).collect::<Vec<_>>().into();
        Self { dimensions, pixels, source_sample_format }
    }

    fn region(&self, request: RenderRequest) -> Result<Raster, String> {
        let [width, height] = self.dimensions;
        let region = request.region;
        let count = (region.width as usize).checked_mul(region.height as usize).ok_or("Reader ROI pixel count overflow")?;
        let mut pixels = vec![Pixel::from_straight([0.0, 0.0, 0.0, 0.0]); count];
        if region.x < width && region.y < height {
            let copy_width = region.width.min(width - region.x) as usize;
            let copy_height = region.height.min(height - region.y) as usize;
            for row in 0..copy_height {
                let source = (region.y as usize + row) * width as usize + region.x as usize;
                let target = row * region.width as usize;
                pixels[target..target + copy_width].copy_from_slice(&self.pixels[source..source + copy_width]);
            }
        }
        Raster::new(region, pixels)
    }
}

const READER_CACHE_LIMIT: usize = 256 * 1024 * 1024;
const READER_CACHE_FRAMES: usize = 8;

struct ReaderCacheEntry {
    raster: Arc<DecodedRaster>,
    modified: Option<SystemTime>,
    file_size: u64,
    bytes: usize,
}

#[derive(Default)]
struct ReaderCache {
    entries: HashMap<PathBuf, ReaderCacheEntry>,
    recent: VecDeque<PathBuf>,
    used_bytes: usize,
}

impl ReaderCache {
    fn forget(&mut self, path: &Path) {
        if let Some(old) = self.entries.remove(path) { self.used_bytes = self.used_bytes.saturating_sub(old.bytes); }
        self.recent.retain(|cached| cached != path);
    }

    fn lookup(&mut self, path: &Path, modified: Option<SystemTime>, file_size: u64) -> Option<Arc<DecodedRaster>> {
        if self.entries.get(path).is_some_and(|entry| entry.modified != modified || entry.file_size != file_size) { self.forget(path); }
        let raster = self.entries.get(path).map(|entry| Arc::clone(&entry.raster))?;
        self.recent.retain(|cached| cached != path);
        self.recent.push_back(path.to_path_buf());
        Some(raster)
    }

    fn insert(&mut self, path: PathBuf, modified: Option<SystemTime>, file_size: u64, raster: Arc<DecodedRaster>) {
        self.forget(&path);
        let bytes = raster.pixels.len().saturating_mul(std::mem::size_of::<Pixel>());
        if bytes > READER_CACHE_LIMIT { return; }
        while self.used_bytes.saturating_add(bytes) > READER_CACHE_LIMIT || self.entries.len() >= READER_CACHE_FRAMES {
            let Some(old) = self.recent.pop_front() else { break; };
            if let Some(old) = self.entries.remove(&old) { self.used_bytes = self.used_bytes.saturating_sub(old.bytes); }
        }
        self.used_bytes += bytes;
        self.recent.push_back(path.clone());
        self.entries.insert(path, ReaderCacheEntry { raster, modified, file_size, bytes });
    }
}

fn reader_cache() -> &'static Mutex<ReaderCache> {
    static CACHE: OnceLock<Mutex<ReaderCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(ReaderCache::default()))
}

static READER_EPOCH: AtomicU64 = AtomicU64::new(0);
type DecodeFlights = Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>;

fn decode_flight(path: &Path) -> Arc<Mutex<()>> {
    static FLIGHTS: OnceLock<DecodeFlights> = OnceLock::new();
    let mut flights = FLIGHTS.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    if flights.len() >= 128 { flights.retain(|_, value| value.strong_count() != 0); }
    if let Some(existing) = flights.get(path).and_then(Weak::upgrade) { return existing; }
    let created = Arc::new(Mutex::new(()));
    flights.insert(path.to_path_buf(), Arc::downgrade(&created));
    created
}

pub struct FileSource {
    graph: Arc<Graph>,
}

impl FileSource {
    pub fn new(graph: Arc<Graph>) -> Self {
        Self { graph }
    }

    pub fn clear(&self) {
        let mut cache = reader_cache().lock().unwrap_or_else(|error| error.into_inner());
        READER_EPOCH.fetch_add(1, Ordering::AcqRel);
        *cache = ReaderCache::default();
    }

    fn path(&self, node: NodeId, frame: i32) -> Result<PathBuf, String> {
        let source = self.graph.node(node).ok_or_else(|| format!("missing Reader {node}"))?;
        let NodeOp::Read { filename, .. } = &source.op else { return Err(format!("node {node} is not a file Reader")); };
        let path = source_path(filename, frame)?;
        if !path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("svg")) { path_format(&path)?; }
        Ok(path)
    }

    fn load_path(&self, path: &Path) -> Result<Arc<DecodedRaster>, String> {
        let flight = decode_flight(path);
        let _flight = flight.lock().unwrap_or_else(|e| e.into_inner());
        let metadata = std::fs::metadata(path).map_err(|error| format!("Reader {}: {error}", path.display()))?;
        let modified = metadata.modified().ok();
        let file_size = metadata.len();
        let epoch = {
            let mut cache = reader_cache().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(raster) = cache.lookup(path, modified, file_size) { return Ok(raster); }
            READER_EPOCH.load(Ordering::Acquire)
        };
        let decoded = if path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("svg")) {
            Arc::new(DecodedRaster::from_svg(path)?)
        } else {
            let mut reader = image::ImageReader::open(path).map_err(|error| format!("Reader {}: {error}", path.display()))?;
            reader.set_format(path_format(path)?);
            let image = reader.decode().map_err(|error| format!("Reader {}: {error}", path.display()))?;
            Arc::new(DecodedRaster::from_image(image))
        };
        let after = std::fs::metadata(path).map_err(|error| format!("Reader {}: {error}", path.display()))?;
        if after.modified().ok() != modified || after.len() != file_size { return Err(format!("Reader {} changed during decode", path.display())); }
        let mut cache = reader_cache().lock().unwrap_or_else(|e| e.into_inner());
        if READER_EPOCH.load(Ordering::Acquire) == epoch { cache.insert(path.to_path_buf(), modified, file_size, Arc::clone(&decoded)); }
        Ok(decoded)
    }

    fn load(&self, node: NodeId, frame: i32) -> Result<Arc<DecodedRaster>, String> {
        self.load_path(&self.path(node, frame)?)
    }
}

impl ExternalSource for FileSource {
    fn supports_parallel_roi(&self) -> bool { true }
    fn for_graph(&self, graph: Arc<Graph>) -> Option<Arc<dyn ExternalSource>> { Some(Arc::new(Self::new(graph))) }

    fn describe_raster(&self, node: NodeId) -> Result<Option<RasterFormat>, String> {
        let frame = match self.graph.node(node) {
            Some(node) => match &node.op {
                NodeOp::Read { first_frame, .. } => *first_frame,
                _ => return Ok(None),
            },
            None => return Err(format!("missing Reader {node}")),
        };
        let path = self.path(node, frame)?;
        let cached = {
            let metadata = std::fs::metadata(&path).map_err(|error| format!("Reader metadata {}: {error}", path.display()))?;
            reader_cache().lock().unwrap_or_else(|error| error.into_inner()).lookup(&path, metadata.modified().ok(), metadata.len())
        };
        let (dimensions, sample_format) = if let Some(decoded) = cached {
            (decoded.dimensions, Some(decoded.source_sample_format))
        } else if path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("svg")) {
            let decoded = self.load_path(&path)?;
            (decoded.dimensions, Some(decoded.source_sample_format))
        } else {
            let mut reader = image::ImageReader::open(&path).map_err(|e| format!("Reader metadata {}: {e}", path.display()))?;
            let file_format = path_format(&path)?;
            reader.set_format(file_format);
            let (width, height) = reader.into_dimensions().map_err(|e| format!("Reader metadata {}: {e}", path.display()))?;
            ([width, height], if file_format == ImageFormat::OpenExr { Some(SampleFormat::Float32) } else { None })
        };
        let mut format = RasterFormat::rgba32f(Some(dimensions));
        format.source_sample_format = sample_format;
        format.pixel_aspect_ratio = Some(1.0);
        format.alpha_mode = AlphaMode::Premultiplied;
        Ok(Some(format))
    }

    fn read(&self, node: NodeId, request: RenderRequest) -> Result<Option<Packet>, String> {
        let decoded = self.load(node, request.frame)?;
        let mut packet = Packet::new();
        packet.insert(RASTER_CHANNEL, Channel::Raster(decoded.region(request)?))?;
        Ok(Some(packet))
    }
}

struct OutputFrame {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    float_rgba: Option<Vec<f32>>,
    rows_written: Vec<bool>,
    crop_bounds: Option<[u32; 4]>,
}

impl OutputFrame {
    fn new(width: u32, height: u32, hdr: bool) -> Result<Self, String> {
        let count = (width as usize).checked_mul(height as usize).and_then(|p| p.checked_mul(4)).ok_or("Writer allocation overflow")?;
        Ok(Self { width, height, rgba: if hdr { Vec::new() } else { vec![0; count] }, float_rgba: if hdr { Some(vec![0.0; count]) } else { None }, rows_written: vec![false; height as usize], crop_bounds: None })
    }

    fn add(&mut self, request: RenderRequest, raster: &Raster) -> Result<(), String> {
        let roi = request.region;
        if roi.x != 0 || roi.width != self.width || roi.y.checked_add(roi.height).is_none_or(|end| end > self.height) {
            return Err("file Writer accepts complete rows within its output canvas".into());
        }
        if raster.region != roi {
            return Err("file Writer requires exact ROI raster boundaries".into());
        }
        for row in 0..roi.height as usize {
            let base = ((roi.y as usize + row) * self.width as usize) * 4;
            for (x, pixel) in raster.pixels[row * roi.width as usize..(row + 1) * roi.width as usize].iter().enumerate() {
                let rgba = pixel.straight();
                if let Some(linear) = &mut self.float_rgba {
                    linear[base + x * 4..base + x * 4 + 4].copy_from_slice(&rgba);
                } else {
                    for channel in 0..4 {
                        let value = rgba[channel].clamp(0.0, 1.0);
                        let encoded = if channel == 3 { value } else if value <= 0.0031308 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 };
                        self.rgba[base + x * 4 + channel] = (encoded * 255.0).round() as u8;
                    }
                }
            }
            self.rows_written[roi.y as usize + row] = true;
        }
        Ok(())
    }

    fn encoded(self, format: ImageFormat) -> Result<EncodedFrame, String> {
        let width = self.width;
        let height = self.height;
        let image = if format == ImageFormat::OpenExr {
            let floats = self.float_rgba.ok_or("missing floating-point Writer buffer")?;
            let pixels: ImageBuffer<Rgba<f32>, Vec<f32>> = ImageBuffer::from_raw(width, height, floats).ok_or("EXR Writer size mismatch")?;
            DynamicImage::ImageRgba32F(pixels)
        } else if format == ImageFormat::Tiff {
            let floats = self.float_rgba.ok_or("missing 16-bit TIFF Writer buffer")?;
            let encoded = floats.chunks_exact(4).flat_map(|pixel| {
                std::array::from_fn::<u16, 4, _>(|channel| {
                    let linear = pixel[channel].clamp(0.0, 1.0);
                    let value = if channel == 3 { linear } else if linear <= 0.0031308 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 };
                    (value * 65535.0).round() as u16
                })
            }).collect::<Vec<_>>();
            let pixels: ImageBuffer<Rgba<u16>, Vec<u16>> = ImageBuffer::from_raw(width, height, encoded).ok_or("TIFF Writer size mismatch")?;
            DynamicImage::ImageRgba16(pixels)
        } else if format == ImageFormat::Jpeg {
            let rgb = self.rgba.chunks_exact(4).flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect();
            DynamicImage::ImageRgb8(image::RgbImage::from_raw(width, height, rgb).ok_or("JPEG Writer size mismatch")?)
        } else {
            DynamicImage::ImageRgba8(image::RgbaImage::from_raw(width, height, self.rgba).ok_or("Writer image size mismatch")?)
        };
        let mut buffer = Cursor::new(Vec::new());
        image.write_to(&mut buffer, format).map_err(|error| format!("encode memory Writer: {error}"))?;
        Ok(EncodedFrame { bytes: buffer.into_inner(), width, height, mime_type: memory_mime(format) })
    }

    fn complete(&self) -> bool {
        self.rows_written.iter().all(|written| *written)
    }

    fn cropped(self) -> Result<Self, String> {
        let Some([left, top, right, bottom]) = self.crop_bounds else { return Ok(self); };
        if left >= right || top >= bottom || right > self.width || bottom > self.height { return Err("Writer received invalid crop bounds".into()); }
        let mut output = Self::new(right - left, bottom - top, self.float_rgba.is_some())?;
        for y in top..bottom {
            let start = ((y as usize * self.width as usize) + left as usize) * 4;
            let end = start + output.width as usize * 4;
            if let (Some(source), Some(destination)) = (self.float_rgba.as_ref(), output.float_rgba.as_mut()) {
                let target = (y - top) as usize * output.width as usize * 4;
                destination[target..target + output.width as usize * 4].copy_from_slice(&source[start..end]);
            } else {
                let target = (y - top) as usize * output.width as usize * 4;
                output.rgba[target..target + output.width as usize * 4].copy_from_slice(&self.rgba[start..end]);
            }
        }
        output.rows_written.fill(true);
        Ok(output)
    }
}

/// Collects successful scanline writes and commits the image when all rows
/// have arrived. The execution context is enforced by PacketExecutor.
/// JPEG's encoder cannot be fed a random-access ROI, so both formats currently
/// write the final file at completion rather than a partially valid file.
pub struct FileSink {
    prepared: PreparedGraph,
    frames: Mutex<HashMap<FrameKey, OutputFrame>>,
}

impl FileSink {
    pub fn new(prepared: &PreparedGraph) -> Self {
        Self { prepared: prepared.clone(), frames: Mutex::new(HashMap::new()) }
    }
}

impl ExternalSink for FileSink {
    fn begin_frame(&self, node: NodeId, frame: i32) -> Result<(), String> {
        self.abort_frame(node, frame);
        Ok(())
    }

    fn abort_frame(&self, node: NodeId, frame: i32) {
        self.frames.lock().unwrap_or_else(|e| e.into_inner()).remove(&(node, frame));
    }

    fn write(&self, node: NodeId, request: RenderRequest, packet: &Packet) -> Result<(), String> {
        let Some((template, image_format, finished)) = collect_writer_stripe(&self.prepared, &self.frames, node, request, packet)? else { return Ok(()); };
        let filename = source_path(&template, request.frame)?;
        let width = finished.width;
        let height = finished.height;
        if let Some(parent) = filename.parent().filter(|dir| !dir.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| format!("create Writer directory: {e}"))?;
        }
        if image_format == ImageFormat::OpenExr {
            let floats = finished.float_rgba.ok_or("missing floating-point Writer buffer")?;
            let image: ImageBuffer<Rgba<f32>, Vec<f32>> = ImageBuffer::from_raw(width, height, floats).ok_or("EXR Writer size mismatch")?;
            return DynamicImage::ImageRgba32F(image).save_with_format(&filename, image_format).map_err(|error| format!("Writer {}: {error}", filename.display()));
        }
        if image_format == ImageFormat::Tiff {
            let floats = finished.float_rgba.ok_or("missing 16-bit TIFF Writer buffer")?;
            let encoded = floats.chunks_exact(4).flat_map(|pixel| {
                std::array::from_fn::<u16, 4, _>(|channel| {
                    let linear = pixel[channel].clamp(0.0, 1.0);
                    let value = if channel == 3 { linear } else if linear <= 0.0031308 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 };
                    (value * 65535.0).round() as u16
                })
            }).collect::<Vec<_>>();
            let image: ImageBuffer<Rgba<u16>, Vec<u16>> = ImageBuffer::from_raw(width, height, encoded).ok_or("TIFF Writer size mismatch")?;
            return DynamicImage::ImageRgba16(image).save_with_format(&filename, image_format).map_err(|error| format!("Writer {}: {error}", filename.display()));
        }
        let (buffer, color) = if image_format == ImageFormat::Jpeg {
            let rgb = finished.rgba.chunks_exact(4).flat_map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect::<Vec<_>>();
            (rgb, image::ColorType::Rgb8)
        } else { (finished.rgba, image::ColorType::Rgba8) };
        image::save_buffer_with_format(&filename, &buffer, width, height, color, image_format).map_err(|error| format!("Writer {}: {error}", filename.display()))
    }
}


pub struct EncodedFrame {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub mime_type: &'static str,
}

fn memory_mime(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Png => "image/png",
        ImageFormat::Jpeg => "image/jpeg",
        ImageFormat::Bmp => "image/bmp",
        ImageFormat::WebP => "image/webp",
        ImageFormat::Tiff => "image/tiff",
        ImageFormat::Tga => "image/x-tga",
        ImageFormat::OpenExr => "image/x-exr",
        _ => "application/octet-stream",
    }
}

pub struct MemorySink {
    prepared: PreparedGraph,
    frames: Mutex<HashMap<FrameKey, OutputFrame>>,
    completed: Mutex<HashMap<FrameKey, EncodedFrame>>,
}

impl MemorySink {
    pub fn new(prepared: &PreparedGraph) -> Self {
        Self { prepared: prepared.clone(), frames: Mutex::new(HashMap::new()), completed: Mutex::new(HashMap::new()) }
    }

    pub fn take(&self, node: NodeId, frame: i32) -> Option<EncodedFrame> {
        self.completed.lock().unwrap_or_else(|error| error.into_inner()).remove(&(node, frame))
    }
}

impl ExternalSink for MemorySink {
    fn begin_frame(&self, node: NodeId, frame: i32) -> Result<(), String> {
        self.abort_frame(node, frame);
        Ok(())
    }

    fn abort_frame(&self, node: NodeId, frame: i32) {
        self.frames.lock().unwrap_or_else(|error| error.into_inner()).remove(&(node, frame));
        self.completed.lock().unwrap_or_else(|error| error.into_inner()).remove(&(node, frame));
    }

    fn write(&self, node: NodeId, request: RenderRequest, packet: &Packet) -> Result<(), String> {
        let finished = collect_writer_stripe(&self.prepared, &self.frames, node, request, packet)?;
        if let Some((_, format, output)) = finished {
            let encoded = output.encoded(format)?;
            self.completed.lock().unwrap_or_else(|error| error.into_inner()).insert((node, request.frame), encoded);
        }
        Ok(())
    }
}

fn collect_writer_stripe(prepared: &PreparedGraph, frames: &Mutex<HashMap<FrameKey, OutputFrame>>, node: NodeId, request: RenderRequest, packet: &Packet) -> Result<Option<(String, ImageFormat, OutputFrame)>, String> {
    let writer = prepared.graph.resolved_operation(node, request.frame, &prepared.context_node_at(request.frame)?)?;
    let NodeOp::Write { filename, format, force_resolution, .. } = &writer else { return Err(format!("node {node} is not a Writer")); };
    let image_format = path_format(Path::new(filename))?;
    let [width, height] = if *force_resolution {
        format.as_ref().and_then(|value| value.dimensions).unwrap_or([request.canvas.0, request.canvas.1])
    } else {
        packet.raster_info().and_then(|info| info.format.dimensions).ok_or_else(|| format!("Writer {node} requires raster info with dimensions when Force resolution is disabled"))?
    };
    if request.canvas != (width, height) {
        return Err(format!("Writer output size {width}x{height} differs from prepared canvas {}x{}", request.canvas.0, request.canvas.1));
    }
    let raster = packet.raster(RASTER_CHANNEL)?;
    let mut guard = frames.lock().unwrap_or_else(|error| error.into_inner());
    let key = (node, request.frame);
    let frame = guard.entry(key).or_insert(OutputFrame::new(width, height, matches!(image_format, ImageFormat::OpenExr | ImageFormat::Tiff))?);
    let crop = packet.raster_info().and_then(|info| info.crop_bounds);
    if frame.rows_written.iter().any(|written| *written) && frame.crop_bounds != crop { return Err("Writer crop bounds changed between stripes".into()); }
    frame.crop_bounds = crop;
    frame.add(request, raster)?;
    if !frame.complete() { return Ok(None); }
    let finished = guard.remove(&key).ok_or("Writer output vanished")?.cropped()?;
    Ok(Some((filename.clone(), image_format, finished)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use composition_core::{BoundaryMode, Graph, RenderSettings};
    use composition_node_api::{Region, RenderRequest};

    #[test]
    fn reader_decode_cache_survives_new_filesource_and_detects_file_replacement() {
        let path = std::env::temp_dir().join(format!("composecraft-reader-cache-{}-{}.png", std::process::id(), composition_node_api::DirtyStamp::now(0).timestamp_unix_ns));
        image::RgbaImage::from_pixel(2, 2, image::Rgba([150, 20, 30, 255])).save(&path).unwrap();
        let mut graph = Graph::new();
        let reader = graph.add(NodeOp::Read { filename: path.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let graph = Arc::new(graph);
        let first = FileSource::new(Arc::clone(&graph));
        let decoded_a = first.load(reader, 1).unwrap();
        let second = FileSource::new(Arc::clone(&graph));
        let decoded_b = second.load(reader, 1).unwrap();
        assert!(Arc::ptr_eq(&decoded_a, &decoded_b));
        image::RgbaImage::from_pixel(4, 3, image::Rgba([5, 200, 9, 255])).save(&path).unwrap();
        let decoded_c = second.load(reader, 1).unwrap();
        assert!(!Arc::ptr_eq(&decoded_b, &decoded_c));
        assert_eq!(decoded_c.dimensions, [4, 3]);
        assert_eq!(second.describe_raster(reader).unwrap().unwrap().dimensions, Some([4, 3]));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn reader_decode_cache_has_a_bounded_frame_count() {
        let mut cache = ReaderCache::default();
        let raster = Arc::new(DecodedRaster { dimensions: [1, 1], pixels: vec![Pixel::from_straight([0.0, 0.0, 0.0, 1.0])].into(), source_sample_format: SampleFormat::Unsigned8 });
        for index in 0..READER_CACHE_FRAMES + 3 {
            cache.insert(PathBuf::from(format!("frame-{index}")), None, 1, Arc::clone(&raster));
        }
        assert_eq!(cache.entries.len(), READER_CACHE_FRAMES);
        assert!(!cache.entries.contains_key(Path::new("frame-0")));
        assert!(cache.used_bytes <= READER_CACHE_LIMIT);
    }

    #[test]
    fn hashed_frame_path_and_extensions() {
        assert_eq!(source_path("scene.####.png", 23).unwrap(), PathBuf::from("scene.0023.png"));
        assert_eq!(source_path("single.jpg", 6).unwrap(), PathBuf::from("single.jpg"));
        assert_eq!(path_format(Path::new("test.JPG")).unwrap(), ImageFormat::Jpeg);
        assert_eq!(path_format(Path::new("test.exr")).unwrap(), ImageFormat::OpenExr);
    }

    #[test]
    fn png_reader_and_scanline_writer() {
        let test_path = std::env::temp_dir().join(format!("composecraft-io-{}-{}.png", std::process::id(), composition_node_api::DirtyStamp::now(1).timestamp_unix_ns));
        let mut graph = Graph::new();
        let read = graph.add(NodeOp::Read { filename: test_path.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
        let write = graph.add(NodeOp::Write { filename: test_path.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, frame_increment: 1, format: None, force_resolution: true, roi_rows: 1, delay: 0 , border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: true }, "Write").unwrap();
        let prepared = PreparedGraph::new(graph.clone(), RenderSettings::for_output(write, 2, 2)).unwrap();
        let sink = FileSink::new(&prepared);
        let roi = Region { x: 0, y: 0, width: 2, height: 1 };
        let mut packet = Packet::new();
        packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(roi, vec![Pixel::from_straight([1.0, 0.0, 0.0, 1.0]); 2]).unwrap())).unwrap();
        sink.write(write, RenderRequest { region: roi, frame: 1, canvas: (2, 2) }, &packet).unwrap();
        assert!(!test_path.exists());
        let roi2 = Region { y: 1, ..roi };
        let mut packet2 = Packet::new();
        packet2.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(roi2, vec![Pixel::from_straight([0.0, 1.0, 0.0, 1.0]); 2]).unwrap())).unwrap();
        sink.write(write, RenderRequest { region: roi2, frame: 1, canvas: (2, 2) }, &packet2).unwrap();
        assert!(test_path.exists());
        let reader = FileSource::new(Arc::new(graph));
        assert_eq!(reader.describe_raster(read).unwrap().unwrap().dimensions, Some([2, 2]));
        let packet = reader.read(read, RenderRequest { region: roi2, frame: 1, canvas: (2, 2) }).unwrap().unwrap();
        assert_eq!(packet.raster(RASTER_CHANNEL).unwrap().pixels[0].straight(), [0.0, 1.0, 0.0, 1.0]);
        let _ = std::fs::remove_file(test_path);
    }
    #[test]
    fn supported_formats_roundtrip_through_scanline_writer_and_reader() {
        let formats = [("png", ImageFormat::Png), ("jpg", ImageFormat::Jpeg), ("bmp", ImageFormat::Bmp), ("tga", ImageFormat::Tga), ("webp", ImageFormat::WebP), ("tif", ImageFormat::Tiff), ("tiff", ImageFormat::Tiff), ("exr", ImageFormat::OpenExr)];
        for (index, (extension, encoding)) in formats.into_iter().enumerate() {
            let token = composition_node_api::DirtyStamp::now(index as u64 + 10).timestamp_unix_ns;
            let path = std::env::temp_dir().join(format!("composecraft-format-{}-{token}.{extension}", std::process::id()));
            let mut graph = Graph::new();
            let read = graph.add(NodeOp::Read { filename: path.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "Read").unwrap();
            let write = graph.add(NodeOp::Write { filename: path.to_string_lossy().into_owned(), first_frame: 1, last_frame: 1, frame_increment: 1, format: None, force_resolution: true, roi_rows: 1, delay: 0, border: composition_core::FitBorderMode::Color, interpolation: composition_core::InterpolationMode::Bilinear , renderable: true }, "Write").unwrap();
            let prepared = PreparedGraph::new(graph.clone(), RenderSettings::for_output(write, 3, 2)).unwrap();
            let sink = FileSink::new(&prepared);
            let color = if encoding == ImageFormat::OpenExr { [1.5, 0.25, 0.75, 1.0] } else { [0.25, 0.5, 0.75, 1.0] };
            for y in 0..2 {
                let region = Region { x: 0, y, width: 3, height: 1 };
                let mut packet = Packet::new();
                packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(region, vec![Pixel::from_straight(color); 3]).unwrap())).unwrap();
                sink.write(write, RenderRequest { region, frame: 1, canvas: (3, 2) }, &packet).unwrap();
                assert_eq!(path.exists(), y == 1);
            }
            let source = FileSource::new(Arc::new(graph));
            let description = source.describe_raster(read).unwrap().unwrap();
            assert_eq!(description.dimensions, Some([3, 2]));
            assert_eq!(path_format(&path).unwrap(), encoding);
            let decoded = source.load(read, 1).unwrap();
            assert_eq!(decoded.dimensions, [3, 2]);
            let actual = decoded.pixels[0].straight();
            let tolerance = if encoding == ImageFormat::OpenExr { 0.003 } else if encoding == ImageFormat::Jpeg { 0.05 } else { 0.025 };
            for channel in 0..4 { assert!((actual[channel] - color[channel]).abs() < tolerance, "{extension} channel {channel}: expected {}, got {}", color[channel], actual[channel]); }
            if encoding == ImageFormat::Tiff { assert_eq!(decoded.source_sample_format, SampleFormat::Unsigned16); }
            if encoding == ImageFormat::OpenExr { assert_eq!(decoded.source_sample_format, SampleFormat::Float32); }
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn svg_reader_describes_and_reads_partial_roi() {
        let token = composition_node_api::DirtyStamp::now(412).timestamp_unix_ns;
        let path = std::env::temp_dir().join(format!("composecraft-svg-{}-{token}.svg", std::process::id()));
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="3"><rect width="4" height="3" fill="#ff0000" /></svg>"##;
        std::fs::write(&path, svg).unwrap();
        let mut graph = Graph::new();
        let id = graph.add(NodeOp::Read { filename: path.to_string_lossy().to_string(), first_frame: 1, last_frame: 1, before: BoundaryMode::Hold, after: BoundaryMode::Hold }, "SVG").unwrap();
        let reader = FileSource::new(Arc::new(graph));
        assert_eq!(reader.describe_raster(id).unwrap().unwrap().dimensions, Some([4, 3]));
        let region = Region { x: 2, y: 1, width: 2, height: 1 };
        let packet = reader.read(id, RenderRequest { region, frame: 1, canvas: (4, 3) }).unwrap().unwrap();
        for pixel in packet.raster(RASTER_CHANNEL).unwrap().pixels.iter() {
            let color = pixel.straight();
            assert!(color[0] > 0.99 && color[1] < 0.01 && color[2] < 0.01 && color[3] > 0.99);
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn supported_format_extensions_are_case_insensitive() {
        for extension in ["PNG", "JPEG", "TIF", "TIFF", "BMP", "TGA", "WEBP", "EXR"] {
            assert!(path_format(Path::new(&format!("frame.{extension}"))).is_ok());
        }
        assert!(path_format(Path::new("frame.unknown")).is_err());
    }

}
