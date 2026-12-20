use crate::audio::{list_desktop_output_devices, list_microphone_devices};
use crate::capture::{
    capture_active_window, capture_monitor, capture_primary_monitor, capture_rect,
    capture_virtual_screen, copy_image_to_clipboard, enumerate_monitors, generate_thumbnail,
    get_primary_monitor_rect, save_image_to_file, CaptureRect,
};
use crate::config::{AppSettings, ThemeMode};
use crate::editor::{annotate_image_file, rasterize_annotations, Annotation};
use crate::history::{HistoryEntry, HistoryStore, MediaFilter, MediaKind};
use crate::ipc::{IpcClient, IpcRequest, IpcResponse};
use crate::mcp::protocol::{
    tool_text_result, JsonRpcRequest, JsonRpcResponse, MCP_PROTOCOL_VERSION,
};
use crate::mcp::tools::list_mcp_tools;
use crate::ocr::{recognize_image_file, recognize_rgba_image};
use crate::recording::{CompletedRecording, RecordingManager};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// Executes MCP requests either via the running tray GUI IPC or in-process core fallback.
pub struct McpServerContext {
    settings: AppSettings,
    history: HistoryStore,
    recorder: Arc<Mutex<RecordingManager>>,
}

impl Default for McpServerContext {
    fn default() -> Self {
        Self::new()
    }
}

impl McpServerContext {
    /// Initializes an MCP context loading current user settings and history.
    pub fn new() -> Self {
        Self {
            settings: AppSettings::load(),
            history: HistoryStore::load_default(),
            recorder: Arc::new(Mutex::new(RecordingManager::new())),
        }
    }

    fn reload(&mut self) {
        self.settings = AppSettings::load();
        self.history.reload_if_modified();
    }

    /// Processes a single JSON-RPC request and returns an optional response (`None` for notifications).
    pub fn handle_request(&mut self, req: JsonRpcRequest) -> Option<JsonRpcResponse> {
        let is_notification = req.id.is_none();
        let id = req.id.unwrap_or(Value::Null);

        let response = match req.method.as_str() {
            "initialize" => JsonRpcResponse::ok(
                id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "rustyshare-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ),
            "notifications/initialized" | "initialized" => {
                if is_notification {
                    return None;
                }
                JsonRpcResponse::ok(id, json!({}))
            }
            "ping" => JsonRpcResponse::ok(id, json!({})),
            "tools/list" => {
                let tools = list_mcp_tools();
                JsonRpcResponse::ok(id, json!({ "tools": tools }))
            }
            "tools/call" => {
                let params = req.params.unwrap_or_else(|| json!({}));
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let result = self.call_tool(name, args);
                JsonRpcResponse::ok(id, result)
            }
            "resources/list" => JsonRpcResponse::ok(
                id,
                json!({
                    "resources": [
                        {
                            "uri": "rustyshare://history",
                            "name": "RustyShare Capture History",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "rustyshare://settings",
                            "name": "RustyShare Application Settings",
                            "mimeType": "application/json"
                        }
                    ]
                }),
            ),
            "resources/read" => {
                self.reload();
                let uri = req
                    .params
                    .as_ref()
                    .and_then(|p| p.get("uri"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match uri {
                    "rustyshare://history" => {
                        let text = serde_json::to_string_pretty(self.history.entries())
                            .unwrap_or_else(|_| "[]".to_string());
                        JsonRpcResponse::ok(
                            id,
                            json!({
                                "contents": [{ "uri": uri, "mimeType": "application/json", "text": text }]
                            }),
                        )
                    }
                    "rustyshare://settings" => {
                        let text = serde_json::to_string_pretty(&self.settings)
                            .unwrap_or_else(|_| "{}".to_string());
                        JsonRpcResponse::ok(
                            id,
                            json!({
                                "contents": [{ "uri": uri, "mimeType": "application/json", "text": text }]
                            }),
                        )
                    }
                    _ => JsonRpcResponse::err(id, -32602, format!("Unknown resource URI: {uri}")),
                }
            }
            other => {
                if is_notification {
                    return None;
                }
                JsonRpcResponse::err(id, -32601, format!("Method not found: {other}"))
            }
        };

        if is_notification {
            None
        } else {
            Some(response)
        }
    }

    fn call_tool(&mut self, name: &str, args: Value) -> Value {
        self.reload();
        match name {
            "get_status" => self.tool_get_status(),
            "list_monitors" => self.tool_list_monitors(),
            "list_audio_devices" => self.tool_list_audio_devices(),
            "capture_snapshot" => self.tool_capture_snapshot(args),
            "annotate_image" => self.tool_annotate_image(args),
            "open_editor" => self.tool_open_editor(args),
            "start_video_recording" => self.tool_start_video_recording(args),
            "start_gif_recording" => self.tool_start_gif_recording(args),
            "stop_recording" => self.tool_stop_recording(),
            "list_history" => self.tool_list_history(args),
            "delete_history_item" => self.tool_delete_history_item(args),
            "get_settings" => tool_text_result(serde_json::to_value(&self.settings).unwrap_or(json!({})), false),
            "update_settings" => self.tool_update_settings(args),
            "ocr_image" => self.tool_ocr_image(args),
            _ => tool_text_result(json!({ "error": format!("Unknown tool: {name}") }), true),
        }
    }

    fn gui_port(&self) -> Option<u16> {
        if self.settings.mcp_ipc_enabled {
            Some(self.settings.mcp_ipc_port)
        } else {
            None
        }
    }

    fn notify_gui_reload(&self) {
        if let Some(port) = self.gui_port() {
            let _ = IpcClient::send(port, &IpcRequest::ReloadFromDisk);
        }
    }

    fn tool_get_status(&self) -> Value {
        let gui_status = self
            .gui_port()
            .and_then(|port| IpcClient::send(port, &IpcRequest::GetStatus).ok());
        let local_recording = self
            .recorder
            .lock()
            .map(|r| r.is_recording())
            .unwrap_or(false);

        match gui_status {
            Some(IpcResponse::Ok {
                is_recording,
                recording_mode,
                elapsed_secs,
                ..
            }) => tool_text_result(
                json!({
                    "gui_running": true,
                    "ipc_port": self.settings.mcp_ipc_port,
                    "is_recording": is_recording || local_recording,
                    "recording_mode": recording_mode,
                    "elapsed_secs": elapsed_secs,
                    "output_directory": self.settings.output_directory,
                    "history_count": self.history.entries().len(),
                    "theme": self.settings.theme
                }),
                false,
            ),
            _ => tool_text_result(
                json!({
                    "gui_running": false,
                    "ipc_port": self.settings.mcp_ipc_port,
                    "is_recording": local_recording,
                    "output_directory": self.settings.output_directory,
                    "history_count": self.history.entries().len(),
                    "theme": self.settings.theme
                }),
                false,
            ),
        }
    }

    fn tool_list_monitors(&self) -> Value {
        let monitors = enumerate_monitors();
        tool_text_result(json!({ "monitors": monitors }), false)
    }

    fn tool_list_audio_devices(&self) -> Value {
        let desktop = list_desktop_output_devices().unwrap_or_default();
        let microphones = list_microphone_devices().unwrap_or_default();
        tool_text_result(
            json!({
                "desktop_outputs": desktop,
                "microphones": microphones
            }),
            false,
        )
    }

    fn tool_capture_snapshot(&mut self, args: Value) -> Value {
        let mode = args
            .get("mode")
            .and_then(|v| v.as_str())
            .unwrap_or("fullscreen")
            .to_string();
        let rect = parse_optional_rect(&args);
        let monitor_index = args
            .get("monitor_index")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize);
        let copy_to_clipboard = args
            .get("copy_to_clipboard")
            .and_then(|v| v.as_bool())
            .unwrap_or(self.settings.after_capture.copy_image_to_clipboard);
        let annotations: Vec<Annotation> = args
            .get("annotations")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();

        if mode == "interactive" {
            if let Some(port) = self.gui_port() {
                if let Ok(resp) = IpcClient::send(
                    port,
                    &IpcRequest::CaptureSnapshot {
                        mode,
                        rect,
                        monitor_index,
                        copy_to_clipboard,
                        annotations,
                    },
                ) {
                    return ipc_response_to_tool(resp);
                }
            }
            return tool_text_result(
                json!({ "error": "Interactive region capture requires the RustyShare GUI app to be running" }),
                true,
            );
        }

        if let Some(port) = self.gui_port() {
            if IpcClient::is_gui_running(port) {
                if let Ok(resp) = IpcClient::send(
                    port,
                    &IpcRequest::CaptureSnapshot {
                        mode: mode.clone(),
                        rect,
                        monitor_index,
                        copy_to_clipboard,
                        annotations: annotations.clone(),
                    },
                ) {
                    return ipc_response_to_tool(resp);
                }
            }
        }

        let captured = match mode.as_str() {
            "primary" => capture_primary_monitor(),
            "monitor" => capture_monitor(monitor_index.unwrap_or(0)),
            "active_window" => capture_active_window(),
            "region" => match rect {
                Some(r) => capture_rect(r),
                None => Err("region mode requires x, y, width, height".to_string()),
            },
            _ => capture_virtual_screen(),
        };

        let frame = match captured {
            Ok(f) => f,
            Err(err) => return tool_text_result(json!({ "error": err }), true),
        };
        let mut image = match frame.to_rgba_image() {
            Ok(img) => img,
            Err(err) => return tool_text_result(json!({ "error": err }), true),
        };
        if !annotations.is_empty() {
            image = rasterize_annotations(&image, &annotations);
        }
        if copy_to_clipboard {
            let _ = copy_image_to_clipboard(&image);
        }

        let ext = self.settings.image_format.extension();
        let output_path = match self.settings.generate_output_path(ext) {
            Ok(p) => p,
            Err(err) => return tool_text_result(json!({ "error": err }), true),
        };
        if let Err(err) = save_image_to_file(&image, &output_path, self.settings.image_format) {
            return tool_text_result(json!({ "error": err }), true);
        }

        let thumb_name = format!(
            "{}_thumb.png",
            output_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("snap")
        );
        let thumb_path = generate_thumbnail(
            &image,
            &AppSettings::thumbnails_directory().join(thumb_name),
            480,
            300,
        )
        .ok();
        let entry = HistoryEntry::new(
            output_path,
            thumb_path,
            MediaKind::Image,
            image.width(),
            image.height(),
            None,
        );
        match self.history.add_entry(entry) {
            Ok(saved) => {
                self.notify_gui_reload();
                tool_text_result(json!({ "captured": saved }), false)
            }
            Err(err) => tool_text_result(json!({ "error": err }), true),
        }
    }

    fn tool_annotate_image(&mut self, args: Value) -> Value {
        let annotations: Vec<Annotation> = match args
            .get("annotations")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
        {
            Some(list) => list,
            None => {
                return tool_text_result(
                    json!({ "error": "Invalid or missing 'annotations' array" }),
                    true,
                )
            }
        };
        let overwrite = args
            .get("overwrite")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let Some(input_path) = self.resolve_target_path(&args) else {
            return tool_text_result(
                json!({ "error": "Specify a valid 'history_id' or 'file_path'" }),
                true,
            );
        };
        let ext = self.settings.image_format.extension();
        let output_path = if overwrite {
            input_path.clone()
        } else {
            match self.settings.generate_output_path(ext) {
                Ok(p) => p,
                Err(err) => return tool_text_result(json!({ "error": err }), true),
            }
        };

        let (w, h, rendered) = match annotate_image_file(
            &input_path,
            &output_path,
            &annotations,
            self.settings.image_format,
        ) {
            Ok(res) => res,
            Err(err) => return tool_text_result(json!({ "error": err }), true),
        };
        let thumb_name = format!(
            "{}_thumb.png",
            output_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("annotated")
        );
        let thumb_path = generate_thumbnail(
            &rendered,
            &AppSettings::thumbnails_directory().join(thumb_name),
            480,
            300,
        )
        .ok();

        let entry = if overwrite {
            self.history
                .refresh_entry_file(&output_path, w, h, thumb_path)
                .ok()
                .flatten()
                .unwrap_or_else(|| {
                    HistoryEntry::new(output_path.clone(), None, MediaKind::Image, w, h, None)
                })
        } else {
            let new_entry = HistoryEntry::new(
                output_path.clone(),
                thumb_path,
                MediaKind::Image,
                w,
                h,
                None,
            );
            let _ = self.history.add_entry(new_entry.clone());
            new_entry
        };
        self.notify_gui_reload();
        tool_text_result(json!({ "annotated": entry }), false)
    }

    fn tool_open_editor(&self, args: Value) -> Value {
        let Some(path) = self.resolve_target_path(&args) else {
            return tool_text_result(
                json!({ "error": "Specify a valid 'history_id' or 'file_path'" }),
                true,
            );
        };
        if let Some(port) = self.gui_port() {
            match IpcClient::send(port, &IpcRequest::OpenEditor { file_path: path }) {
                Ok(resp) => return ipc_response_to_tool(resp),
                Err(err) => return tool_text_result(json!({ "error": err }), true),
            }
        }
        tool_text_result(json!({ "error": "GUI IPC is disabled in settings" }), true)
    }

    fn tool_start_video_recording(&mut self, args: Value) -> Value {
        let rect = parse_optional_rect(&args);
        let monitor_index = args
            .get("monitor_index")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize);
        let fps = args.get("fps").and_then(|v| v.as_u64()).map(|v| v as u32);
        let record_desktop_audio = args.get("record_desktop_audio").and_then(|v| v.as_bool());
        let record_microphone = args.get("record_microphone").and_then(|v| v.as_bool());
        let desktop_device = args
            .get("desktop_device")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let mic_device = args
            .get("mic_device")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let duration_seconds = args.get("duration_seconds").and_then(|v| v.as_f64());

        if let Some(port) = self.gui_port() {
            if IpcClient::is_gui_running(port) {
                if let Ok(resp) = IpcClient::send(
                    port,
                    &IpcRequest::StartVideoRecording {
                        rect,
                        monitor_index,
                        fps,
                        record_desktop_audio,
                        record_microphone,
                        desktop_device: desktop_device.clone(),
                        mic_device: mic_device.clone(),
                        duration_seconds,
                    },
                ) {
                    return ipc_response_to_tool(resp);
                }
            }
        }

        let target_rect = resolve_recording_rect(rect, monitor_index);
        let mut settings = self.settings.clone();
        if let Some(v) = fps {
            settings.video.fps = v;
        }
        if let Some(v) = record_desktop_audio {
            settings.video.record_desktop_audio = v;
        }
        if let Some(v) = record_microphone {
            settings.video.record_microphone = v;
        }
        if desktop_device.is_some() {
            settings.video.desktop_audio_device = desktop_device;
        }
        if mic_device.is_some() {
            settings.video.microphone_device = mic_device;
        }

        let start_res = {
            let mut rec = self.recorder.lock().unwrap();
            rec.start_video(target_rect, &settings, duration_seconds)
        };
        match start_res {
            Ok(path) => {
                if let Some(secs) = duration_seconds {
                    std::thread::sleep(std::time::Duration::from_secs_f64(secs + 0.35));
                    let finished = {
                        let mut rec = self.recorder.lock().unwrap();
                        rec.poll_finished().or_else(|| Some(rec.stop()))
                    };
                    if let Some(Ok(done)) = finished {
                        let entry = self.record_completed(done);
                        return tool_text_result(json!({ "completed": entry }), false);
                    }
                }
                tool_text_result(
                    json!({ "status": "recording_started", "output_path": path }),
                    false,
                )
            }
            Err(err) => tool_text_result(json!({ "error": err }), true),
        }
    }

    fn tool_start_gif_recording(&mut self, args: Value) -> Value {
        let rect = parse_optional_rect(&args);
        let monitor_index = args
            .get("monitor_index")
            .and_then(|v| v.as_u64())
            .map(|v| v as usize);
        let fps = args.get("fps").and_then(|v| v.as_u64()).map(|v| v as u32);
        let scale = args.get("scale").and_then(|v| v.as_f64()).map(|v| v as f32);
        let duration_seconds = args.get("duration_seconds").and_then(|v| v.as_f64());

        if let Some(port) = self.gui_port() {
            if IpcClient::is_gui_running(port) {
                if let Ok(resp) = IpcClient::send(
                    port,
                    &IpcRequest::StartGifRecording {
                        rect,
                        monitor_index,
                        fps,
                        scale,
                        duration_seconds,
                    },
                ) {
                    return ipc_response_to_tool(resp);
                }
            }
        }

        let target_rect = resolve_recording_rect(rect, monitor_index);
        let mut settings = self.settings.clone();
        if let Some(v) = fps {
            settings.gif.fps = v;
        }
        if let Some(v) = scale {
            settings.gif.scale = v;
        }

        let start_res = {
            let mut rec = self.recorder.lock().unwrap();
            rec.start_gif(target_rect, &settings, duration_seconds)
        };
        match start_res {
            Ok(path) => {
                if let Some(secs) = duration_seconds {
                    std::thread::sleep(std::time::Duration::from_secs_f64(secs + 0.35));
                    let finished = {
                        let mut rec = self.recorder.lock().unwrap();
                        rec.poll_finished().or_else(|| Some(rec.stop()))
                    };
                    if let Some(Ok(done)) = finished {
                        let entry = self.record_completed(done);
                        return tool_text_result(json!({ "completed": entry }), false);
                    }
                }
                tool_text_result(
                    json!({ "status": "gif_recording_started", "output_path": path }),
                    false,
                )
            }
            Err(err) => tool_text_result(json!({ "error": err }), true),
        }
    }

    fn tool_stop_recording(&mut self) -> Value {
        if let Some(port) = self.gui_port() {
            if IpcClient::is_gui_running(port) {
                if let Ok(resp) = IpcClient::send(port, &IpcRequest::StopRecording) {
                    return ipc_response_to_tool(resp);
                }
            }
        }
        let stopped = {
            let mut rec = self.recorder.lock().unwrap();
            rec.stop()
        };
        match stopped {
            Ok(done) => {
                let entry = self.record_completed(done);
                tool_text_result(json!({ "stopped": entry }), false)
            }
            Err(err) => tool_text_result(json!({ "error": err }), true),
        }
    }

    fn record_completed(&mut self, done: CompletedRecording) -> HistoryEntry {
        let kind = match done.mode {
            crate::recording::RecordingMode::Video => MediaKind::Video,
            crate::recording::RecordingMode::Gif => MediaKind::Gif,
            crate::recording::RecordingMode::Audio => MediaKind::Audio,
        };
        let entry = HistoryEntry::new(
            done.file_path,
            done.thumbnail_path,
            kind,
            done.width,
            done.height,
            Some(done.duration_secs),
        );
        let _ = self.history.add_entry(entry.clone());
        self.notify_gui_reload();
        entry
    }

    fn tool_list_history(&self, args: Value) -> Value {
        let media_type = args
            .get("media_type")
            .and_then(|v| v.as_str())
            .unwrap_or("all");
        let search = args.get("search").and_then(|v| v.as_str()).unwrap_or("");
        let limit = args
            .get("limit")
            .and_then(|v| v.as_u64())
            .unwrap_or(50)
            .clamp(1, 500) as usize;
        let filter = match media_type {
            "image" => MediaFilter::Images,
            "gif" => MediaFilter::Gifs,
            "video" => MediaFilter::Videos,
            "audio" => MediaFilter::Audio,
            _ => MediaFilter::All,
        };
        let items: Vec<&HistoryEntry> = self.history.filter(filter, search).into_iter().take(limit).collect();
        tool_text_result(json!({ "count": items.len(), "items": items }), false)
    }

    fn tool_delete_history_item(&mut self, args: Value) -> Value {
        let id = args.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let delete_file = args
            .get("delete_file")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        match self.history.remove_entry(id, delete_file) {
            Ok(true) => {
                self.notify_gui_reload();
                tool_text_result(json!({ "deleted": true, "id": id }), false)
            }
            Ok(false) => tool_text_result(json!({ "error": format!("History ID not found: {id}") }), true),
            Err(err) => tool_text_result(json!({ "error": err }), true),
        }
    }

    fn tool_update_settings(&mut self, args: Value) -> Value {
        if let Some(theme) = args.get("theme").and_then(|v| v.as_str()) {
            let mode = match theme {
                "light" => ThemeMode::Light,
                _ => ThemeMode::Dark,
            };
            self.settings.theme = mode;
            self.settings.theme_preset = Some(crate::config::ThemePreset::from_mode(mode));
        }
        if let Some(preset) = args.get("theme_preset").and_then(|v| v.as_str()) {
            if let Ok(preset) = serde_json::from_value::<crate::config::ThemePreset>(
                serde_json::Value::String(preset.to_owned()),
            ) {
                self.settings.set_theme_preset(preset);
            }
        }
        if let Some(v) = args.get("always_on_top").and_then(|v| v.as_bool()) {
            self.settings.always_on_top = v;
        }
        if let Some(v) = args.get("output_directory").and_then(|v| v.as_str()) {
            self.settings.output_directory = PathBuf::from(v);
        }
        if let Some(v) = args.get("start_minimized_to_tray").and_then(|v| v.as_bool()) {
            self.settings.start_minimized_to_tray = v;
        }
        if let Some(v) = args.get("close_to_tray").and_then(|v| v.as_bool()) {
            self.settings.close_to_tray = v;
        }
        if let Some(v) = args.get("copy_image_to_clipboard").and_then(|v| v.as_bool()) {
            self.settings.after_capture.copy_image_to_clipboard = v;
        }
        if let Some(v) = args.get("save_image_to_file").and_then(|v| v.as_bool()) {
            self.settings.after_capture.save_image_to_file = v;
        }
        if let Some(v) = args.get("open_in_editor").and_then(|v| v.as_bool()) {
            self.settings.after_capture.open_in_editor = v;
        }
        if let Some(v) = args.get("video_fps").and_then(|v| v.as_u64()) {
            self.settings.video.fps = (v as u32).clamp(5, 60);
        }
        if let Some(v) = args.get("video_bitrate_kbps").and_then(|v| v.as_u64()) {
            self.settings.video.bitrate_kbps = (v as u32).clamp(500, 50_000);
        }
        if let Some(v) = args.get("record_desktop_audio").and_then(|v| v.as_bool()) {
            self.settings.video.record_desktop_audio = v;
        }
        if let Some(v) = args.get("record_microphone").and_then(|v| v.as_bool()) {
            self.settings.video.record_microphone = v;
        }
        if let Some(v) = args.get("desktop_volume").and_then(|v| v.as_f64()) {
            self.settings.video.desktop_volume = (v as f32).clamp(0.0, 2.0);
        }
        if let Some(v) = args.get("microphone_volume").and_then(|v| v.as_f64()) {
            self.settings.video.microphone_volume = (v as f32).clamp(0.0, 2.0);
        }
        if let Some(v) = args.get("gif_fps").and_then(|v| v.as_u64()) {
            self.settings.gif.fps = (v as u32).clamp(2, 30);
        }
        if let Some(v) = args.get("gif_scale").and_then(|v| v.as_f64()) {
            self.settings.gif.scale = (v as f32).clamp(0.25, 1.0);
        }

        match self.settings.save() {
            Ok(()) => {
                self.notify_gui_reload();
                tool_text_result(
                    json!({ "updated": true, "settings": self.settings }),
                    false,
                )
            }
            Err(err) => tool_text_result(json!({ "error": err }), true),
        }
    }

    fn tool_ocr_image(&self, args: Value) -> Value {
        let lang = args.get("language").and_then(|v| v.as_str());
        if let Some(rect) = parse_optional_rect(&args) {
            let img = match capture_rect(rect).and_then(|f| f.to_rgba_image()) {
                Ok(i) => i,
                Err(err) => return tool_text_result(json!({ "error": err }), true),
            };
            return match recognize_rgba_image(&img, lang) {
                Ok(res) => tool_text_result(serde_json::to_value(res).unwrap_or(json!({})), false),
                Err(err) => tool_text_result(json!({ "error": err }), true),
            };
        }

        let Some(path) = self.resolve_target_path(&args) else {
            return tool_text_result(
                json!({ "error": "Provide 'history_id', 'file_path', or region (x, y, width, height)" }),
                true,
            );
        };
        match recognize_image_file(&path, lang) {
            Ok(res) => tool_text_result(serde_json::to_value(res).unwrap_or(json!({})), false),
            Err(err) => tool_text_result(json!({ "error": err }), true),
        }
    }

    fn resolve_target_path(&self, args: &Value) -> Option<PathBuf> {
        if let Some(id) = args.get("history_id").and_then(|v| v.as_str()) {
            if let Some(entry) = self.history.find_by_id(id) {
                return Some(entry.file_path.clone());
            }
        }
        args.get("file_path")
            .and_then(|v| v.as_str())
            .map(PathBuf::from)
    }
}

fn parse_optional_rect(args: &Value) -> Option<CaptureRect> {
    let x = args.get("x").and_then(|v| v.as_i64())? as i32;
    let y = args.get("y").and_then(|v| v.as_i64())? as i32;
    let w = args.get("width").and_then(|v| v.as_u64())? as u32;
    let h = args.get("height").and_then(|v| v.as_u64())? as u32;
    if w == 0 || h == 0 {
        return None;
    }
    Some(CaptureRect::new(x, y, w, h))
}

fn resolve_recording_rect(rect: Option<CaptureRect>, monitor_index: Option<usize>) -> CaptureRect {
    if let Some(r) = rect {
        return r;
    }
    if let Some(idx) = monitor_index {
        let monitors = enumerate_monitors();
        if let Some(m) = monitors.get(idx) {
            return m.rect;
        }
    }
    get_primary_monitor_rect()
}

fn ipc_response_to_tool(resp: IpcResponse) -> Value {
    match resp {
        IpcResponse::Ok {
            message,
            entry,
            is_recording,
            recording_mode,
            output_path,
            elapsed_secs,
        } => tool_text_result(
            json!({
                "message": message,
                "entry": entry,
                "is_recording": is_recording,
                "recording_mode": recording_mode,
                "output_path": output_path,
                "elapsed_secs": elapsed_secs
            }),
            false,
        ),
        IpcResponse::Error { message } => tool_text_result(json!({ "error": message }), true),
    }
}

/// Runs the blocking newline-delimited JSON-RPC 2.0 MCP server over `stdin`/`stdout`.
pub fn run_stdio_server() -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    let mut ctx = McpServerContext::new();

    for line_res in stdin.lock().lines() {
        let line = match line_res {
            Ok(l) => l,
            Err(err) => return Err(format!("Failed to read MCP stdin: {err}")),
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response_opt = match serde_json::from_str::<JsonRpcRequest>(trimmed) {
            Ok(req) => ctx.handle_request(req),
            Err(err) => Some(JsonRpcResponse::err(
                Value::Null,
                -32700,
                format!("Parse error: {err}"),
            )),
        };
        if let Some(resp) = response_opt {
            let serialized = serde_json::to_string(&resp)
                .map_err(|err| format!("Failed to serialize MCP response: {err}"))?;
            out.write_all(serialized.as_bytes())
                .and_then(|_| out.write_all(b"\n"))
                .and_then(|_| out.flush())
                .map_err(|err| format!("Failed to write MCP stdout: {err}"))?;
        }
    }
    Ok(())
}