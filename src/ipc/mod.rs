use crate::capture::CaptureRect;
use crate::editor::Annotation;
use crate::history::HistoryEntry;
use crate::recording::RecordingMode;
use crossbeam_channel::{Receiver, Sender};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Requests sent from `rustyshare-mcp` to the running GUI/tray process over localhost TCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    GetStatus,
    CaptureSnapshot {
        mode: String,
        rect: Option<CaptureRect>,
        monitor_index: Option<usize>,
        copy_to_clipboard: bool,
        annotations: Vec<Annotation>,
    },
    StartVideoRecording {
        rect: Option<CaptureRect>,
        monitor_index: Option<usize>,
        fps: Option<u32>,
        record_desktop_audio: Option<bool>,
        record_microphone: Option<bool>,
        desktop_device: Option<String>,
        mic_device: Option<String>,
        duration_seconds: Option<f64>,
    },
    StartGifRecording {
        rect: Option<CaptureRect>,
        monitor_index: Option<usize>,
        fps: Option<u32>,
        scale: Option<f32>,
        duration_seconds: Option<f64>,
    },
    StopRecording,
    OpenEditor {
        file_path: PathBuf,
    },
    UploadFile {
        file_path: PathBuf,
    },
    UploadFromBrowser { url: String },
    ReloadFromDisk,
}

/// Responses returned by the running GUI/tray process over localhost TCP.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IpcResponse {
    Ok {
        message: String,
        #[serde(default)]
        entry: Option<HistoryEntry>,
        #[serde(default)]
        is_recording: bool,
        #[serde(default)]
        recording_mode: Option<RecordingMode>,
        #[serde(default)]
        output_path: Option<PathBuf>,
        #[serde(default)]
        elapsed_secs: Option<f64>,
    },
    Error {
        message: String,
    },
}

/// Envelope delivered to the GUI thread with a one-shot reply channel.
pub struct PendingIpcCommand {
    pub request: IpcRequest,
    pub reply_tx: Sender<IpcResponse>,
}

/// Local TCP JSON-line server hosted by the running tray GUI app.
pub struct IpcServer {
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<JoinHandle<()>>,
    bound_addr: SocketAddr,
}

impl IpcServer {
    /// Binds `127.0.0.1:<port>` and forwards incoming IPC requests onto `cmd_tx`.
    pub fn start(
        port: u16,
        cmd_tx: Sender<PendingIpcCommand>,
        wake_ui: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, String> {
        let addr: SocketAddr = format!("127.0.0.1:{port}")
            .parse()
            .map_err(|err| format!("Invalid IPC socket address: {err}"))?;
        let listener = TcpListener::bind(addr)
            .map_err(|err| format!("Failed to bind IPC port {port}: {err}"))?;
        let bound_addr = listener
            .local_addr()
            .map_err(|err| format!("Failed to read bound IPC address: {err}"))?;

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);

        let handle = thread::Builder::new()
            .name("rustyshare-ipc-server".to_string())
            .spawn(move || {
                while !stop_clone.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _peer)) => {
                            if stop_clone.load(Ordering::Acquire) {
                                break;
                            }
                            let tx = cmd_tx.clone();
                            let wake = Arc::clone(&wake_ui);
                            thread::spawn(move || {
                                handle_ipc_connection(stream, tx, wake);
                            });
                        }
                        Err(err) => {
                            if stop_clone.load(Ordering::Acquire) {
                                break;
                            }
                            log::warn!("IPC accept error: {err}");
                            thread::sleep(Duration::from_millis(50));
                        }
                    }
                }
            })
            .map_err(|err| format!("Failed to spawn IPC server thread: {err}"))?;

        Ok(Self {
            stop_flag,
            join_handle: Some(handle),
            bound_addr,
        })
    }

    /// Returns the bound TCP port.
    pub fn port(&self) -> u16 {
        self.bound_addr.port()
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.bound_addr, Duration::from_millis(200));
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

fn handle_ipc_connection(
    stream: TcpStream,
    cmd_tx: Sender<PendingIpcCommand>,
    wake_ui: Arc<dyn Fn() + Send + Sync>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let Ok(reader_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_stream);
    let mut writer = stream;

    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
        return;
    }

    let response = match serde_json::from_str::<IpcRequest>(line.trim()) {
        Ok(IpcRequest::Ping) => IpcResponse::Ok {
            message: "pong".to_string(),
            entry: None,
            is_recording: false,
            recording_mode: None,
            output_path: None,
            elapsed_secs: None,
        },
        Ok(request) => {
            let (reply_tx, reply_rx): (Sender<IpcResponse>, Receiver<IpcResponse>) =
                crossbeam_channel::bounded(1);
            if cmd_tx.send(PendingIpcCommand { request, reply_tx }).is_ok() {
                wake_ui();
                reply_rx
                    .recv_timeout(Duration::from_secs(20))
                    .unwrap_or_else(|_| IpcResponse::Error {
                        message: "Timed out waiting for RustyShare GUI response".to_string(),
                    })
            } else {
                IpcResponse::Error {
                    message: "RustyShare GUI command channel closed".to_string(),
                }
            }
        }
        Err(err) => IpcResponse::Error {
            message: format!("Invalid IPC request JSON: {err}"),
        },
    };

    if let Ok(encoded) = serde_json::to_string(&response) {
        let _ = writer.write_all(encoded.as_bytes());
        let _ = writer.write_all(b"\n");
        let _ = writer.flush();
    }
}

/// Client used by `rustyshare-mcp` to talk to a running GUI instance.
pub struct IpcClient;

impl IpcClient {
    /// Checks quickly whether the tray GUI app is listening on `127.0.0.1:<port>`.
    pub fn is_gui_running(port: u16) -> bool {
        matches!(Self::send(port, &IpcRequest::Ping), Ok(IpcResponse::Ok { .. }))
    }

    /// Sends an `IpcRequest` to `127.0.0.1:<port>` with a short connect timeout.
    pub fn send(port: u16, request: &IpcRequest) -> Result<IpcResponse, String> {
        let addr: SocketAddr = format!("127.0.0.1:{port}")
            .parse()
            .map_err(|err| format!("Invalid IPC address: {err}"))?;
        let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(350))
            .map_err(|err| format!("GUI IPC unreachable on port {port}: {err}"))?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

        let encoded = serde_json::to_string(request)
            .map_err(|err| format!("Failed to serialize IPC request: {err}"))?;
        stream
            .write_all(encoded.as_bytes())
            .and_then(|_| stream.write_all(b"\n"))
            .and_then(|_| stream.flush())
            .map_err(|err| format!("Failed to send IPC request: {err}"))?;

        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader
            .read_line(&mut line)
            .map_err(|err| format!("Failed to read IPC response: {err}"))?;
        serde_json::from_str::<IpcResponse>(line.trim())
            .map_err(|err| format!("Failed to parse IPC response: {err}"))
    }
}