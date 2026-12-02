use rustyshare::ui::win32_window::{signal_show_window_event, ShowWindowEvent};

#[test]
fn show_window_event_signals_and_resets_cleanly() {
    let name = format!("Local\\RustyShare_Test_ShowEvent_{}", uuid::Uuid::new_v4());
    let ev = ShowWindowEvent::create_named(&name).expect("create named ShowWindowEvent");
    assert!(!ev.poll_signaled());

    assert!(signal_show_window_event(&name));
    assert!(ev.poll_signaled());
    assert!(!ev.poll_signaled());
}