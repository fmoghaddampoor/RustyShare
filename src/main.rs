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
    parse_flag_path(args, "--dump-views")
}

fn parse_flag_path(args: &[String], flag: &str) -> Option<PathBuf> {
    let mut i = 1;
    while i < args.len() {
        if args[i] == flag && i + 1 < args.len() {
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
            renderer: eframe::Renderer::Wgpu,
            wgpu_options: build_wgpu_options(),
            ..Default::default()
        };
        return eframe::run_native(
            "RustyShare",
            options,
            Box::new(move |cc| Ok(Box::new(RustyShareApp::new_for_view_dump(cc, dump_dir)))),
        );
    }

    let upload_arg = parse_flag_path(&args, "--upload");
    let edit_arg = parse_flag_path(&args, "--edit");

    let Some(_instance_guard) = acquire_single_instance_mutex() else {
        let settings = rustyshare::config::AppSettings::load();
        if let Some(ref p) = upload_arg {
            let _ = rustyshare::ipc::IpcClient::send(
                settings.mcp_ipc_port,
                &rustyshare::ipc::IpcRequest::UploadFile { file_path: p.clone() },
            );
            return Ok(());
        }
        if let Some(ref p) = edit_arg {
            let _ = rustyshare::ipc::IpcClient::send(
                settings.mcp_ipc_port,
                &rustyshare::ipc::IpcRequest::OpenEditor { file_path: p.clone() },
            );
            focus_existing_rustyshare_window();
            return Ok(());
        }
        focus_existing_rustyshare_window();
        return Ok(());
    };
    let _log_path = init_session_logger(false);
    set_crash_breadcrumb("startup");

    let start_minimized = args.iter().any(|a| a == "--minimized" || a == "--tray");
    log::info!(
        "Launching GUI (args={:?}, start_minimized={}, renderer=Wgpu)",
        args,
        start_minimized
    );
    let app_icon = Arc::new(egui::IconData {
        rgba: build_app_icon_rgba(64, false),
        width: 64,
        height: 64,
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_decorations(false)
        .with_icon(app_icon)
        .with_taskbar(true)
        .with_active(!start_minimized)
        .with_title(concat!("RustyShare v", env!("CARGO_PKG_VERSION")))
        .with_visible(!start_minimized);
    if start_minimized {
        viewport = viewport
            .with_position([-32000.0, -32000.0])
            .with_inner_size([16.0, 16.0]);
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
            .with_min_inner_size([800.0, 520.0])
            .with_position([work_x, work_y])
            .with_inner_size([work_w, work_h]);
    }
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: build_wgpu_options(),
        ..Default::default()
    };

    let res = eframe::run_native(
        concat!("RustyShare v", env!("CARGO_PKG_VERSION")),
        options,
        Box::new(move |cc| Ok(Box::new(RustyShareApp::new(cc, start_minimized)))),
    );
    match &res {
        Ok(()) => log::info!("eframe::run_native returned Ok(())"),
        Err(err) => log_fatal_note(&format!("eframe::run_native failed: {err}")),
    }
    res
}

fn build_wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut create_new = eframe::egui_wgpu::WgpuSetupCreateNew::default();
    let default_backends = if cfg!(target_os = "windows") {
        wgpu::Backends::DX12
    } else {
        wgpu::Backends::PRIMARY
    };
    create_new.instance_descriptor.backends = wgpu::Backends::from_env().unwrap_or(default_backends);
    create_new.native_adapter_selector = Some(Arc::new(|adapters, surface| {
        let best = adapters
            .iter()
            .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
            .min_by_key(|a| {
                let info = a.get_info();
                let device_rank = match info.device_type {
                    wgpu::DeviceType::DiscreteGpu => 0u8,
                    wgpu::DeviceType::IntegratedGpu => 1u8,
                    wgpu::DeviceType::VirtualGpu => 2u8,
                    wgpu::DeviceType::Cpu => 3u8,
                    wgpu::DeviceType::Other => 4u8,
                };
                let backend_rank = match info.backend {
                    wgpu::Backend::Dx12 => 0u8,
                    wgpu::Backend::Vulkan => 1u8,
                    _ => 2u8,
                };
                (device_rank, backend_rank)
            })
            .cloned();
        match best {
            Some(adapter) => {
                let info = adapter.get_info();
                log::info!(
                    "Selected wgpu adapter: '{}' (backend={:?}, type={:?})",
                    info.name,
                    info.backend,
                    info.device_type
                );
                Ok(adapter)
            }
            None => Err("No compatible wgpu adapter found for surface".to_string()),
        }
    }));
    eframe::egui_wgpu::WgpuConfiguration {
        wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(create_new),
        ..Default::default()
    }
}