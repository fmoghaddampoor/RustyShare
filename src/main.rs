#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rustyshare::app::RustyShareApp;
use rustyshare::logging::{init_session_logger, log_fatal_note, set_crash_breadcrumb};
use rustyshare::tray::build_app_icon_rgba;
use rustyshare::ui::win32_window::{
    acquire_single_instance_mutex, enable_per_monitor_dpi_awareness, focus_existing_rustyshare_window,
};
use std::path::PathBuf;
use std::sync::Arc;

fn parse_dump_views_arg(args: &[String]) -> Option<PathBuf> {
    let mut i = 1;
    while i < args.len() {
        if args[i] == "--dump-views" && i + 1 < args.len() {
            return Some(PathBuf::from(&args[i + 1]));
        }
        i += 1;
    }
    None
}

fn main() -> eframe::Result<()> {
    enable_per_monitor_dpi_awareness();
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--mcp") {
        let _log_path = init_session_logger(false);
        set_crash_breadcrumb("mcp_stdio_server");
        if let Err(err) = rustyshare::mcp::run_stdio_server() {
            log_fatal_note(&format!("RustyShare MCP server exited with error: {err}"));
            eprintln!("RustyShare MCP error: {err}");
            std::process::exit(1);
        }
        return Ok(());
    }

    if let Some(dump_dir) = parse_dump_views_arg(&args) {
        let _log_path = init_session_logger(false);
        set_crash_breadcrumb("dump_views");
        let viewport = egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_inner_size([1440.0, 900.0])
            .with_position([40.0, 30.0])
            .with_taskbar(true)
            .with_title("RustyShare [Visual Audit]")
            .with_visible(true);
        let options = eframe::NativeOptions {
            viewport,
            renderer: eframe::Renderer::Glow,
            ..Default::default()
        };
        return eframe::run_native(
            "RustyShare",
            options,
            Box::new(move |cc| Ok(Box::new(RustyShareApp::new_for_view_dump(cc, dump_dir)))),
        );
    }

    let Some(_instance_guard) = acquire_single_instance_mutex() else {
        focus_existing_rustyshare_window();
        return Ok(());
    };
    let _log_path = init_session_logger(false);
    set_crash_breadcrumb("startup");

    let start_minimized = args.iter().any(|a| a == "--minimized" || a == "--tray");
    log::info!(
        "Launching GUI (args={:?}, start_minimized={}, renderer=Glow)",
        args,
        start_minimized
    );
    let app_icon = Arc::new(egui::IconData {
        rgba: build_app_icon_rgba(64, false),
        width: 64,
        height: 64,
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_min_inner_size([800.0, 520.0])
        .with_decorations(false)
        .with_icon(app_icon)
        .with_taskbar(true)
        .with_title("RustyShare")
        .with_visible(!start_minimized);
    if start_minimized {
        viewport = viewport.with_inner_size([1140.0, 740.0]);
    } else {
        let (work_x, work_y, work_w, work_h) =
            rustyshare::ui::win32_window::get_primary_monitor_work_area_logical();
        log::info!(
            "Work area startup bounds: x={}, y={}, w={}, h={}",
            work_x,
            work_y,
            work_w,
            work_h
        );
        viewport = viewport
            .with_position([work_x, work_y])
            .with_inner_size([work_w, work_h]);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };

    let res = eframe::run_native(
        "RustyShare",
        options,
        Box::new(move |cc| Ok(Box::new(RustyShareApp::new(cc, start_minimized)))),
    );
    match &res {
        Ok(()) => log::info!("eframe::run_native returned Ok(())"),
        Err(err) => log_fatal_note(&format!("eframe::run_native failed: {err}")),
    }
    res
}