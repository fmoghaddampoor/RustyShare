use crate::capture::copy_text_to_clipboard;
use crate::ui::theme::with_usage_tip;
use crossbeam_channel::Receiver;
use egui::{ColorImage, TextureHandle, TextureOptions, Ui};
use std::collections::VecDeque;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct ClipboardViewer {
    text: Option<String>,
    paths: Vec<PathBuf>,
    image: Option<(TextureHandle, usize, usize)>,
    status: String,
}

impl ClipboardViewer {
    pub(crate) fn render(&mut self, ui: &mut Ui) {
        if with_usage_tip(
            ui.button("Refresh clipboard"),
            "Read the current clipboard contents",
            "Click after copying text, an image, or files in another app.",
        ).clicked() {
            self.text = None;
            self.paths.clear();
            self.image = None;
            match arboard::Clipboard::new() {
                Ok(mut clipboard) => {
                    self.text = clipboard.get_text().ok();
                    self.paths = clipboard.get().file_list().unwrap_or_default();
                    if let Ok(data) = clipboard.get_image() {
                        if let Some(image) = image::RgbaImage::from_raw(
                            data.width as u32,
                            data.height as u32,
                            data.bytes.into_owned(),
                        ) {
                            let thumb = image::imageops::thumbnail(&image, 960, 960);
                            let pixels = ColorImage::from_rgba_unmultiplied(
                                [thumb.width() as usize, thumb.height() as usize],
                                thumb.as_raw(),
                            );
                            self.image = Some((
                                ui.ctx().load_texture(
                                    "clipboard-viewer",
                                    pixels,
                                    TextureOptions::LINEAR,
                                ),
                                data.width,
                                data.height,
                            ));
                        }
                    }
                    self.status =
                        if self.text.is_none() && self.paths.is_empty() && self.image.is_none() {
                            "The clipboard has no text, files, or image to display.".to_string()
                        } else {
                            String::new()
                        };
                }
                Err(err) => self.status = format!("Could not read clipboard: {err}"),
            }
        }
        if let Some(text) = &self.text {
            ui.label("Text");
            ui.add(
                egui::TextEdit::multiline(&mut text.as_str())
                    .desired_rows(5)
                    .desired_width(f32::INFINITY),
            );
        }
        if !self.paths.is_empty() {
            ui.label("Files");
            for path in &self.paths {
                ui.label(path.display().to_string());
            }
            if with_usage_tip(
                ui.button("Copy file paths as text"),
                "Copy the listed paths as plain text",
                "Paste the result wherever you need the file names or paths.",
            ).clicked() {
                let paths = self
                    .paths
                    .iter()
                    .map(|path| path.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("\r\n");
                self.status = copy_text_to_clipboard(&paths)
                    .map_or_else(|err| err, |_| "Copied file paths".to_string());
            }
        }
        if let Some((texture, width, height)) = &self.image {
            ui.label(format!("Image · {width} × {height} px"));
            let scale = (ui.available_width() / texture.size_vec2().x).min(1.0);
            ui.image((texture.id(), texture.size_vec2() * scale));
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }
}

pub(crate) struct NetworkMonitor {
    host: String,
    port: u16,
    running: bool,
    next_probe: Instant,
    pending: Option<Receiver<Result<Duration, String>>>,
    samples: VecDeque<Result<Duration, String>>,
}

impl Default for NetworkMonitor {
    fn default() -> Self {
        Self {
            host: String::new(),
            port: 443,
            running: false,
            next_probe: Instant::now(),
            pending: None,
            samples: VecDeque::new(),
        }
    }
}

impl NetworkMonitor {
    pub(crate) fn stop(&mut self) {
        self.running = false;
        self.pending = None;
    }

    pub(crate) fn render(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled(
                !self.running,
                egui::TextEdit::singleline(&mut self.host).hint_text("Host name or IP address"),
            );
            ui.add_enabled(
                !self.running,
                egui::DragValue::new(&mut self.port)
                    .range(1..=65535)
                    .prefix("Port "),
            );
            if self.running {
                if with_usage_tip(
                    ui.button("Stop"),
                    "Stop measuring the TCP connection",
                    "Click when you have enough samples or want to change the target.",
                ).clicked() {
                    self.stop();
                }
            } else if with_usage_tip(
                ui.add_enabled(
                    !self.host.trim().is_empty(),
                    egui::Button::new("Start monitoring"),
                ),
                "Measure TCP connectivity to a target",
                "Enter a host name or IP address and a port, then start monitoring.",
            )
                .clicked()
            {
                self.samples.clear();
                self.next_probe = Instant::now();
                self.running = true;
            }
        });
        if let Some(result) = self
            .pending
            .as_ref()
            .and_then(|pending| pending.try_recv().ok())
        {
            self.pending = None;
            if self.samples.len() == 32 {
                self.samples.pop_front();
            }
            self.samples.push_back(result);
            self.next_probe = Instant::now() + Duration::from_secs(2);
        }
        if self.running && self.pending.is_none() && Instant::now() >= self.next_probe {
            let host = self.host.trim().to_string();
            let port = self.port;
            let (tx, rx) = crossbeam_channel::bounded(1);
            let ctx = ui.ctx().clone();
            self.pending = Some(rx);
            std::thread::spawn(move || {
                let result = probe_tcp(&host, port);
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        }
        if self.running {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
        }
        let reachable = self.samples.iter().filter(|sample| sample.is_ok()).count();
        ui.label(format!(
            "TCP connections successful · {reachable}/{}",
            self.samples.len()
        ));
        for sample in self.samples.iter().rev() {
            match sample {
                Ok(latency) => ui.label(format!(
                    "Connected in {:.1} ms",
                    latency.as_secs_f64() * 1000.0
                )),
                Err(err) => ui.label(err),
            };
        }
    }
}

fn probe_tcp(host: &str, port: u16) -> Result<Duration, String> {
    let addresses = (host, port)
        .to_socket_addrs()
        .map_err(|err| format!("DNS lookup failed: {err}"))?;
    let mut error = "No addresses returned".to_string();
    for address in addresses.take(4) {
        let start = Instant::now();
        match TcpStream::connect_timeout(&address, Duration::from_secs(2)) {
            Ok(_) => return Ok(start.elapsed()),
            Err(err) => error = format!("Connection failed: {err}"),
        }
    }
    Err(error)
}
