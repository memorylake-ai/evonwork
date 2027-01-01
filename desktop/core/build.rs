use std::{env, fs, path::PathBuf};

fn main() {
    let assets = PathBuf::from("../../src/evoninfer/static")
        .canonicalize()
        .unwrap();
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for scope in ["console", "work"] {
        let manifest = format!("{scope}-assets.txt");
        println!("cargo:rerun-if-changed={manifest}");
        let mut entries = String::new();
        for name in fs::read_to_string(manifest).unwrap().lines() {
            let path = assets.join(name);
            assert!(path.canonicalize().unwrap().starts_with(&assets));
            println!("cargo:rerun-if-changed={}", path.display());
            let kind = match path.extension().and_then(|e| e.to_str()) {
                Some("html") => "text/html; charset=utf-8",
                Some("js") => "text/javascript; charset=utf-8",
                Some("css") => "text/css; charset=utf-8",
                Some("woff2") => "font/woff2",
                Some("png") => "image/png",
                _ => panic!("Unknown web asset {name}"),
            };
            entries += &format!(
                "\"/{name}\" => Some(({kind:?},include_bytes!({path:?}) as &'static [u8])),\n"
            );
        }
        fs::write(
            out.join(format!("{scope}-assets.rs")),
            format!("match path {{ {entries} _=>None }}"),
        )
        .unwrap();
    }
}
