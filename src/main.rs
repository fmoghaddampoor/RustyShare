#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rustyshare::app::RustyShareApp;
use rustyshare::logging::init_session_logger;
use rustyshare::tray::build_app_icon_rgba;
use rustyshare::ui::win32_window::{
    acquire_single_instance_mutex, enable_per_monitor_dpi_awareness, focus_existing_rustyshare_window,
};
use std::sync::Arc;

fn main() -> eframe::Result<()> {
    enable_per_monitor_dpi_awareness();
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--mcp") {
        let _log_path = init_session_logger(false);
        if let Err(err) = rustyshare::mcp::run_stdio_server() {
            eprintln!("RustyShare MCP error: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    let Some(_instance_guard) = acquire_single_instance_mutex() else {
        focus_existing_rustyshare_window();
        return Ok(());
    };
    let _log_path = init_session_logger(false);

    let start_minimized = args.iter().any(|a| a == "--minimized" || a == "--tray");
    let app_icon = Arc::new(egui::IconData {
        rgba: build_app_icon_rgba(64, false),
        width: 64,
        height: 64,
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1140.0, 740.0])
            .with_min_inner_size([800.0, 520.0])
            .with_decorations(false)
            .with_icon(app_icon)
            .with_taskbar(true)
            .with_title("RustyShare")
            .with_visible(!start_minimized),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "RustyShare",
        options,
        Box::new(move |cc| Ok(Box::new(RustyShareApp::new(cc, start_minimized)))),
    )
}