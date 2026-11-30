use composition_core::{Frame, Pixel};
use libloading::Library;
use serde::Serialize;
use serde_json::{Map, Value};
use std::ffi::{c_char, c_double, c_float, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr;
use std::sync::Arc;

#[repr(C)]
struct RawPlugin {
    plugin_api: *const c_char,
    api_version: c_int,
    plugin_identifier: *const c_char,
    plugin_version_major: u32,
    plugin_version_minor: u32,
    set_host: *const c_void,
    main_entry: *const c_void,
}

unsafe extern "C" {
    fn composecraft_ofx_host_create() -> *mut c_void;
    fn composecraft_ofx_host_initialize(host: *mut c_void, plugin: *const RawPlugin, width: c_int, height: c_int, error: *mut c_char, capacity: usize) -> c_int;
    fn composecraft_ofx_host_set_parameter(host: *mut c_void, name: *const c_char, numbers: *const c_double, count: c_int, text: *const c_char) -> c_int;
    fn composecraft_ofx_host_parameter_count(host: *mut c_void) -> c_int;
    fn composecraft_ofx_host_parameter_name(host: *mut c_void, index: c_int) -> *const c_char;
    fn composecraft_ofx_host_parameter_type(host: *mut c_void, index: c_int) -> *const c_char;
    fn composecraft_ofx_host_parameter_choice_count(host: *mut c_void, index: c_int) -> c_int;
    fn composecraft_ofx_host_parameter_choice_option(host: *mut c_void, index: c_int, option: c_int) -> *const c_char;
    fn composecraft_ofx_host_parameter_choice_order(host: *mut c_void, index: c_int, option: c_int) -> c_int;
    fn composecraft_ofx_host_parameter_parent(host: *mut c_void, index: c_int) -> *const c_char;
    fn composecraft_ofx_host_parameter_page_child_count(host: *mut c_void, index: c_int) -> c_int;
    fn composecraft_ofx_host_parameter_page_child(host: *mut c_void, index: c_int, child: c_int) -> *const c_char;
    fn composecraft_ofx_host_destroy(host: *mut c_void);
    fn composecraft_ofx_host_supports_tiles(host: *mut c_void) -> c_int;
    fn composecraft_ofx_host_render_planes(host: *mut c_void, inputs: *mut RawPlane, count: c_int, output: *mut RawPlane, window: *const c_int, time: c_double, error: *mut c_char, capacity: usize) -> c_int;
    fn composecraft_ofx_host_output_rod(host: *mut c_void, inputs: *mut RawPlane, count: c_int, time: c_double, rect: *mut c_double, error: *mut c_char, capacity: usize) -> c_int;
    fn composecraft_ofx_host_input_rois(host: *mut c_void, inputs: *mut RawPlane, count: c_int, time: c_double, window: *const c_int, regions: *mut c_int, error: *mut c_char, capacity: usize) -> c_int;
    fn composecraft_ofx_host_input_count(host: *mut c_void) -> c_int;
    fn composecraft_ofx_host_input_name(host: *mut c_void, index: c_int) -> *const c_char;
    fn composecraft_ofx_host_context(host: *mut c_void) -> *const c_char;
    fn composecraft_ofx_host_parameter_default_numbers(host: *mut c_void, index: c_int, values: *mut c_double, capacity: c_int) -> c_int;
    fn composecraft_ofx_host_parameter_default_text(host: *mut c_void, index: c_int) -> *const c_char;
}

#[repr(C)]
struct RawPlane {
    pixels: *mut c_float,
    x1: c_int,
    y1: c_int,
    x2: c_int,
    y2: c_int,
    rod: [c_int; 4],
    row_bytes: c_int,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputExtent {
    pub origin: [i32; 2],
    pub dimensions: [u32; 2],
    pub supports_tiles: bool,
}

#[derive(Clone, Debug)]
pub struct InputRegion {
    pub image: Option<Arc<Frame>>,
    pub origin: [i32; 2],
    pub rod: [i32; 4],
}

fn validate_size(width: u32, height: u32) -> Result<(), String> {
    let pixels = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 || pixels > 16_777_216 {
        return Err(format!("OFX raster {width}x{height} exceeds the 16-Mpixel safety limit"));
    }
    Ok(())
}

fn plane(pixels: *mut c_float, extent: [i32; 4]) -> Result<RawPlane, String> {
    let width = extent[2].checked_sub(extent[0]).ok_or("OFX plane width overflow")?;
    let height = extent[3].checked_sub(extent[1]).ok_or("OFX plane height overflow")?;
    if width <= 0 || height <= 0 { return Err("OFX plane must have positive dimensions".into()); }
    let row_bytes = width.checked_mul(4 * std::mem::size_of::<f32>() as i32).ok_or("OFX plane stride exceeds i32")?;
    Ok(RawPlane { pixels, x1: extent[0], y1: extent[1], x2: extent[2], y2: extent[3], rod: extent, row_bytes })
}

fn overrides(host: *mut c_void, parameters: &Map<String, Value>) -> Result<(), String> {
    for (name, value) in parameters {
        let key = CString::new(name.as_str()).map_err(|error| error.to_string())?;
        let numeric = if let Some(array) = value.as_array() {
            array.iter().map(|entry| entry.as_f64().ok_or_else(|| format!("OFX parameter {name} must be numeric"))).collect::<Result<Vec<_>, _>>()?
        } else if let Some(number) = value.as_f64() { vec![number] }
        else if let Some(boolean) = value.as_bool() { vec![if boolean { 1.0 } else { 0.0 }] }
        else { Vec::new() };
        let string = value.as_str().map(CString::new).transpose().map_err(|error| error.to_string())?;
        if numeric.len() > 4 { return Err(format!("OFX parameter {name} exceeds 4 elements")); }
        let result = unsafe { composecraft_ofx_host_set_parameter(host, key.as_ptr(), if numeric.is_empty() { ptr::null() } else { numeric.as_ptr() }, numeric.len() as c_int, string.as_ref().map_or(ptr::null(), |text| text.as_ptr())) };
        if result == 0 { return Err(format!("OFX rejected parameter {name}")); }
    }
    Ok(())
}

fn input_planes(input_sizes: &[Option<[u32; 2]>], buffers: &mut [Option<Vec<f32>>]) -> Result<Vec<RawPlane>, String> {
    if input_sizes.len() > 31 || input_sizes.len() != buffers.len() { return Err("OFX input count exceeds 31".into()); }
    input_sizes.iter().zip(buffers.iter_mut()).map(|(size, buffer)| {
        let (width, height) = size.map_or((0, 0), |size| (size[0], size[1]));
        if width == 0 || height == 0 { return Ok(RawPlane { pixels: ptr::null_mut(), x1: 0, y1: 0, x2: 0, y2: 0, rod: [0; 4], row_bytes: 0 }); }
        validate_size(width, height)?;
        let mut image = plane(buffer.as_mut().map_or(ptr::null_mut(), |image| image.as_mut_ptr()), [0, 0, width as i32, height as i32])?;
        if image.row_bytes <= 0 { return Err("invalid input plane stride".into()); }
        image.rod = [0, 0, width as i32, height as i32];
        Ok(image)
    }).collect()
}

struct HostGuard(*mut c_void);

impl Drop for HostGuard {
    fn drop(&mut self) {
        unsafe { composecraft_ofx_host_destroy(self.0) };
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ParameterDescription {
    pub name: String,
    pub parameter_type: String,
    pub default_value: Value,
    pub choice_options: Vec<String>,
    pub choice_order: Vec<i32>,
    pub parent: String,
    pub page_children: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct EffectDescription {
    pub context: String,
    pub inputs: Vec<String>,
    pub parameters: Vec<ParameterDescription>,
}

fn initialize<T>(path: &Path, identifier: &str, width: u32, height: u32, callback: impl FnOnce(*mut c_void) -> Result<T, String>) -> Result<T, String> {
    let _runtime = crate::runtime_mutex().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let library = unsafe { Library::new(path) }.map_err(|error| format!("OFX load {}: {error}", path.display()))?;
    unsafe {
        let count = library.get::<unsafe extern "C" fn() -> c_int>(b"OfxGetNumberOfPlugins\0").map_err(|error| error.to_string())?;
        let get = library.get::<unsafe extern "C" fn(c_int) -> *const RawPlugin>(b"OfxGetPlugin\0").map_err(|error| error.to_string())?;
        let mut selected = None;
        for index in 0..count().clamp(0, 512) {
            let raw = get(index);
            if raw.is_null() || (*raw).plugin_identifier.is_null() || (*raw).plugin_api.is_null() { continue; }
            if CStr::from_ptr((*raw).plugin_identifier).to_bytes() == identifier.as_bytes() && CStr::from_ptr((*raw).plugin_api).to_bytes() == b"OfxImageEffectPluginAPI" {
                selected = Some(raw);
                break;
            }
        }
        let plugin = selected.ok_or_else(|| format!("OFX effect {identifier} was not found in {}", path.display()))?;
        let host = HostGuard(composecraft_ofx_host_create());
        if host.0.is_null() { return Err("OpenFX host allocation failed".into()); }
        let mut error = [0 as c_char; 4096];
        if composecraft_ofx_host_initialize(host.0, plugin, width as i32, height as i32, error.as_mut_ptr(), error.len()) == 0 {
            return Err(CStr::from_ptr(error.as_ptr()).to_string_lossy().into_owned());
        }
        let result = callback(host.0);
        drop(host);
        drop(library);
        result
    }
}

pub fn describe(path: &Path, identifier: &str) -> Result<EffectDescription, String> {
    initialize(path, identifier, 1, 1, |host| {
        let count = unsafe { composecraft_ofx_host_parameter_count(host) }.clamp(0, 128);
        let mut result = Vec::with_capacity(count as usize);
        for index in 0..count {
            unsafe {
                let name = composecraft_ofx_host_parameter_name(host, index);
                let kind = composecraft_ofx_host_parameter_type(host, index);
                if !name.is_null() && !kind.is_null() {
                    let kind_string = CStr::from_ptr(kind).to_string_lossy().into_owned();
                    let default_value = if kind_string == "OfxParamTypeString" || kind_string == "OfxParamTypeCustom" {
                        let text = composecraft_ofx_host_parameter_default_text(host, index);
                        if text.is_null() { Value::String(String::new()) } else { Value::String(CStr::from_ptr(text).to_string_lossy().into_owned()) }
                    } else {
                        let mut numbers = [0_f64; 4];
                        let dimensions = composecraft_ofx_host_parameter_default_numbers(host, index, numbers.as_mut_ptr(), 4);
                        if dimensions == 1 {
                            if kind_string == "OfxParamTypeBoolean" { Value::Bool(numbers[0] != 0.0) }
                            else if kind_string == "OfxParamTypeChoice" || kind_string == "OfxParamTypeInteger" { serde_json::json!(numbers[0] as i32) }
                            else { serde_json::json!(numbers[0]) }
                        } else if dimensions > 1 {
                            serde_json::json!(&numbers[..dimensions as usize])
                        } else { Value::Null }
                    };
                    let count = composecraft_ofx_host_parameter_choice_count(host, index).clamp(0, 1024);
                    let choice_options: Vec<String> = (0..count).map(|option| {
                        let value = composecraft_ofx_host_parameter_choice_option(host, index, option);
                        if value.is_null() { String::new() } else { CStr::from_ptr(value).to_string_lossy().into_owned() }
                    }).collect();
                    let choice_order = (0..count).map(|option| composecraft_ofx_host_parameter_choice_order(host, index, option)).collect();
                    let parent = composecraft_ofx_host_parameter_parent(host, index);
                    let parent = if parent.is_null() { String::new() } else { CStr::from_ptr(parent).to_string_lossy().into_owned() };
                    let child_count = composecraft_ofx_host_parameter_page_child_count(host, index).clamp(0, 1024);
                    let page_children = (0..child_count).filter_map(|child| {
                        let value = composecraft_ofx_host_parameter_page_child(host, index, child);
                        if value.is_null() { None } else { Some(CStr::from_ptr(value).to_string_lossy().into_owned()) }
                    }).collect();
                    result.push(ParameterDescription { name: CStr::from_ptr(name).to_string_lossy().into_owned(), parameter_type: kind_string, default_value, choice_options, choice_order, parent, page_children });
                }
            }
        }
        let count = unsafe { composecraft_ofx_host_input_count(host) }.clamp(0, 31);
        let mut inputs = Vec::with_capacity(count as usize);
        for index in 0..count {
            let name = unsafe { composecraft_ofx_host_input_name(host, index) };
            if !name.is_null() { inputs.push(unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned()); }
        }
        let context = unsafe { composecraft_ofx_host_context(host) };
        Ok(EffectDescription { context: if context.is_null() { String::new() } else { unsafe { CStr::from_ptr(context) }.to_string_lossy().into_owned() }, inputs, parameters: result })
    })
}

pub fn describe_output(path: &Path, identifier: &str, parameters: &Map<String, Value>, inputs: &[Option<[u32; 2]>], project: [u32; 2], frame: i32) -> Result<OutputExtent, String> {
    let preferred = inputs.iter().flatten().copied().next().unwrap_or(project);
    validate_size(preferred[0], preferred[1])?;
    let mut empty = vec![None; inputs.len()];
    let mut planes = input_planes(inputs, &mut empty)?;
    initialize(path, identifier, preferred[0], preferred[1], |host| {
        overrides(host, parameters)?;
        let mut rod = [0.0_f64, 0.0, f64::from(preferred[0]), f64::from(preferred[1])];
        let mut error = [0 as c_char; 4096];
        let status = unsafe { composecraft_ofx_host_output_rod(host, planes.as_mut_ptr(), planes.len() as c_int, f64::from(frame), rod.as_mut_ptr(), error.as_mut_ptr(), error.len()) };
        if status == 0 { return Err(unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy().into_owned()); }
        if rod.iter().any(|value| !value.is_finite() || *value < i32::MIN as f64 || *value > i32::MAX as f64) {
            return Err("OFX RoD contains non-finite or out-of-range coordinates".into());
        }
        let x0 = rod[0].floor() as i32;
        let y0 = rod[1].floor() as i32;
        let x1 = rod[2].ceil() as i32;
        let y1 = rod[3].ceil() as i32;
        let width = x1.checked_sub(x0).ok_or("OFX output RoD width overflow")? as u32;
        let height = y1.checked_sub(y0).ok_or("OFX output RoD height overflow")? as u32;
        validate_size(width, height)?;
        let supports_tiles = unsafe { composecraft_ofx_host_supports_tiles(host) != 0 };
        Ok(OutputExtent { origin: [x0, y0], dimensions: [width, height], supports_tiles })
    })
}

pub fn input_regions(path: &Path, identifier: &str, parameters: &Map<String, Value>, inputs: &[Option<[u32; 2]>], project: [u32; 2], output_region: [i32; 4], frame: i32) -> Result<Vec<Option<[i32; 4]>>, String> {
    let preferred = inputs.iter().flatten().copied().next().unwrap_or(project);
    validate_size(preferred[0], preferred[1])?;
    let mut buffers = vec![None; inputs.len()];
    let mut planes = input_planes(inputs, &mut buffers)?;
    initialize(path, identifier, preferred[0], preferred[1], |host| {
        overrides(host, parameters)?;
        let mut result = vec![0_i32; inputs.len() * 4];
        let mut error = [0 as c_char; 4096];
        let status = unsafe { composecraft_ofx_host_input_rois(host, planes.as_mut_ptr(), planes.len() as c_int, f64::from(frame), output_region.as_ptr(), result.as_mut_ptr(), error.as_mut_ptr(), error.len()) };
        if status == 0 { return Err(unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy().into_owned()); }
        Ok(inputs.iter().enumerate().map(|(index, size)| size.map(|_| [result[index * 4], result[index * 4 + 1], result[index * 4 + 2], result[index * 4 + 3]])).collect())
    })
}

pub fn render_region_with_images(path: &Path, identifier: &str, parameters: &Map<String, Value>, inputs: &[Option<InputRegion>], extent: OutputExtent, region: [u32; 4], frame: i32) -> Result<Arc<Frame>, String> {
    let width = extent.dimensions[0];
    let height = extent.dimensions[1];
    validate_size(width, height)?;
    let (x, y, roi_width, roi_height) = (region[0], region[1], region[2], region[3]);
    if roi_width == 0 || roi_height == 0 || x.checked_add(roi_width).is_none_or(|value| value > width) || y.checked_add(roi_height).is_none_or(|value| value > height) {
        return Err("OFX requested region lies outside its output RoD".into());
    }
    if !extent.supports_tiles && (x != 0 || y != 0 || roi_width != width || roi_height != height) {
        return Err("OFX plugin does not advertise tile rendering".into());
    }
    let (x0, y0) = (extent.origin[0].checked_add(x as i32).ok_or("OFX X overflow")?, extent.origin[1].checked_add(y as i32).ok_or("OFX Y overflow")?);
    let x1 = x0.checked_add(roi_width as i32).ok_or("OFX X extent overflow")?;
    let y1 = y0.checked_add(roi_height as i32).ok_or("OFX Y extent overflow")?;
    let max_x = extent.origin[0].checked_add(width as i32).ok_or("OFX output X overflow")?;
    let max_y = extent.origin[1].checked_add(height as i32).ok_or("OFX output Y overflow")?;
    let size = (roi_width as usize).checked_mul(roi_height as usize).and_then(|value| value.checked_mul(4)).ok_or("OFX output allocation overflow")?;
    initialize(path, identifier, width, height, |host| {
        overrides(host, parameters)?;
        let mut input_buffers = inputs.iter().map(|item| item.as_ref().and_then(|region| region.image.as_ref().map(|image| image.pixels.iter().flat_map(|pixel| pixel.rgba).collect::<Vec<f32>>()))).collect::<Vec<_>>();
        let mut planes = Vec::with_capacity(inputs.len());
        for (index, input) in inputs.iter().enumerate() {
            let Some(image) = input else {
                planes.push(RawPlane { pixels: ptr::null_mut(), x1: 0, y1: 0, x2: 0, y2: 0, rod: [0; 4], row_bytes: 0 });
                continue;
            };
            let Some(buffer) = input_buffers[index].as_mut() else {
                planes.push(RawPlane { pixels: ptr::null_mut(), x1: 0, y1: 0, x2: 0, y2: 0, rod: image.rod, row_bytes: 0 });
                continue;
            };
            let frame = image.image.as_ref().ok_or("OFX input raster buffer is absent")?;
            if frame.pixels.len() != frame.width as usize * frame.height as usize { return Err("OFX input raster dimensions mismatch".into()); }
            let x_end = image.origin[0].checked_add(frame.width as i32).ok_or("OFX input X overflow")?;
            let y_end = image.origin[1].checked_add(frame.height as i32).ok_or("OFX input Y overflow")?;
            let mut input_plane = plane(buffer.as_mut_ptr(), [image.origin[0], image.origin[1], x_end, y_end])?;
            input_plane.rod = image.rod;
            planes.push(input_plane);
        }
        let mut output = vec![0_f32; size];
        let mut output_plane = plane(output.as_mut_ptr(), [x0, y0, x1, y1])?;
        output_plane.rod = [extent.origin[0], extent.origin[1], max_x, max_y];
        let window = [x0, y0, x1, y1];
        let mut error = [0 as c_char; 4096];
        let status = unsafe { composecraft_ofx_host_render_planes(host, planes.as_mut_ptr(), planes.len() as c_int, &mut output_plane, window.as_ptr(), f64::from(frame), error.as_mut_ptr(), error.len()) };
        if status == 0 { return Err(unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy().into_owned()); }
        let pixels = output.chunks_exact(4).map(|rgba| Pixel { rgba: [rgba[0], rgba[1], rgba[2], rgba[3]] }).collect();
        Ok(Arc::new(Frame { width: roi_width, height: roi_height, pixels }))
    })
}

pub fn render_region(path: &Path, identifier: &str, parameters: &Map<String, Value>, inputs: &[Option<Arc<Frame>>], extent: OutputExtent, region: [u32; 4], frame: i32) -> Result<Arc<Frame>, String> {
    let sources = inputs.iter().map(|item| item.as_ref().map(|image| InputRegion {
        image: Some(Arc::clone(image)), origin: [0, 0], rod: [0, 0, image.width as i32, image.height as i32],
    })).collect::<Vec<_>>();
    render_region_with_images(path, identifier, parameters, &sources, extent, region, frame)
}

pub fn render_effect(path: &Path, identifier: &str, parameters: &Map<String, Value>, inputs: &[Option<Arc<Frame>>], width: u32, height: u32, time: f64) -> Result<Arc<Frame>, String> {
    let extent = OutputExtent { origin: [0, 0], dimensions: [width, height], supports_tiles: false };
    render_region(path, identifier, parameters, inputs, extent, [0, 0, width, height], time as i32)
}

#[cfg(test)]
mod tests {
    fn run_fixture(test: unsafe extern "C" fn() -> i32) -> i32 {
        let _guard = crate::runtime_mutex().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        unsafe { test() }
    }

    unsafe extern "C" {
        fn composecraft_ofx_native_self_test() -> i32;
        fn composecraft_ofx_native_image_contract_test() -> i32;
        fn composecraft_ofx_native_sequence_contract_test() -> i32;
        fn composecraft_ofx_native_sequence_failure_stage_test() -> i32;
        fn composecraft_ofx_native_host_properties_test() -> i32;
        fn composecraft_ofx_native_arena_descriptor_test() -> i32;
        fn composecraft_ofx_native_arena_array_contract_test() -> i32;
        fn composecraft_ofx_native_choice_descriptor_metadata_test() -> i32;
        fn composecraft_ofx_native_arena_failure_trace_test() -> i32;
        fn composecraft_ofx_native_context_fallback_test() -> i32;
        fn composecraft_ofx_native_context_failure_details_test() -> i32;
        fn composecraft_ofx_native_image_property_trace_test() -> i32;
        fn composecraft_ofx_native_image_failure_render_test() -> i32;
        fn composecraft_ofx_native_optional_image_transform_test() -> i32;
        fn composecraft_ofx_native_render_suite_trace_test() -> i32;
        fn composecraft_ofx_native_card3d_parameter_hint_test() -> i32;
        fn composecraft_ofx_native_checker_project_extent_test() -> i32;
        fn composecraft_ofx_native_anaglyph_rejection_test() -> i32;
        fn composecraft_ofx_native_tile_test() -> i32;
        fn composecraft_ofx_native_components_test() -> i32;
        fn composecraft_ofx_native_optional_input_test() -> i32;
        fn composecraft_ofx_native_invalid_component_test() -> i32;
        fn composecraft_ofx_native_advertisement_fallback_test() -> i32;
        fn composecraft_ofx_native_gmic_rgba_compatibility_test() -> i32;
    }

    #[test]
    fn native_render_error_exposes_recent_host_suite_calls() {
        let result = run_fixture(composecraft_ofx_native_render_suite_trace_test);
        assert_eq!(result, 0, "Native render suite trace fixture failure {result}");
    }

    #[test]
    fn native_image_property_trace_identifies_failed_image_queries() {
        let result = run_fixture(composecraft_ofx_native_image_property_trace_test);
        assert_eq!(result, 0, "OFX image property trace fixture failed at stage {result}");
    }

    #[test]
    fn native_failed_source_image_property_is_reported_before_output() {
        let result = run_fixture(composecraft_ofx_native_image_failure_render_test);
        assert_eq!(result, 0, "OFX failed Source image property regression at stage {result}");
    }

    #[test]
    fn native_missing_optional_image_matrix_does_not_abort_render() {
        let result = run_fixture(composecraft_ofx_native_optional_image_transform_test);
        assert_eq!(result, 0, "Missing optional OFX matrix regression failed at stage {result}");
    }

    #[test]
    fn native_sequence_actions_include_required_properties() {
        let result = run_fixture(composecraft_ofx_native_sequence_contract_test);
        assert_eq!(result, 0, "OFX sequence contract fixture failed at stage {result}");
    }

    #[test]
    fn native_sequence_failures_report_the_correct_action() {
        let result = run_fixture(composecraft_ofx_native_sequence_failure_stage_test);
        assert_eq!(result, 0, "OFX sequence error action fixture failed at stage {result}");
    }

    #[test]
    fn context_fallback_discards_rejected_descriptors() {
        let result = run_fixture(composecraft_ofx_native_context_fallback_test);
        assert_eq!(result, 0, "Context fallback left stale clips or parameters: {result}");
    }

    #[test]
    fn choice_parameter_has_empty_hint_before_plugin_writes_it() {
        let result = run_fixture(composecraft_ofx_native_card3d_parameter_hint_test);
        assert_eq!(result, 0, "OFX Card3D parameter hint fixture failed at stage {result}");
    }

    #[test]
    fn project_extent_exists_during_create_instance() {
        let result = run_fixture(composecraft_ofx_native_checker_project_extent_test);
        assert_eq!(result, 0, "OFX CheckerBoard project extent fixture failed at stage {result}");
    }

    #[test]
    fn unsupported_context_is_reported_without_fake_host_capability() {
        let result = run_fixture(composecraft_ofx_native_anaglyph_rejection_test);
        assert_eq!(result, 0, "OFX status 5 diagnostic fixture failed at stage {result}");
    }

    #[test]
    fn rejected_contexts_report_parameter_property_probes() {
        let result = run_fixture(composecraft_ofx_native_context_failure_details_test);
        assert_eq!(result, 0, "Context failure diagnostics did not report the missing parameter property: {result}");
    }

    #[test]
    fn native_arena_descriptor_includes_suites_and_safe_defaults() {
        let result = run_fixture(composecraft_ofx_native_arena_descriptor_test);
        assert_eq!(result, 0);
    }

    #[test]
    fn native_choice_metadata_reaches_the_description_boundary() {
        let result = run_fixture(composecraft_ofx_native_choice_descriptor_metadata_test);
        assert_eq!(result, 0, "OFX Choice metadata fixture failed at stage {result}");
    }

    #[test]
    fn native_arena_support_descriptor_arrays_start_empty_and_append() {
        let result = run_fixture(composecraft_ofx_native_arena_array_contract_test);
        assert_eq!(result, 0, "Arena's OFX Support descriptor array contract failed: {result}");
    }

    #[test]
    fn native_arena_failed_describe_identifies_missing_property() {
        let result = run_fixture(composecraft_ofx_native_arena_failure_trace_test);
        assert_eq!(result, 0);
    }

    #[test]
    fn ofx_host_exposes_required_properties_without_vegas_keyframe_suite() {
        let result = run_fixture(composecraft_ofx_native_host_properties_test);
        assert_eq!(result, 0, "OpenFX Support host property validation fixture failed at stage {result}");
    }

    #[test]
    fn gmic_uses_legacy_rgba_full_frame_contract() {
        let result = run_fixture(composecraft_ofx_native_gmic_rgba_compatibility_test);
        assert_eq!(result, 0, "G'MIC RGBA-only compatibility fixture failed at stage {result}");
    }

    #[test]
    fn ofx_host_accepts_host_supported_clip_preferences() {
        let result = run_fixture(composecraft_ofx_native_advertisement_fallback_test);
        assert_eq!(result, 0, "OFX host-compatible RGB/Alpha clip preference fixture failed: {result}");
    }

    #[test]
    fn ofx_host_rejects_invalid_component_with_requested_name() {
        let result = run_fixture(composecraft_ofx_native_invalid_component_test);
        assert_eq!(result, 0, "OFX native invalid component validation failed at stage {result}");
    }

    #[test]
    fn ofx_host_accepts_none_for_disconnected_input() {
        let result = run_fixture(composecraft_ofx_native_optional_input_test);
        assert_eq!(result, 0, "OFX native optional input negotiation failed at stage {result}");
    }

    #[test]
    fn ofx_host_renders_rgb_and_alpha_components() {
        let result = run_fixture(composecraft_ofx_native_components_test);
        assert_eq!(result, 0, "OFX native component negotiation failed at stage {result}");
    }

    #[test]
    fn ofx_host_renders_subregions_with_distinct_input_and_output_bounds() {
        let result = run_fixture(composecraft_ofx_native_tile_test);
        assert_eq!(result, 0, "OFX native ROI fixture failed at stage {result}");
    }

    #[test]
    fn ofx_images_expose_required_unique_identity_and_render_scale() {
        let result = run_fixture(composecraft_ofx_native_image_contract_test);
        assert_eq!(result, 0, "OpenFX Support ImageBase metadata contract failed at stage {result}");
    }

    #[test]
    fn ofx_host_executes_fixture_with_parameter_and_image_suites() {
        let result = run_fixture(composecraft_ofx_native_self_test);
        assert_eq!(result, 0, "OFX fixture host test failed at stage {result}");
    }
}
