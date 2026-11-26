#![forbid(unsafe_code)]

use composition_core::{Frame, Node, NodeId, NodeOp, Pixel, RasterFormat, RasterInfo};
use composition_node_api::{raster_output, Channel, ChannelContract, NodeKernel, OutputDescription, Packet, Raster, Region, RenderRequest, UpstreamRequests, RASTER_CHANNEL};
use composecraft_ofx::{describe_output, input_regions, render_region_with_images, InputRegion, OutputExtent};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

mod diagnostics;
pub use diagnostics::{clear as clear_diagnostics, enabled as diagnostics_enabled, set_enabled as set_diagnostics_enabled, take_events as take_diagnostics};
use diagnostics::record;

type FullFrameResult = Result<Arc<Frame>, String>;
type FullFrameCell = Arc<OnceLock<FullFrameResult>>;

#[derive(Default)]
pub struct OfxKernel {
    metadata: Mutex<HashMap<(NodeId, i32), OutputExtent>>,
    full_frames: Mutex<HashMap<(NodeId, i32, u64), FullFrameCell>>,
}

fn parameters(node: &Node) -> Result<(&str, &str, Map<String, Value>), String> {
    let NodeOp::Ofx { plugin_identifier, plugin_path, parameters, .. } = &node.op else { return Err(format!("node {} is not an OFX node", node.id)); };
    Ok((plugin_identifier, plugin_path, parameters.iter().map(|(name, value)| (name.clone(), value.clone())).collect()))
}

fn format_for_slot(upstream: &dyn UpstreamRequests, slot: usize) -> Result<Option<RasterFormat>, String> {
    Ok(upstream.input_output_description(slot)?.and_then(|description| description.channels.into_iter().find_map(|channel| match channel.contract {
        ChannelContract::Raster(format) if channel.name == RASTER_CHANNEL => Some(format),
        _ => None,
    })))
}

fn crop(frame: &Frame, region: Region) -> Result<Vec<Pixel>, String> {
    region.validate((frame.width, frame.height))?;
    let capacity = (region.width as usize).checked_mul(region.height as usize).ok_or("OFX requested raster is too large")?;
    let mut pixels = Vec::with_capacity(capacity);
    for y in region.y..region.y + region.height {
        let offset = (y as usize) * (frame.width as usize) + region.x as usize;
        pixels.extend_from_slice(&frame.pixels[offset..offset + region.width as usize]);
    }
    Ok(pixels)
}

fn raster_statistics(pixels: &[Pixel]) -> String {
    if !diagnostics_enabled() { return String::new(); }
    let step = pixels.len().div_ceil(2048).max(1);
    let mut sampled = 0_usize;
    let mut visible = 0_usize;
    let mut nonzero_rgb = 0_usize;
    let mut invalid = 0_usize;
    let mut alpha_min = f32::INFINITY;
    let mut alpha_max = f32::NEG_INFINITY;
    for pixel in pixels.iter().step_by(step) {
        sampled += 1;
        let rgba = pixel.rgba;
        if rgba.iter().any(|value| !value.is_finite()) { invalid += 1; continue; }
        alpha_min = alpha_min.min(rgba[3]);
        alpha_max = alpha_max.max(rgba[3]);
        if rgba[3].abs() > 0.000001 { visible += 1; }
        if rgba[..3].iter().any(|value| value.abs() > 0.000001) { nonzero_rgb += 1; }
    }
    if sampled == 0 { return "samples=0 (empty raster)".into(); }
    format!("samples={sampled} alpha_nonzero={visible} rgb_nonzero={nonzero_rgb} invalid={invalid} alpha_range=[{alpha_min:.4},{alpha_max:.4}]")
}

impl OfxKernel {
    fn extent(&self, node: &Node, sizes: &[Option<[u32; 2]>], project: [u32; 2], frame: i32) -> Result<OutputExtent, String> {
        let key = (node.id, frame);
        if let Some(info) = self.metadata.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).get(&key).copied() { return Ok(info); }
        let (identifier, binary, values) = parameters(node)?;
        record(|| format!("OFX extent START node={} name={:?} plugin={identifier} dll={binary:?} frame={frame} input_dimensions={sizes:?} project={project:?} parameters={}", node.id, node.name, values.len()));
        let info = describe_output(Path::new(binary), identifier, &values, sizes, project, frame).map_err(|error| {
            record(|| format!("OFX extent ERROR node={} plugin={identifier} frame={frame}: {error}", node.id));
            error
        })?;
        record(|| format!("OFX extent OK node={} plugin={identifier} origin={:?} dimensions={:?} tiled={}", node.id, info.origin, info.dimensions, info.supports_tiles));
        self.metadata.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(key, info);
        Ok(info)
    }

    fn source_frames(&self, node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests, sizes: &[Option<[u32; 2]>], requested: &[Option<[i32; 4]>]) -> Result<Vec<Option<InputRegion>>, String> {
        sizes.iter().enumerate().map(|(slot, dimensions)| {
            let Some([width, height]) = dimensions else {
                record(|| format!("OFX input node={} clip={} unavailable (unconnected or unknown raster dimensions)", node.id, slot + 1));
                return Ok(None);
            };
            let rod = [0, 0, *width as i32, *height as i32];
            let Some([left, top, right, bottom]) = requested.get(slot).copied().flatten() else {
                record(|| format!("OFX input node={} clip={} no ROI requested", node.id, slot + 1));
                return Ok(None);
            };
            let x0 = left.clamp(0, *width as i32) as u32;
            let y0 = top.clamp(0, *height as i32) as u32;
            let x1 = right.clamp(0, *width as i32) as u32;
            let y1 = bottom.clamp(0, *height as i32) as u32;
            if x1 <= x0 || y1 <= y0 {
                record(|| format!("OFX input node={} clip={} empty clipped ROI requested=[{left},{top},{right},{bottom}] rod={rod:?}", node.id, slot + 1));
                return Ok(Some(InputRegion { image: None, origin: [0, 0], rod }));
            }
            let region = Region { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
            record(|| format!("OFX input REQUEST node={} clip={} source={:?} roi=({},{} {}x{}) frame={}", node.id, slot + 1, node.inputs.get(slot), region.x, region.y, region.width, region.height, request.frame));
            let input_request = RenderRequest { region, frame: request.frame, canvas: (*width, *height) };
            let packet = upstream.input(slot, input_request).map_err(|error| {
                record(|| format!("OFX input ERROR node={} clip={}: {error}", node.id, slot + 1));
                error
            })?;
            let raster = packet.raster(RASTER_CHANNEL).or_else(|_| packet.raster("RGBA")).map_err(|error| {
                record(|| format!("OFX input ERROR node={} clip={} missing raster channel: {error}", node.id, slot + 1));
                error
            })?;
            if raster.region != region { return Err(format!("OFX node {} input {} did not return the requested ROI", node.id, slot + 1)); }
            record(|| format!("OFX input OK node={} clip={} pixels={} {}", node.id, slot + 1, raster.pixels.len(), raster_statistics(&raster.pixels)));
            Ok(Some(InputRegion { image: Some(Arc::new(Frame { width: region.width, height: region.height, pixels: raster.pixels.to_vec() })), origin: [x0 as i32, y0 as i32], rod }))
        }).collect()
    }

    fn draw(&self, node: &Node, request: RenderRequest, upstream: &dyn UpstreamRequests, sizes: &[Option<[u32; 2]>], extent: OutputExtent, region: Region) -> FullFrameResult {
        let (identifier, binary, values) = parameters(node)?;
        record(|| format!("OFX render START node={} plugin={identifier} frame={} region=({},{} {}x{}) origin={:?} tiles={} parameters={}", node.id, request.frame, region.x, region.y, region.width, region.height, extent.origin, extent.supports_tiles, values.len()));
        let requested = if extent.supports_tiles {
            let x0 = extent.origin[0].checked_add(region.x as i32).ok_or("OFX request X overflow")?;
            let y0 = extent.origin[1].checked_add(region.y as i32).ok_or("OFX request Y overflow")?;
            let x1 = x0.checked_add(region.width as i32).ok_or("OFX request right overflow")?;
            let y1 = y0.checked_add(region.height as i32).ok_or("OFX request bottom overflow")?;
            input_regions(Path::new(binary), identifier, &values, sizes, upstream.project_canvas().unwrap_or([request.canvas.0, request.canvas.1]), [x0, y0, x1, y1], request.frame).map_err(|error| {
                record(|| format!("OFX ROI ERROR node={} plugin={identifier}: {error}", node.id));
                error
            })?
        } else {
            sizes.iter().map(|size| size.map(|[width, height]| [0, 0, width as i32, height as i32])).collect()
        };
        record(|| format!("OFX ROI node={} requested_input_regions={requested:?}", node.id));
        let frames = self.source_frames(node, request, upstream, sizes, &requested)?;
        let rendered = render_region_with_images(Path::new(binary), identifier, &values, &frames, extent, [region.x, region.y, region.width, region.height], request.frame).map_err(|error| {
            record(|| format!("OFX native render ERROR node={} plugin={identifier} frame={} region=({},{} {}x{}): {error}", node.id, request.frame, region.x, region.y, region.width, region.height));
            error
        })?;
        record(|| format!("OFX native render OK node={} plugin={identifier} output={}x{} {}", node.id, rendered.width, rendered.height, raster_statistics(&rendered.pixels)));
        Ok(rendered)
    }

}

impl NodeKernel for OfxKernel {
    fn output_descriptions(&self, node: &Node) -> Vec<OutputDescription> {
        node.outputs.iter().map(|output| raster_output(&output.name, RasterFormat::rgba32f(None))).collect()
    }

    fn output_raster_format(&self, node: &Node, input_formats: &[Option<RasterFormat>], project: [u32; 2], frame: i32) -> Result<Option<RasterFormat>, String> {
        let sizes = input_formats.iter().map(|format| format.as_ref().and_then(|format| format.dimensions)).collect::<Vec<_>>();
        let extent = self.extent(node, &sizes, project, frame)?;
        let mut format = RasterFormat::rgba32f(Some(extent.dimensions));
        format.pixel_aspect_ratio = input_formats.iter().flatten().find_map(|input| input.pixel_aspect_ratio).or(Some(1.0));
        Ok(Some(format))
    }

    fn evaluate(&self, node: &Node, output: usize, request: RenderRequest, upstream: &dyn UpstreamRequests) -> Result<Packet, String> {
        let evaluated = (|| {
            if output != 0 { return Err(format!("OFX node {} has no output {output}", node.id)); }
            record(|| format!("OFX evaluate START node={} name={:?} frame={} generation={} roi=({},{} {}x{}) canvas={:?} connected={:?}", node.id, node.name, request.frame, upstream.generation(), request.region.x, request.region.y, request.region.width, request.region.height, request.canvas, node.inputs));
            let formats = (0..node.inputs.len()).map(|slot| format_for_slot(upstream, slot)).collect::<Result<Vec<_>, _>>()?;
            let sizes = formats.iter().map(|format| format.as_ref().and_then(|format| format.dimensions)).collect::<Vec<_>>();
            for (slot, connection) in node.inputs.iter().enumerate() {
                if connection.is_some() && sizes[slot].is_none() { return Err(format!("OFX node {} input {} is connected but lacks raster dimensions", node.id, slot + 1)); }
            }
            let extent = self.extent(node, &sizes, upstream.project_canvas().unwrap_or([request.canvas.0, request.canvas.1]), request.frame)?;
            let dimensions = extent.dimensions;
            request.region.validate((dimensions[0], dimensions[1]))?;
            let pixels = if extent.supports_tiles {
                let frame = self.draw(node, request, upstream, &sizes, extent, request.region)?;
                frame.pixels.clone()
            } else {
                let key = (node.id, request.frame, upstream.generation());
                let (cell, existed) = {
                    let mut cache = self.full_frames.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    if cache.len() >= 3 && !cache.contains_key(&key) {
                        if let Some(previous) = cache.keys().next().copied() { cache.remove(&previous); }
                    }
                    let existed = cache.get(&key).is_some_and(|entry| entry.get().is_some());
                    (Arc::clone(cache.entry(key).or_insert_with(|| Arc::new(OnceLock::new()))), existed)
                };
                if !existed { record(|| format!("OFX full-frame cache MISS node={} frame={} generation={}", node.id, request.frame, upstream.generation())); }
                let result = cell.get_or_init(|| self.draw(node, request, upstream, &sizes, extent, Region { x: 0, y: 0, width: dimensions[0], height: dimensions[1] }));
                crop(result.as_ref().map_err(Clone::clone)?, request.region)?
            };
            record(|| format!("OFX evaluate PIXELS node={} roi=({},{} {}x{}) {}", node.id, request.region.x, request.region.y, request.region.width, request.region.height, raster_statistics(&pixels)));
            let mut packet = Packet::new();
            packet.insert(RASTER_CHANNEL, Channel::Raster(Raster::new(request.region, pixels)?))?;
            let mut format = RasterFormat::rgba32f(Some(extent.dimensions));
            format.pixel_aspect_ratio = formats.iter().flatten().find_map(|input| input.pixel_aspect_ratio).or(Some(1.0));
            let mut info = RasterInfo::new(format, extent.dimensions)?;
            info.ndc_bounds = Some([extent.origin[0] as f32, extent.origin[1] as f32, (extent.origin[0] as i64 + extent.dimensions[0] as i64) as f32, (extent.origin[1] as i64 + extent.dimensions[1] as i64) as f32]);
            packet.set_raster_info(info)?;
            Ok(packet)
        })();
        if let Err(error) = &evaluated { record(|| format!("OFX evaluate ERROR node={} frame={} roi=({},{} {}x{}): {error}", node.id, request.frame, request.region.x, request.region.y, request.region.width, request.region.height)); }
        evaluated
    }

    fn invalidate(&self) {
        self.metadata.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
        self.full_frames.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
    }
}
