use super::s3_browser::{RemoteSort, Rename};
use super::theme::with_usage_tip;
use crate::tools::{
    delete_ftp_file, download_ftp_file, list_ftp_directory, rename_ftp_entry, FtpRemoteEntry,
};
use crate::uploader::UploaderSettings;
use crossbeam_channel::{bounded, Receiver, TryRecvError};
use egui::Ui;
use std::path::PathBuf;

#[derive(Default)]
pub(super) struct FtpBrowser {
    connection: Option<(String, u16, String, String, String)>,
    directory: String,
    entries: Vec<FtpRemoteEntry>,
    filter: String,
    sort: RemoteSort,
    rename: Option<Rename>,
    job: Option<Receiver<Result<Update, String>>>,
    status: String,
}

enum Job {
    List(String),
    Download(String, PathBuf),
    Rename(String, String),
    Delete(String),
}

struct Update {
    listing: Option<(String, Vec<FtpRemoteEntry>)>,
    status: String,
}

impl FtpBrowser {
    pub fn render(&mut self, ui: &mut Ui, settings: &UploaderSettings) {
        let connection = (
            settings.ftp_host.clone(),
            settings.ftp_port,
            settings.ftp_protocol.scheme().into(),
            settings.ftp_username.clone(),
            settings.ftp_remote_dir.clone(),
        );
        if self.connection.as_ref() != Some(&connection) {
            *self = Self {
                directory: settings.ftp_remote_dir.trim_matches('/').into(),
                connection: Some(connection),
                ..Self::default()
            };
        }
        self.collect();
        let mut job = None;
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("/{}", self.directory));
                if with_usage_tip(
                    ui.button("Refresh"),
                    "Reload the remote folder",
                    "Connect to the configured FTP, FTPS, or SFTP server and list this folder.",
                )
                .clicked()
                {
                    job = Some(Job::List(self.directory.clone()));
                }
                if with_usage_tip(
                    ui.add_enabled(!self.directory.is_empty(), egui::Button::new("Up")),
                    "Open the parent folder",
                    "Click to move one level toward the remote root.",
                )
                .clicked()
                {
                    job = Some(Job::List(
                        self.directory
                            .rsplit_once('/')
                            .map_or("", |(parent, _)| parent)
                            .into(),
                    ));
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter).hint_text("Search this folder"),
                );
                self.sort.render(ui, "ftp-sort");
            });
            if let Some(rename) = &mut self.rename {
                if let Some(apply) = rename.render(ui) {
                    if apply {
                        job = Some(Job::Rename(
                            rename.original.clone(),
                            rename.new_name.trim().into(),
                        ));
                    }
                    self.rename = None;
                }
            }
            let mut entries: Vec<_> = self
                .entries
                .iter()
                .filter(|entry| {
                    entry
                        .name
                        .to_lowercase()
                        .contains(&self.filter.trim().to_lowercase())
                })
                .collect();
            entries.sort_by(|a, b| {
                b.is_dir.cmp(&a.is_dir).then_with(|| {
                    self.sort.compare(
                        (&a.name, a.size_bytes, &a.modified),
                        (&b.name, b.size_bytes, &b.modified),
                    )
                })
            });
            for entry in entries {
                let name = entry.name.trim_end_matches('/');
                ui.horizontal_wrapped(|ui| {
                    if entry.is_dir {
                        if with_usage_tip(
                            ui.button(name),
                            "Open this folder",
                            "List the files and subfolders it contains.",
                        )
                        .clicked()
                        {
                            let next = if self.directory.is_empty() {
                                name.into()
                            } else {
                                format!("{}/{name}", self.directory)
                            };
                            job = Some(Job::List(next));
                        }
                    } else {
                        ui.label(name);
                        ui.label(format!("{} bytes", entry.size_bytes));
                        if with_usage_tip(
                            ui.small_button("Download…"),
                            "Save a local copy",
                            "Choose where to download this file.",
                        )
                        .clicked()
                        {
                            let filename =
                                crate::config::settings::sanitize_filename_token(name, 180);
                            if let Some(dest) =
                                rfd::FileDialog::new().set_file_name(filename).save_file()
                            {
                                job = Some(Job::Download(name.into(), dest));
                            }
                        }
                        if with_usage_tip(
                            ui.small_button("Delete"),
                            "Delete the remote file",
                            "Click to remove this file from the server.",
                        )
                        .clicked()
                        {
                            job = Some(Job::Delete(name.into()));
                        }
                    }
                    if with_usage_tip(
                        ui.small_button("Rename…"),
                        "Rename this remote item",
                        "Enter the new name in the same folder.",
                    )
                    .clicked()
                    {
                        self.rename = Some(Rename::new(name.into(), entry.is_dir));
                    }
                });
            }
        });
        if let Some(job) = job {
            self.rename = None;
            self.status.clear();
            let settings = settings.clone();
            let directory = self.directory.clone();
            let context = ui.ctx().clone();
            let (tx, rx) = bounded(1);
            std::thread::spawn(move || {
                let _ = tx.send(execute(&settings, directory, job));
                context.request_repaint();
            });
            self.job = Some(rx);
        }
        if self.job.is_some() {
            ui.spinner();
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }

    fn collect(&mut self) {
        let Some(job) = &self.job else { return };
        match job.try_recv() {
            Ok(Ok(update)) => {
                if let Some((directory, list)) = update.listing {
                    self.directory = directory;
                    self.entries = list;
                }
                self.status = update.status;
            }
            Ok(Err(err)) => self.status = err,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                self.status = "Remote operation did not finish".into()
            }
        }
        self.job = None;
    }
}

fn execute(settings: &UploaderSettings, directory: String, job: Job) -> Result<Update, String> {
    let (directory, message) = match job {
        Job::List(target) => (target, None),
        Job::Download(name, dest) => {
            download_ftp_file(settings, &directory, &name, &dest)?;
            return Ok(Update {
                listing: None,
                status: format!("Downloaded {}", dest.display()),
            });
        }
        Job::Rename(old, new) => {
            rename_ftp_entry(settings, &directory, &old, &new)?;
            (directory, Some(format!("Renamed to {new}")))
        }
        Job::Delete(name) => {
            delete_ftp_file(settings, &directory, &name)?;
            (directory, Some(format!("Deleted {name}")))
        }
    };
    let entries = list_ftp_directory(settings, &directory)?;
    let status = message.unwrap_or_else(|| format!("Listed {} item(s)", entries.len()));
    Ok(Update {
        listing: Some((directory, entries)),
        status,
    })
}
