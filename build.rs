use embed_manifest::manifest::DpiAwareness;
use embed_manifest::{embed_manifest, new_manifest};

const COMMON_CONTROLS: &str =
    "type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='*' publicKeyToken='6595b64144ccf1df' language='*'";

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest(new_manifest("MicMaster").dpi_awareness(DpiAwareness::Unaware)).expect("unable to embed manifest");
        if std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|env| env == "msvc") {
            println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
            println!("cargo:rustc-link-arg=/MANIFESTDEPENDENCY:{COMMON_CONTROLS}");
        }
    }
    println!("cargo::rustc-check-cfg=cfg(local_tests)");
    if std::path::Path::new("src/tests/mod.rs").exists() {
        println!("cargo::rustc-cfg=local_tests");
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/tests");
}
