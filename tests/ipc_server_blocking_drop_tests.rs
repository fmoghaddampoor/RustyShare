use crossbeam_channel::unbounded;
use rustyshare::ipc::{IpcClient, IpcRequest, IpcResponse, IpcServer, PendingIpcCommand};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn ipc_server_handles_ping_and_status_with_blocking_accept_and_drops_fast() {
    let (cmd_tx, cmd_rx) = unbounded::<PendingIpcCommand>();
    let wake_count = Arc::new(AtomicUsize::new(0));
    let wake_counter = Arc::clone(&wake_count);
    let wake_ui: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        wake_counter.fetch_add(1, Ordering::SeqCst);
    });

    let server = IpcServer::start(0, cmd_tx, wake_ui).expect("start ephemeral IPC server");
    let port = server.port();
    assert!(port > 0);

    let ping_resp = IpcClient::send(port, &IpcRequest::Ping).expect("send Ping");
    assert!(matches!(ping_resp, IpcResponse::Ok { ref message, .. } if message == "pong"));

    let responder = thread::spawn(move || {
        let cmd = cmd_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("receive GetStatus command");
        assert!(matches!(cmd.request, IpcRequest::GetStatus));
        let _ = cmd.reply_tx.send(IpcResponse::Ok {
            message: "Idle".to_string(),
            entry: None,
            is_recording: false,
            recording_mode: None,
            output_path: None,
            elapsed_secs: None,
        });
    });

    let status_resp = IpcClient::send(port, &IpcRequest::GetStatus).expect("send GetStatus");
    assert!(matches!(status_resp, IpcResponse::Ok { ref message, .. } if message == "Idle"));
    responder.join().expect("join responder thread");
    assert_eq!(wake_count.load(Ordering::SeqCst), 1);

    let drop_start = Instant::now();
    drop(server);
    assert!(
        drop_start.elapsed() < Duration::from_millis(500),
        "dropping blocking IpcServer took too long: {:?}",
        drop_start.elapsed()
    );
}