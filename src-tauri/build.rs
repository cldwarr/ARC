fn main() {
    // Declaring the app commands makes Tauri generate one permission per command
    // (`allow-<command>`). Each window then gets only the commands its
    // capability file grants (ADR-0003).
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_app_info",
            "get_config",
            "set_theme",
            "log_from_frontend",
        ]),
    ))
    .expect("failed to run tauri-build");
}
