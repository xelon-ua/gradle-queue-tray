use embed_manifest::{embed_manifest, new_manifest};

fn main() {
    // Sharp on every screen, and the look of the controls of today.
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        embed_manifest(new_manifest("gradle-queue-tray")).expect("the manifest of the app");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
