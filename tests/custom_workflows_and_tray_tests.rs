use rustyshare::config::{
    CustomWorkflow, HotkeyAction, HotkeyBinding, HotkeySettings, TrayClickAction,
    WorkflowActionKind,
};

#[test]
fn custom_workflows_serde_and_defaults_preserve_builtin_hotkeys() {
    assert_eq!(HotkeyAction::all().len(), 12);

    let mut hk = HotkeySettings::default();
    assert!(hk.custom_workflows.is_empty());

    let mut wf = CustomWorkflow::default();
    wf.name = "Snap & Upload Light".to_string();
    wf.action = WorkflowActionKind::CaptureRegionLight;
    wf.binding = HotkeyBinding::new(true, true, false, false, "K");
    wf.task_override.enabled = true;
    wf.task_override.auto_upload = Some(true);
    hk.custom_workflows.push(wf);

    let json = serde_json::to_string_pretty(&hk).expect("serialize");
    let decoded: HotkeySettings = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded.custom_workflows.len(), 1);
    assert_eq!(decoded.custom_workflows[0].name, "Snap & Upload Light");
    assert_eq!(decoded.custom_workflows[0].action, WorkflowActionKind::CaptureRegionLight);
    assert_eq!(decoded.custom_workflows[0].task_override.auto_upload, Some(true));

    assert!(decoded.custom_workflows[0].binding.display_string().contains("K"));
    assert!(WorkflowActionKind::all().len() >= 20);
}

#[test]
fn tray_click_action_roundtrip_and_labels() {
    for &action in TrayClickAction::all() {
        assert!(!action.label().is_empty());
        let json = serde_json::to_string(&action).expect("serialize");
        let parsed: TrayClickAction = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed, action);
    }
}