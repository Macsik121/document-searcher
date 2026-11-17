//! Build script for Document Searcher.
//!
//! Compiles GTK resources (CSS, UI definitions) into a GResource bundle
//! and sets the `DOCUMENT_SEARCHER_GRESOURCE` environment variable for
//! the main application to embed the compiled resources.

use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=data/resources/gresource.xml");
    println!("cargo:rerun-if-changed=data/resources/styles.css");
    println!("cargo:rerun-if-changed=data/org.gtk.DocumentSearcher.gschema.xml");

    // Only compile GResource on Linux/desktop builds where GTK is available
    // Windows builds use the embedded browser UI (app_win.rs) and don't need GResource
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let feature_desktop = env::var("CARGO_FEATURE_DESKTOP").is_ok();

    if target_os == "linux" || feature_desktop {
        compile_gresource();
    }
}

fn compile_gresource() {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set");
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR not set");

    let gresource_xml = Path::new(&manifest_dir).join("data/resources/gresource.xml");
    let gresource_out = Path::new(&out_dir).join("compiled.gresource");

    // Check if glib-compile-resources is available
    let compiler = find_glib_compile_resources();
    if compiler.is_none() {
        println!(
            "cargo:warning=glib-compile-resources not found; GResource will not be compiled. \
             Install libglib2.0-dev or glib2-devel package."
        );
        return;
    }
    let compiler = compiler.unwrap();

    let status = Command::new(&compiler)
        .args([
            "--target",
            gresource_out.to_str().expect("Invalid output path"),
            gresource_xml.to_str().expect("Invalid gresource.xml path"),
        ])
        .current_dir(&manifest_dir)
        .status();

    match status {
        Ok(status) if status.success() => {
            println!(
                "cargo:rustc-env=DOCUMENT_SEARCHER_GRESOURCE={}",
                gresource_out.display()
            );
        }
        Ok(status) => {
            println!(
                "cargo:warning=glib-compile-resources failed with status: {}",
                status
            );
        }
        Err(e) => {
            println!(
                "cargo:warning=Failed to execute glib-compile-resources: {}",
                e
            );
        }
    }
}

fn find_glib_compile_resources() -> Option<String> {
    // Try common names
    let candidates = ["glib-compile-resources", "glib-compile-resources.exe"];

    for candidate in candidates {
        if Command::new(candidate)
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return Some(candidate.to_string());
        }
    }

    // Try pkg-config
    if let Ok(output) = Command::new("pkg-config")
        .args(["--variable=glib_compile_resources", "gio-2.0"])
        .output()
    {
        if output.status.success() {
            let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !path.is_empty() && Path::new(&path).exists() {
                return Some(path);
            }
        }
    }

    None
}
