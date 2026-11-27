use crate::mcp::protocol::McpToolDefinition;
use serde_json::json;

/// Returns all 13 MCP tools exposed by RustyShare for AI control.
pub fn list_mcp_tools() -> Vec<McpToolDefinition> {
    let annotation_schema = json!({
        "type": "array",
        "description": "Optional list of ShareX-style annotations to draw onto the image",
        "items": {
            "type": "object",
            "required": ["type"],
            "properties": {
                "type": {
                    "type": "string",
                    "enum": [
                        "rectangle", "ellipse", "line", "arrow",
                        "freehand", "highlighter", "text",
                        "speech_balloon", "step_badge", "blur", "pixelate"
                    ]
                },
                "x": { "type": "number" },
                "y": { "type": "number" },
                "width": { "type": "number" },
                "height": { "type": "number" },
                "x1": { "type": "number" },
                "y1": { "type": "number" },
                "x2": { "type": "number" },
                "y2": { "type": "number" },
                "tail_x": { "type": "number" },
                "tail_y": { "type": "number" },
                "text": { "type": "string" },
                "number": { "type": "integer" },
                "radius": { "type": "number" },
                "block_size": { "type": "integer" },
                "stroke_width": { "type": "number" },
                "font_size": { "type": "number" },
                "points": { "type": "array", "items": { "type": "array", "items": { "type": "number" } } },
                "color": { "type": "array", "items": { "type": "integer" } },
                "stroke_color": { "type": "array", "items": { "type": "integer" } },
                "fill_color": { "type": ["array", "null"], "items": { "type": "integer" } },
                "text_color": { "type": "array", "items": { "type": "integer" } },
                "background_color": { "type": ["array", "null"], "items": { "type": "integer" } }
            }
        }
    });

    vec![
        McpToolDefinition {
            name: "get_status",
            description: "Get RustyShare status including GUI connection, active recording state, output directory, and history count.",
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "list_monitors",
            description: "List all attached Windows display monitors with index, device name, virtual coordinates, and primary flag.",
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "list_audio_devices",
            description: "List active Windows WASAPI desktop output (loopback) and microphone input devices.",
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "capture_snapshot",
            description: "Capture a desktop screenshot (fullscreen, primary, monitor, region, active_window, or interactive ShareX overlay), optionally apply annotations, save to history, and copy to clipboard.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["fullscreen", "primary", "monitor", "region", "active_window", "interactive"],
                        "default": "fullscreen"
                    },
                    "x": { "type": "integer", "description": "Left X coordinate for region mode" },
                    "y": { "type": "integer", "description": "Top Y coordinate for region mode" },
                    "width": { "type": "integer", "description": "Width in pixels for region mode" },
                    "height": { "type": "integer", "description": "Height in pixels for region mode" },
                    "monitor_index": { "type": "integer", "description": "0-based monitor index for monitor mode" },
                    "copy_to_clipboard": { "type": "boolean" },
                    "annotations": annotation_schema
                },
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "annotate_image",
            description: "Apply ShareX-style annotations (arrows, rectangles, ellipses, text, speech balloons, step badges, blur, pixelate) to an existing captured image.",
            input_schema: json!({
                "type": "object",
                "required": ["annotations"],
                "properties": {
                    "history_id": { "type": "string", "description": "UUID of an entry in RustyShare history" },
                    "file_path": { "type": "string", "description": "Path to an image file if history_id is not specified" },
                    "overwrite": { "type": "boolean", "default": false, "description": "Overwrite original file or create a new annotated copy" },
                    "annotations": annotation_schema
                },
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "open_editor",
            description: "Open a captured image inside the interactive ShareX-style GUI editor.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "history_id": { "type": "string" },
                    "file_path": { "type": "string" }
                },
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "start_video_recording",
            description: "Start recording an MP4 video with optional desktop loopback sound and user microphone audio.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "monitor_index": { "type": "integer" },
                    "fps": { "type": "integer", "minimum": 5, "maximum": 60 },
                    "record_desktop_audio": { "type": "boolean" },
                    "record_microphone": { "type": "boolean" },
                    "desktop_device": { "type": "string" },
                    "mic_device": { "type": "string" },
                    "duration_seconds": { "type": "number", "description": "Optional auto-stop duration in seconds" }
                },
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "start_gif_recording",
            description: "Start recording an animated GIF of the desktop or a specified screen region.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "x": { "type": "integer" },
                    "y": { "type": "integer" },
                    "width": { "type": "integer" },
                    "height": { "type": "integer" },
                    "monitor_index": { "type": "integer" },
                    "fps": { "type": "integer", "minimum": 2, "maximum": 30 },
                    "scale": { "type": "number", "minimum": 0.25, "maximum": 1.0 },
                    "duration_seconds": { "type": "number", "description": "Optional auto-stop duration in seconds" }
                },
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "stop_recording",
            description: "Stop the currently active video or GIF recording, finalize the file, and record it into history.",
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "list_history",
            description: "List captured images, GIFs, and videos from RustyShare history with optional media type filter and search query.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "media_type": { "type": "string", "enum": ["all", "image", "gif", "video"], "default": "all" },
                    "search": { "type": "string", "default": "" },
                    "limit": { "type": "integer", "default": 50, "minimum": 1, "maximum": 500 }
                },
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "delete_history_item",
            description: "Delete a history entry by ID and optionally delete its media file from disk.",
            input_schema: json!({
                "type": "object",
                "required": ["id"],
                "properties": {
                    "id": { "type": "string" },
                    "delete_file": { "type": "boolean", "default": false }
                },
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "get_settings",
            description: "Read the current RustyShare settings (theme, output folder, formats, video/audio, GIF, hotkeys, and MCP IPC).",
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "update_settings",
            description: "Update RustyShare settings such as theme ('dark'|'light'), output_directory, video/audio options, gif options, or after_capture tasks.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "theme": { "type": "string", "enum": ["dark", "light"] },
                    "always_on_top": { "type": "boolean" },
                    "output_directory": { "type": "string" },
                    "start_minimized_to_tray": { "type": "boolean" },
                    "close_to_tray": { "type": "boolean" },
                    "copy_image_to_clipboard": { "type": "boolean" },
                    "save_image_to_file": { "type": "boolean" },
                    "open_in_editor": { "type": "boolean" },
                    "video_fps": { "type": "integer" },
                    "video_bitrate_kbps": { "type": "integer" },
                    "record_desktop_audio": { "type": "boolean" },
                    "record_microphone": { "type": "boolean" },
                    "desktop_volume": { "type": "number" },
                    "microphone_volume": { "type": "number" },
                    "gif_fps": { "type": "integer" },
                    "gif_scale": { "type": "number" }
                },
                "additionalProperties": false
            }),
        },
        McpToolDefinition {
            name: "ocr_image",
            description: "Extract text from an image file, history item, or screen region using Windows OCR.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "history_id": { "type": "string", "description": "UUID of an image entry in RustyShare history" },
                    "file_path": { "type": "string", "description": "Path to an image file on disk" },
                    "x": { "type": "integer", "description": "Optional screen region X to capture and OCR" },
                    "y": { "type": "integer", "description": "Optional screen region Y to capture and OCR" },
                    "width": { "type": "integer", "description": "Optional screen region width" },
                    "height": { "type": "integer", "description": "Optional screen region height" },
                    "language": { "type": "string", "description": "Optional BCP-47 language tag (e.g. 'en-US')" }
                },
                "additionalProperties": false
            }),
        },
    ]
}