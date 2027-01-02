//! Optional Rust single-file module pack builder (DSHPACK1).
//!
//! Produces the same byte format as `buildModulePack` in `@deepseek-ai/dsh-app-boot`
//! while reading dependency trees concurrently with a bounded thread pool.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use dsh_windows_accelerator::{
    format_resolver, to_file_url, DEFAULT_MAX_FILE_BYTES, DEFAULT_THREADS, MAGIC,
};

#[cfg(windows)]
mod win {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }

    pub fn atomic_replace(from: &Path, to: &Path) -> std::io::Result<()> {
        let wide = |p: &Path| -> Vec<u16> {
            OsStr::new(p).encode_wide().chain(std::iter::once(0)).collect()
        };
        let a = wide(from);
        let b = wide(to);
        // MOVEFILE_REPLACE_EXISTING
        let ok = unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 1) };
        if ok == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
    }
}

#[cfg(not(windows))]
mod win {
    use std::path::Path;

    pub fn atomic_replace(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::rename(from, to)
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, max_file_bytes: u64) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.ends_with(".bak") || name.starts_with('.') {
            continue;
        }
        let ty = match entry.file_type() {
            Ok(ty) => ty,
            Err(_) => continue,
        };
        if ty.is_dir() {
            if name == "cache" || name == "compile" || name == "compile-new" {
                continue;
            }
            subdirs.push(path);
        } else if ty.is_file()
            && (name.ends_with(".js") || name.ends_with(".mjs") || name.ends_with(".json") || name.ends_with(".cjs"))
        {
            if let Ok(md) = entry.metadata() {
                if md.len() <= max_file_bytes {
                    out.push(path);
                }
            }
        }
    }
    for dir in subdirs {
        walk(&dir, out, max_file_bytes);
    }
}

fn parse_args() -> Result<(PathBuf, Vec<PathBuf>, usize, u64), String> {
    let mut out = None;
    let mut roots = Vec::new();
    let mut threads = DEFAULT_THREADS;
    let mut max_file_bytes = DEFAULT_MAX_FILE_BYTES;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(args.next().ok_or("--out requires a path")?)),
            "--threads" => threads = args.next().ok_or("--threads requires a number")?.parse().map_err(|_| "invalid --threads")?,
            "--max-file-bytes" => max_file_bytes = args.next().ok_or("--max-file-bytes requires a number")?.parse().map_err(|_| "invalid --max-file-bytes")?,
            "--help" | "-h" => {
                return Err("usage: dsh-pack --out <pack> [--threads N] [--max-file-bytes N] <root> [<extra_root>...]".into());
            }
            other if other.starts_with('-') => return Err(format!("unknown option: {}", other)),
            other => roots.push(PathBuf::from(other)),
        }
    }
    let out = out.ok_or("missing --out <pack>")?;
    if roots.is_empty() {
        return Err("at least one root directory is required".into());
    }
    let roots = roots.into_iter().map(|root| {
        fs::canonicalize(&root).unwrap_or(root)
    }).collect();
    Ok((out, roots, threads.max(1), max_file_bytes))
}

fn main() {
    let t0 = Instant::now();
    let (out_path, roots, threads, max_file_bytes) = match parse_args() {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("{}", message);
            std::process::exit(2);
        }
    };

    let mut files: Vec<PathBuf> = Vec::new();
    for root in &roots {
        walk(root, &mut files, max_file_bytes);
    }
    files.sort();
    files.dedup();
    eprintln!("discovered {} files in {} ms", files.len(), t0.elapsed().as_millis());

    let contents: Mutex<Vec<(usize, Vec<u8>)>> = Mutex::new(Vec::with_capacity(files.len()));
    let errors = Mutex::new(0usize);
    std::thread::scope(|scope| {
        let chunk = (files.len() + threads - 1) / threads;
        for t in 0..threads {
            let start = t * chunk;
            if start >= files.len() {
                break;
            }
            let end = (start + chunk).min(files.len());
            let slice = &files[start..end];
            let contents = &contents;
            let errors = &errors;
            scope.spawn(move || {
                let mut local = Vec::with_capacity(slice.len());
                for (i, p) in slice.iter().enumerate() {
                    match fs::read(p) {
                        Ok(buf) => local.push((start + i, buf)),
                        Err(_) => *errors.lock().unwrap() += 1,
                    }
                }
                contents.lock().unwrap().extend(local);
            });
        }
    });
    let mut contents = contents.into_inner().unwrap();
    contents.sort_by_key(|(i, _)| *i);
    eprintln!("read {} files ({} errors) in {} ms", contents.len(), errors.into_inner().unwrap(), t0.elapsed().as_millis());

    let mut format_of = format_resolver();
    let total_payload: u64 = contents.iter().map(|(_, b)| b.len() as u64).sum();
    let mut index = String::with_capacity(files.len() * 110);
    index.push_str(&format!("{}\n", contents.len()));
    let mut payload = Vec::with_capacity(total_payload as usize);
    for (idx, buf) in &contents {
        let path = &files[*idx];
        let fmt = format_of(path);
        let url = to_file_url(path);
        index.push_str(&format!("{}\t{}\t{}\t{}\n", payload.len(), buf.len(), fmt, url));
        payload.extend_from_slice(buf);
    }

    let mut out = Vec::with_capacity(16 + index.len() + payload.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(index.len() as u64).to_le_bytes());
    out.extend_from_slice(index.as_bytes());
    out.extend_from_slice(&payload);

    if let Some(parent) = out_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = out_path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, &out).expect("write temporary pack");
    win::atomic_replace(&tmp, &out_path).expect("replace pack atomically");
    eprintln!(
        "packed {} files, {:.1} MB index + {:.1} MB payload -> {} in {} ms",
        contents.len(),
        index.len() as f64 / 1048576.0,
        payload.len() as f64 / 1048576.0,
        out_path.display(),
        t0.elapsed().as_millis()
    );
}
