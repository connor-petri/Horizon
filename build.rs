use std::path::PathBuf;
use std::process::Command;
use std::{env, fs};

/// Compiles every GLSL shader in `shaders/` to SPIR-V before the crate is built.
///
/// `shaders/gradient.comp` becomes `$OUT_DIR/gradient.comp.spv`, which the
/// engine embeds with:
///
/// ```ignore
/// include_bytes!(concat!(env!("OUT_DIR"), "/gradient.comp.spv"))
/// ```
fn main() {
    // Rebuild whenever anything in shaders/ changes.
    println!("cargo:rerun-if-changed=shaders");

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    for entry in fs::read_dir("shaders").expect("No shaders directory") {
        let path = entry.unwrap().path();
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(extension, "comp" | "vert" | "frag") {
            continue;
        }

        let file_name = path.file_name().unwrap().to_str().unwrap();
        let output = out_dir.join(format!("{file_name}.spv"));

        let status = Command::new("glslangValidator")
            .arg("-V")
            .arg(&path)
            .arg("-o")
            .arg(&output)
            .status()
            .expect(
                "Could not run glslangValidator. Install it with: sudo dnf install glslang",
            );

        if !status.success() {
            panic!("Shader compilation failed: {}", path.display());
        }
    }
}
