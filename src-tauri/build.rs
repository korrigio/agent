use tauri_build::{Attributes, WindowsAttributes};

fn main() {
    let mut attributes = Attributes::new();
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|system| system == "windows") {
        // Tauri would put its manifest only into the app. The test programs contain the same dialog code, and
        // without the manifest Windows does not start them.
        attributes = attributes.windows_attributes(WindowsAttributes::new_without_app_manifest());
        let folder = std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets it");
        println!("cargo:rerun-if-changed=windows.manifest");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{folder}\\windows.manifest");
    }
    tauri_build::try_build(attributes).expect("the app's configuration is wrong");
}
