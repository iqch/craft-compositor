use libloading::Library;
use serde::Serialize;
use std::env;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize)]
pub struct EffectDescriptor {
    pub identifier: String,
    pub plugin_api: String,
    pub api_version: i32,
    pub major_version: u32,
    pub minor_version: u32,
    pub binary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanResult {
    pub effects: Vec<EffectDescriptor>,
    pub warnings: Vec<String>,
}

#[repr(C)]
struct RawPlugin {
    plugin_api: *const c_char,
    api_version: c_int,
    plugin_identifier: *const c_char,
    plugin_version_major: c_uint,
    plugin_version_minor: c_uint,
    set_host: *const c_void,
    main_entry: *const c_void,
}

pub(crate) fn runtime_mutex() -> &'static Mutex<()> {
    static RUNTIME_MUTEX: OnceLock<Mutex<()>> = OnceLock::new();
    RUNTIME_MUTEX.get_or_init(|| Mutex::new(()))
}

pub fn plugin_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = env::var_os("OFX_PLUGIN_PATH").map(|paths| env::split_paths(&paths).collect()).unwrap_or_default();
    #[cfg(windows)]
    {
        if let Some(program_files) = env::var_os("CommonProgramFiles") {
            roots.push(PathBuf::from(program_files).join("OFX").join("Plugins"));
        }
        roots.push(PathBuf::from(r"C:\Program Files\Common Files\OFX\Plugins"));
    }
    #[cfg(target_os = "linux")]
    roots.push(PathBuf::from("/usr/OFX/Plugins"));
    #[cfg(target_os = "macos")]
    roots.push(PathBuf::from("/Library/OFX/Plugins"));
    roots
}

pub fn find_binaries(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut pending: Vec<(PathBuf, usize)> = roots.iter().cloned().map(|path| (path, 0)).collect();
    let mut binaries = Vec::new();
    while let Some((path, depth)) = pending.pop() {
        if binaries.len() >= 256 || depth > 8 { break; }
        let Ok(entries) = fs::read_dir(path) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().and_then(|value| value.to_str()).is_some_and(|name| name.starts_with('@')) { continue; }
            if path.is_dir() {
                pending.push((path, depth + 1));
            } else if path.extension().and_then(|value| value.to_str()).is_some_and(|extension| extension.eq_ignore_ascii_case("ofx")) {
                binaries.push(path);
                if binaries.len() >= 256 { break; }
            }
        }
    }
    binaries.sort();
    binaries.dedup();
    binaries
}

pub fn scan() -> ScanResult {
    let mut result = ScanResult { effects: Vec::new(), warnings: Vec::new() };
    for path in find_binaries(&plugin_roots()) {
        if let Err(error) = inspect_binary(&path, &mut result.effects) {
            result.warnings.push(format!("{}: {error}", path.display()));
        }
    }
    result
}

fn inspect_binary(path: &Path, effects: &mut Vec<EffectDescriptor>) -> Result<(), String> {
    let _runtime = runtime_mutex().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    unsafe {
        let library = Library::new(path).map_err(|error| error.to_string())?;
        let count = library.get::<unsafe extern "C" fn() -> c_int>(b"OfxGetNumberOfPlugins\0").map_err(|error| error.to_string())?;
        let get = library.get::<unsafe extern "C" fn(c_int) -> *const RawPlugin>(b"OfxGetPlugin\0").map_err(|error| error.to_string())?;
        for index in 0..count().clamp(0, 512) {
            let raw = get(index);
            if raw.is_null() { continue; }
            let plugin = &*raw;
            if plugin.plugin_api.is_null() || plugin.plugin_identifier.is_null() { continue; }
            let api = CStr::from_ptr(plugin.plugin_api).to_string_lossy().to_string();
            let identifier = CStr::from_ptr(plugin.plugin_identifier).to_string_lossy().to_string();
            if api != "OfxImageEffectPluginAPI" { continue; }
            effects.push(EffectDescriptor {
                identifier,
                plugin_api: api,
                api_version: plugin.api_version,
                major_version: plugin.plugin_version_major,
                minor_version: plugin.plugin_version_minor,
                binary: path.to_string_lossy().to_string(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_mutex_prevents_overlapping_native_plugin_lifetimes() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let active = std::sync::Arc::new(AtomicUsize::new(0));
        let overlap = std::sync::Arc::new(AtomicUsize::new(0));
        let workers = (0..4).map(|_| {
            let active = std::sync::Arc::clone(&active);
            let overlap = std::sync::Arc::clone(&overlap);
            std::thread::spawn(move || {
                for _ in 0..25 {
                    let _guard = runtime_mutex().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    if active.fetch_add(1, Ordering::SeqCst) != 0 { overlap.fetch_add(1, Ordering::SeqCst); }
                    std::thread::yield_now();
                    active.fetch_sub(1, Ordering::SeqCst);
                }
            })
        }).collect::<Vec<_>>();
        for worker in workers { worker.join().unwrap(); }
        assert_eq!(overlap.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn ofx_binaries_are_found_in_nested_bundles() {
        let root = env::temp_dir().join(format!("composecraft-ofx-{}", std::process::id()));
        let nested = root.join("Example.ofx.bundle").join("Contents").join("Win64");
        fs::create_dir_all(&nested).unwrap();
        let plugin = nested.join("Example.ofx");
        fs::write(&plugin, b"fixture").unwrap();
        assert!(find_binaries(&[root.clone()]).contains(&plugin));
        fs::remove_dir_all(root).unwrap();
    }
}

mod host;
pub use host::{describe, describe_output, input_regions, render_effect, render_region, render_region_with_images, EffectDescription, InputRegion, OutputExtent, ParameterDescription};
