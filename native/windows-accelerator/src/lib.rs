//! Shared helpers for the optional Windows startup accelerator.
//!
//! The pack format is intentionally identical to `buildModulePack` in
//! `@deepseek-ai/dsh-app-boot`: `DSHPACK1` magic, a little-endian `u64` index
//! length, `<count>\n` followed by `<offset>\t<length>\t<format>\t<url>\n`
//! rows, then the concatenated file payloads. Either builder can produce a
//! pack consumed by `assets/module-pack-hook.mjs`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 8] = b"DSHPACK1";
pub const FORMAT_COMMONJS: u8 = 0;
pub const FORMAT_MODULE: u8 = 1;
pub const FORMAT_JSON: u8 = 2;
pub const DEFAULT_MAX_FILE_BYTES: u64 = 12 * 1024 * 1024;
pub const DEFAULT_THREADS: usize = 4;

/// Convert an absolute Windows path to the `file:///` URL used by Node's ESM loader.
///
/// Handles drive-letter paths, UNC paths and paths that are already file URLs
/// without special-casing specific drives or user directories.
pub fn to_file_url(path: &Path) -> String {
    let raw = path.to_string_lossy();
    // std::fs::canonicalize on Windows returns verbatim `\\?\` paths.
    let raw = raw.strip_prefix(r"\\?\UNC\").map(|rest| format!("//{}", rest))
        .or_else(|| raw.strip_prefix(r"\\?\").map(str::to_owned))
        .unwrap_or_else(|| raw.into_owned());
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with("file:///") {
        return normalized;
    }
    if let Some(unc) = normalized.strip_prefix("//") {
        return format!("file://{}", unc);
    }
    let trimmed = normalized.trim_start_matches('/');
    let bytes = trimmed.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return format!("file:///{}", trimmed);
    }
    format!("file:///{}", trimmed)
}

/// Read only the top-level `"type"` field of a package.json without a full parse.
///
/// A naive substring check misclassifies packages containing
/// `"repository": { "type": "git" }` or documentation mentioning `"module"`.
pub fn is_esm_package(text: &str) -> bool {
    let b = text.as_bytes();
    let mut i = 0;
    let mut depth = 0;
    while i < b.len() {
        match b[i] {
            b'"' => {
                let start = i;
                i += 1;
                while i < b.len() {
                    if b[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                if depth == 1 && &text[start..i.min(b.len())] == "\"type\"" {
                    let mut j = i;
                    while j < b.len() && b[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < b.len() && b[j] == b':' {
                        j += 1;
                        while j < b.len() && b[j].is_ascii_whitespace() {
                            j += 1;
                        }
                        return text[j..].starts_with("\"module\"");
                    }
                }
            }
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                if depth > 0 {
                    depth -= 1;
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }
    false
}

/// Resolve the module format for a file: 0 = commonjs, 1 = module, 2 = json.
pub fn module_format(path: &Path) -> u8 {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    if name.ends_with(".json") {
        return FORMAT_JSON;
    }
    if name.ends_with(".mjs") {
        return FORMAT_MODULE;
    }
    if name.ends_with(".cjs") {
        return FORMAT_COMMONJS;
    }
    let mut cur = path.parent();
    while let Some(dir) = cur {
        let pkg = dir.join("package.json");
        if let Ok(text) = fs::read_to_string(&pkg) {
            return if is_esm_package(&text) { FORMAT_MODULE } else { FORMAT_COMMONJS };
        }
        cur = dir.parent();
    }
    FORMAT_COMMONJS
}

/// Directory-memoized variant of [`module_format`] for pack building.
pub fn format_resolver() -> impl FnMut(&Path) -> u8 {
    let mut cache: HashMap<PathBuf, u8> = HashMap::new();
    move |path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name.ends_with(".json") {
            return FORMAT_JSON;
        }
        if name.ends_with(".mjs") {
            return FORMAT_MODULE;
        }
        if name.ends_with(".cjs") {
            return FORMAT_COMMONJS;
        }
        let mut cur = path.parent();
        while let Some(dir) = cur {
            if let Some(&fmt) = cache.get(dir) {
                return fmt;
            }
            let pkg = dir.join("package.json");
            if let Ok(text) = fs::read_to_string(&pkg) {
                let fmt = if is_esm_package(&text) { FORMAT_MODULE } else { FORMAT_COMMONJS };
                cache.insert(dir.to_path_buf(), fmt);
                return fmt;
            }
            cur = dir.parent();
        }
        FORMAT_COMMONJS
    }
}

/// Resolve the Electron executable to supervise from the native launcher's location.
///
/// `DSH_FAST_APP` may override the target for custom installations; otherwise
/// the executable is derived from the launcher's own directory (either beside
/// it or two levels up when shipped under `resources/native/`).
pub fn resolve_app_executable(exe_dir: &Path, override_path: Option<&str>) -> Option<PathBuf> {
    if let Some(value) = override_path {
        let candidate = PathBuf::from(value);
        if candidate.is_file() {
            return Some(candidate);
        }
        return None;
    }
    let exe_name = if cfg!(windows) {
        "DeepSeek Harness.exe"
    } else {
        "DeepSeek Harness"
    };
    let mut candidates = vec![exe_dir.join(exe_name)];
    if let Some(parent) = exe_dir.parent() {
        candidates.push(parent.join(exe_name));
        if let Some(grandparent) = parent.parent() {
            candidates.push(grandparent.join(exe_name));
        }
    }
    candidates.into_iter().find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_top_level_esm_only() {
        assert!(is_esm_package(r#"{"name":"x","type":"module"}"#));
        assert!(!is_esm_package(r#"{"name":"x","type":"commonjs"}"#));
        assert!(!is_esm_package(r#"{"repository":{"type":"git"},"type":"commonjs"}"#));
        assert!(!is_esm_package(r#"{"description":"\"type\": \"module\""}"#));
        assert!(!is_esm_package(r#"{"exports":{"type":"module"}}"#));
        assert!(is_esm_package("{\n  \"name\": \"x\",\n  \"type\": \"module\"\n}\n"));
    }

    #[test]
    fn converts_windows_paths_to_file_urls() {
        assert_eq!(
            to_file_url(Path::new(r"D:\dsh-new\resources\app\index.js")),
            "file:///D:/dsh-new/resources/app/index.js"
        );
        assert_eq!(
            to_file_url(Path::new(r"C:\Users\anyone\app.js")),
            "file:///C:/Users/anyone/app.js"
        );
        assert_eq!(
            to_file_url(Path::new(r"\\server\share\app.js")),
            "file://server/share/app.js"
        );
        assert_eq!(
            to_file_url(Path::new(r"\\?\D:\dsh-new\app.js")),
            "file:///D:/dsh-new/app.js"
        );
        assert_eq!(
            to_file_url(Path::new(r"\\?\UNC\server\share\app.js")),
            "file://server/share/app.js"
        );
        assert_eq!(
            to_file_url(Path::new("file:///E:/opt/app.js")),
            "file:///E:/opt/app.js"
        );
    }

    #[test]
    fn classifies_explicit_extensions_before_package_json() {
        let dir = std::env::temp_dir();
        assert_eq!(module_format(&dir.join("a.json")), FORMAT_JSON);
        assert_eq!(module_format(&dir.join("a.mjs")), FORMAT_MODULE);
        assert_eq!(module_format(&dir.join("a.cjs")), FORMAT_COMMONJS);
    }
}
