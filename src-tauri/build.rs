fn main() {
    // Declaring the app commands makes Tauri generate one permission per command
    // (`allow-<command>`). Each window then gets only the commands its
    // capability file grants (ADR-0003).
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "get_app_info",
            "get_config",
            "set_theme",
            "set_dock_enabled",
            "get_dock_state",
            "dock_set_layout",
            "launch_pinned",
            "open_start_menu",
            "log_from_frontend",
            "get_taskbar_snapshot",
            "taskbar_click",
            "taskbar_launch",
            "taskbar_close",
            "taskbar_pin",
            "dock_unpin",
            "dock_reorder_pins",
            "dock_menu_focus",
            "get_guard_status",
            "set_replacement_level",
            "set_safe_mode",
            "restore_windows_taskbar",
            "set_dock_displays",
            "set_dock_reserve_space",
            "get_autostart",
            "set_autostart",
            "get_system_status",
            "system_set_volume",
            "system_set_muted",
            "open_system_surface",
            "get_widgets",
            "widget_command",
            "set_widget_enabled",
            "set_widget_size",
            "set_widget_setting",
        ]),
    ))
    .expect("failed to run tauri-build");
}
