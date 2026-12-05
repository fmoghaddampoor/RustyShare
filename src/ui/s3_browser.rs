//! Background jobs and controls for browsing an S3/R2 bucket.

use crate::uploader::{
    s3::{Bucket, ObjectPage},
    UploaderSettings,
};
use crossbeam_channel::{bounded, Receiver, TryRecvError};
use egui::Ui;
use std::{fs, path::PathBuf};

#[derive(Default)]
pub(crate) struct S3Browser {
    connection: Option<(String, String)>,
    prefix: String,
    page: Option<ObjectPage>,
    job: Option<Receiver<Result<Update, String>>>,
    status: String,
}

enum Operation {
    Browse {
        prefix: String,
        continuation: Option<String>,
    },
    Download {
        key: String,
        file: PathBuf,
    },
    Upload {
        prefix: String,
        file: PathBuf,
    },
    Delete {
        prefix: String,
        key: String,
    },
}

enum Update {
    Page {
        prefix: String,
        data: ObjectPage,
        status: String,
    },
    Downloaded(PathBuf),
}

impl S3Browser {
    pub(crate) fn render(&mut self, ui: &mut Ui, settings: &UploaderSettings) {
        let connection = (settings.s3_endpoint_url.clone(), settings.s3_bucket.clone());
        if self.connection.as_ref() != Some(&connection) {
            self.connection = Some(connection);
            self.prefix = folder_prefix(&settings.s3_key_prefix);
            self.page = None;
            self.job = None;
            self.status.clear();
        }
        self.collect_result();
        let mut request = None;
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Bucket: {}", settings.s3_bucket.trim()));
                if ui.button("Refresh").clicked() {
                    request = Some(browse(self.prefix.clone()));
                }
                if ui
                    .add_enabled(!self.prefix.is_empty(), egui::Button::new("Up"))
                    .clicked()
                {
                    let parent = parent_prefix(&self.prefix);
                    request = Some(browse(parent.to_owned()));
                }
                if ui.button("Upload File…").clicked() {
                    if let Some(file) = rfd::FileDialog::new().pick_file() {
                        request = Some(Operation::Upload {
                            prefix: self.prefix.clone(),
                            file,
                        });
                    }
                }
            });
            ui.label(format!("/{}", self.prefix));
            if let Some(page) = &self.page {
                for folder in &page.folders {
                    let name = folder
                        .prefix
                        .strip_prefix(&self.prefix)
                        .unwrap_or(&folder.prefix);
                    if ui.button(name).clicked() {
                        request = Some(browse(folder.prefix.clone()));
                    }
                }
                for file in page.files.iter().filter(|file| file.key != self.prefix) {
                    ui.horizontal_wrapped(|ui| {
                        let name = file.key.strip_prefix(&self.prefix).unwrap_or(&file.key);
                        ui.label(name);
                        ui.label(format!("{} bytes", file.size));
                        if ui.small_button("Download…").clicked() {
                            let local_name =
                                crate::config::settings::sanitize_filename_token(name, 180);
                            if let Some(dest) =
                                rfd::FileDialog::new().set_file_name(local_name).save_file()
                            {
                                request = Some(Operation::Download {
                                    key: file.key.clone(),
                                    file: dest,
                                });
                            }
                        }
                        if ui.small_button("Delete…").clicked()
                            && rfd::MessageDialog::new()
                                .set_title("Delete remote file")
                                .set_description(format!(
                                    "Delete {} from {}?",
                                    file.key, settings.s3_bucket
                                ))
                                .set_buttons(rfd::MessageButtons::YesNo)
                                .show()
                                == rfd::MessageDialogResult::Yes
                        {
                            request = Some(Operation::Delete {
                                prefix: self.prefix.clone(),
                                key: file.key.clone(),
                            });
                        }
                    });
                }
                if let Some(next) = &page.next_continuation_token {
                    if ui.button("Next Page").clicked() {
                        request = Some(Operation::Browse {
                            prefix: self.prefix.clone(),
                            continuation: Some(next.clone()),
                        });
                    }
                }
                if page.files.is_empty() && page.folders.is_empty() {
                    ui.label("This folder is empty.");
                }
            }
        });
        if let Some(request) = request {
            let (send, receive) = bounded(1);
            let ctx = ui.ctx().clone();
            let settings = settings.clone();
            std::thread::spawn(move || {
                let _ = send.send(execute(&settings, request));
                ctx.request_repaint();
            });
            self.job = Some(receive);
            self.status.clear();
        }
        if self.job.is_some() {
            ui.spinner();
        } else if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }

    fn collect_result(&mut self) {
        let Some(job) = &self.job else { return };
        match job.try_recv() {
            Ok(Ok(Update::Page {
                prefix,
                data,
                status,
            })) => {
                self.prefix = prefix;
                self.page = Some(data);
                self.status = status;
            }
            Ok(Ok(Update::Downloaded(path))) => {
                self.status = format!("Downloaded {}", path.display())
            }
            Ok(Err(err)) => self.status = err,
            Err(TryRecvError::Disconnected) => {
                self.status = "Storage request did not complete".into()
            }
            Err(TryRecvError::Empty) => return,
        }
        self.job = None;
    }
}

fn browse(prefix: String) -> Operation {
    Operation::Browse {
        prefix,
        continuation: None,
    }
}

fn folder_prefix(value: &str) -> String {
    let value = value.trim().trim_matches('/');
    if value.is_empty() {
        String::new()
    } else {
        format!("{value}/")
    }
}

fn parent_prefix(prefix: &str) -> &str {
    prefix
        .strip_suffix('/')
        .unwrap_or(prefix)
        .rfind('/')
        .map_or("", |index| &prefix[..=index])
}

fn execute(settings: &UploaderSettings, job: Operation) -> Result<Update, String> {
    let bucket = Bucket::new(settings)?;
    let (prefix, continuation, status) = match job {
        Operation::Browse {
            prefix,
            continuation,
        } => (prefix, continuation, String::new()),
        Operation::Download { key, file } => {
            let body = bucket.download(&key)?;
            fs::write(&file, body)
                .map_err(|err| format!("Could not save {}: {err}", file.display()))?;
            return Ok(Update::Downloaded(file));
        }
        Operation::Upload { prefix, file } => {
            let name = file
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("Invalid file name")?;
            let data = fs::read(&file)
                .map_err(|err| format!("Could not read {}: {err}", file.display()))?;
            bucket.put(
                &format!("{prefix}{name}"),
                "application/octet-stream",
                &data,
            )?;
            (prefix, None, format!("Uploaded {name}"))
        }
        Operation::Delete { prefix, key } => {
            bucket.delete(&key)?;
            (prefix, None, format!("Deleted {key}"))
        }
    };
    let data = bucket.list(&prefix, continuation.as_deref())?;
    Ok(Update::Page {
        prefix,
        data,
        status,
    })
}
