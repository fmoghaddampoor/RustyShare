use rustyshare::mcp::protocol::JsonRpcRequest;
use rustyshare::mcp::McpServerContext;
use serde_json::{json, Value};

#[test]
fn mcp_server_handles_initialize_tools_list_and_core_tools() {
    let mut ctx = McpServerContext::new();

    let init_resp = ctx
        .handle_request(JsonRpcRequest {
            jsonrpc: Some("2.0".to_string()),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: Some(json!({})),
        })
        .unwrap();
    assert!(init_resp.error.is_none());
    let init_res = init_resp.result.unwrap();
    assert_eq!(init_res["protocolVersion"], "2024-11-05");

    let list_resp = ctx
        .handle_request(JsonRpcRequest {
            jsonrpc: Some("2.0".to_string()),
            id: Some(json!(2)),
            method: "tools/list".to_string(),
            params: None,
        })
        .unwrap();
    let tools = list_resp.result.unwrap()["tools"].as_array().unwrap().clone();
    assert_eq!(tools.len(), 14);

    let tool_names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    for expected in [
        "get_status",
        "list_monitors",
        "list_audio_devices",
        "capture_snapshot",
        "annotate_image",
        "open_editor",
        "start_video_recording",
        "start_gif_recording",
        "stop_recording",
        "list_history",
        "delete_history_item",
        "get_settings",
        "update_settings",
        "ocr_image",
    ] {
        assert!(tool_names.contains(&expected), "Missing MCP tool {expected}");
    }

    for (idx, tool_name) in ["get_status", "list_monitors", "list_audio_devices", "get_settings"]
        .iter()
        .enumerate()
    {
        let call_resp = ctx
            .handle_request(JsonRpcRequest {
                jsonrpc: Some("2.0".to_string()),
                id: Some(Value::from((idx + 10) as i64)),
                method: "tools/call".to_string(),
                params: Some(json!({ "name": tool_name, "arguments": {} })),
            })
            .unwrap();
        assert!(call_resp.error.is_none());
        let result = call_resp.result.unwrap();
        assert_eq!(result["isError"], false);
    }
}