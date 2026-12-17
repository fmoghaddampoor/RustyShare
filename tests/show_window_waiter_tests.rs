use rustyshare::ui::win32_window::{signal_show_window_event, ShowWindowEvent};
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[test]
fn show_window_event_waiter_fires_on_signal_and_stops_on_drop() {
    let name = format!("Local\\RustyShare_Test_ShowWaiter_{}", uuid::Uuid::new_v4());
    let event = ShowWindowEvent::create_named(&name).expect("create named ShowWindowEvent");
    let (tx, rx) = mpsc::channel::<()>();

    let waiter = event
        .spawn_waiter(move || {
            let _ = tx.send(());
        })
        .expect("spawn blocking ShowWindowWaiter");

    assert!(signal_show_window_event(&name));
    rx.recv_timeout(Duration::from_millis(500))
        .expect("waiter should fire on first signal");

    assert!(signal_show_window_event(&name));
    rx.recv_timeout(Duration::from_millis(500))
        .expect("waiter should fire on second signal");

    let drop_start = Instant::now();
    drop(waiter);
    assert!(
        drop_start.elapsed() < Duration::from_millis(500),
        "dropping ShowWindowWaiter took too long: {:?}",
        drop_start.elapsed()
    );
}