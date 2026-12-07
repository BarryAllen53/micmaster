use embed_manifest::manifest::DpiAwareness;
use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest(new_manifest("MicMaster").dpi_awareness(DpiAwareness::Unaware)).expect("unable to embed manifest");
    }
    println!("cargo::rustc-check-cfg=cfg(local_tests)");
    if std::path::Path::new("src/tests/mod.rs").exists() {
        println!("cargo::rustc-cfg=local_tests");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/tests");
}
