//! Embeds the built frontend (`app/dist`) so one binary can serve the UI.
//!
//! `bun run build` in `app/` runs before the app is built, and CI builds the
//! frontend before cargo; a checkout that has not built it yet still compiles,
//! and the server explains what to run instead of serving a page.

use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set");
    let dist = Path::new(&manifest).join("../../app/dist");
    println!("cargo:rerun-if-changed={}", dist.display());

    let mut out = String::from("pub static ASSETS: &[(&str, &[u8], &str)] = &[\n");
    if dist.is_dir() {
        let mut files = Vec::new();
        walk(&dist, &dist, &mut files);
        files.sort();
        for rel in files {
            let abs = dist.join(&rel);
            println!("cargo:rerun-if-changed={}", abs.display());
            out.push_str(&format!(
                "    ({:?}, include_bytes!({:?}), {:?}),\n",
                rel,
                abs.to_string_lossy(),
                mime(&rel),
            ));
        }
    }
    out.push_str("];\n");

    let path = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set")).join("assets.rs");
    fs::write(&path, out).expect("write assets.rs");
}

/// Paths relative to `root`, `/` separated, hidden files left out.
fn walk(root: &Path, dir: &Path, files: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            walk(root, &path, files);
        } else if let Ok(rel) = path.strip_prefix(root) {
            files.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}
