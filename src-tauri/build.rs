fn main() {
    // Listing the commands gives each one a permission, so only windows named
    // in a capability can call it.
    let commands = &[
        "get_state",
        "start",
        "pause",
        "resume",
        "add_time",
        "cancel",
        "dismiss",
        "parse_time",
        "quit",
        "start_update",
    ];
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(commands));
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("tauri-build failed: {error:#}");
    }
}
