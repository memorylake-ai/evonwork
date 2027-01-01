use std::{env, fs, path::PathBuf};

fn main() {
    let assets = PathBuf::from("../../src/evoninfer/static")
        .canonicalize()
        .unwrap();
    println!("cargo:rerun-if-changed={}", assets.display());
    let mut entries = Vec::new();
    for file in fs::read_dir(assets).unwrap() {
        let file = file.unwrap();
        if !file.file_type().unwrap().is_file() {
            continue;
        }
        let path = file.path();
        let kind = match path.extension().and_then(|e| e.to_str()) {
            Some("html") => "text/html; charset=utf-8",
            Some("js") => "text/javascript; charset=utf-8",
            Some("css") => "text/css; charset=utf-8",
            Some("woff2") => "font/woff2",
            Some("png") => "image/png",
            _ => continue,
        };
        let name = file.file_name().into_string().unwrap();
        entries.push(format!(
            "{:?} => Some(({:?},include_bytes!({:?}) as &'static [u8])),",
            format!("/{name}"),
            kind,
            path
        ));
    }
    entries.sort();
    let data = format!("match path {{ {} _=>None }}", entries.join("\n"));
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("assets.rs"),
        data,
    )
    .unwrap();
}
