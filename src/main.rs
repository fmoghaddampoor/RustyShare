#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rustyshare::app::{parse_startup_cli_action, run_gpui_app};
use rustyshare::logging::{init_session_logger, log_fatal_note, set_crash_breadcrumb};
use rustyshare::ui::win32_window::{
    acquire_single_instance_mutex, enable_per_monitor_dpi_awareness, focus_existing_rustyshare_window,
};
use std::path::PathBuf;

fn main() {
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
        return;
    }

    let upload_arg = parse_flag_path(&args, "--upload");
    let edit_arg = parse_flag_path(&args, "--edit");

    // Debug-only escape hatch so a QA build can run beside the installed single-instance app.
    let _instance_guard = if cfg!(debug_assertions)
        && std::env::var_os("RUSTYSHARE_QA_INSTANCE").is_some()
    {
        None
    } else {
        let Some(guard) = acquire_single_instance_mutex() else {
            let settings = rustyshare::config::AppSettings::load();
            if let Some(ref p) = upload_arg {
                let _ = rustyshare::ipc::IpcClient::send(
                    settings.mcp_ipc_port,
                    &rustyshare::ipc::IpcRequest::UploadFile { file_path: p.clone() },
                );
                return;
            }
            if let Some(ref p) = edit_arg {
                let _ = rustyshare::ipc::IpcClient::send(
                    settings.mcp_ipc_port,
                    &rustyshare::ipc::IpcRequest::OpenEditor { file_path: p.clone() },
                );
                focus_existing_rustyshare_window();
                return;
            }
            focus_existing_rustyshare_window();
            return;
        };
        Some(guard)
    };

    let _log_path = init_session_logger(false);
    set_crash_breadcrumb("startup");

    let start_minimized = args.iter().any(|a| a == "--minimized" || a == "--tray");
    let pending_startup_cli = parse_startup_cli_action(&args);
    log::info!(
        "Launching GPUI GUI (args={:?}, start_minimized={})",
        args,
        start_minimized
    );

    run_gpui_app(start_minimized, pending_startup_cli);
}

/// Parses `--<flag> <path>` arguments passed to the RustyShare executable.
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