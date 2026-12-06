//! Background jobs and controls for browsing an S3/R2 bucket.

use crate::ui::theme::with_usage_tip;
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
    filter: String,
    sort: RemoteSort,
    rename: Option<Rename>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum RemoteSort {
    #[default]
    Name,
    Size,
    Modified,
}

impl RemoteSort {
    pub(super) fn render(&mut self, ui: &mut Ui, key: &str) {
        let label = |sort| match sort {
            Self::Name => "Name",
            Self::Size => "Largest first",
            Self::Modified => "Newest first",
        };
        egui::ComboBox::from_id_salt(key)
            .selected_text(label(*self))
            .show_ui(ui, |ui| {
                for sort in [Self::Name, Self::Size, Self::Modified] {
                    ui.selectable_value(self, sort, label(sort));
                }
            });
    }

    pub(super) fn compare(self, a: (&str, u64, &str), b: (&str, u64, &str)) -> std::cmp::Ordering {
        let order = match self {
            Self::Name => std::cmp::Ordering::Equal,
            Self::Size => b.1.cmp(&a.1),
            Self::Modified => b.2.cmp(a.2),
        };
        order.then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
    }
}

pub(super) struct Rename {
    pub original: String,
    pub new_name: String,
    pub directory: bool,
}

impl Rename {
    pub(super) fn new(original: String, directory: bool) -> Self {
        let new_name = original
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or_default()
            .into();
        Self {
            original,
            new_name,
            directory,
        }
    }

    pub(super) fn render(&mut self, ui: &mut Ui) -> Option<bool> {
        let mut result = None;
        ui.horizontal_wrapped(|ui| {
            ui.label("New name");
            ui.text_edit_singleline(&mut self.new_name);
            let name = self.new_name.trim();
            let valid = !name.is_empty()
                && name != "."
                && name != ".."
                && !name
                    .chars()
                    .any(|ch| ch == '/' || ch == '\\' || ch.is_control());
            if with_usage_tip(
                ui.add_enabled(valid, egui::Button::new("Apply rename")),
                "Rename the selected item",
                "Enter a name in the current remote folder, then apply it.",
            )
            .clicked()
            {
                result = Some(true);
            }
            if with_usage_tip(
                ui.button("Cancel"),
                "Cancel rename",
                "Close the rename field and keep the current name.",
            )
            .clicked()
            {
                result = Some(false);
            }
        });
        result
    }
}

enum Operation {
    BrowseEntireFolder {
        prefix: String,
    },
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
    Rename {
        prefix: String,
        source: String,
        target: String,
        directory: bool,
    },
}

enum Update {
    Page {
        prefix: String,
        data: ObjectPage,
        status: String,
        append: bool,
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
            self.rename = None;
            self.status.clear();
        }
        self.collect_result();
        let mut request = None;
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            if let Some(rename) = &mut self.rename {
                if let Some(apply) = rename.render(ui) {
                    if apply {
                        let suffix = if rename.directory { "/" } else { "" };
                        request = Some(Operation::Rename {
                            prefix: self.prefix.clone(),
                            source: rename.original.clone(),
                            target: format!("{}{}{suffix}", self.prefix, rename.new_name.trim()),
                            directory: rename.directory,
                        });
                    }
                    self.rename = None;
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("Bucket: {}", settings.s3_bucket.trim()));
                if with_usage_tip(
                    ui.button("Refresh"),
                    "Reload the current remote folder",
                    "Click after making changes to the bucket to refresh the listing.",
                )
                .clicked()
                {
                    request = Some(browse(self.prefix.clone()));
                }
                if with_usage_tip(
                    ui.add_enabled(!self.prefix.is_empty(), egui::Button::new("Up")),
                    "Go to the parent folder",
                    "Click to move one level toward the bucket root.",
                )
                .clicked()
                {
                    let parent = parent_prefix(&self.prefix);
                    request = Some(browse(parent.to_owned()));
                }
                if with_usage_tip(
                    ui.button("Upload File…"),
                    "Upload to the current remote folder",
                    "Choose a local file to send to the configured bucket.",
                )
                .clicked()
                {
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
                ui.horizontal_wrapped(|ui| {
                    let scope = if page.next_continuation_token.is_some() {
                        "Search loaded items"
                    } else {
                        "Search this folder"
                    };
                    ui.add(egui::TextEdit::singleline(&mut self.filter).hint_text(scope));
                    self.sort.render(ui, "s3-sort");
                    if page.next_continuation_token.is_some()
                        && with_usage_tip(
                            ui.button("Load Entire Folder"),
                            "Include every item in search and sorting",
                            "Click to load all pages in the current folder from the server.",
                        )
                        .clicked()
                    {
                        request = Some(Operation::BrowseEntireFolder {
                            prefix: self.prefix.clone(),
                        });
                    }
                });
                let filter = self.filter.trim().to_lowercase();
                let mut folders: Vec<_> = page
                    .folders
                    .iter()
                    .filter(|folder| {
                        folder
                            .prefix
                            .strip_prefix(&self.prefix)
                            .unwrap_or(&folder.prefix)
                            .to_lowercase()
                            .contains(&filter)
                    })
                    .collect();
                folders.sort_by(|a, b| a.prefix.to_lowercase().cmp(&b.prefix.to_lowercase()));
                for folder in folders {
                    let name = folder
                        .prefix
                        .strip_prefix(&self.prefix)
                        .unwrap_or(&folder.prefix);
                    ui.horizontal_wrapped(|ui| {
                        if with_usage_tip(
                            ui.button(name),
                            "Open this remote folder",
                            "Click to list the files and folders inside it.",
                        )
                        .clicked()
                        {
                            request = Some(browse(folder.prefix.clone()));
                        }
                        if with_usage_tip(
                            ui.small_button("Rename…"),
                            "Rename this folder",
                            "Copy objects to the new prefix before removing their old names.",
                        )
                        .clicked()
                        {
                            self.rename = Some(Rename::new(folder.prefix.clone(), true));
                        }
                    });
                }
                let mut files: Vec<_> = page
                    .files
                    .iter()
                    .filter(|file| {
                        file.key != self.prefix
                            && file
                                .key
                                .strip_prefix(&self.prefix)
                                .unwrap_or(&file.key)
                                .to_lowercase()
                                .contains(&filter)
                    })
                    .collect();
                files.sort_by(|a, b| {
                    self.sort.compare(
                        (&a.key, a.size, &a.last_modified),
                        (&b.key, b.size, &b.last_modified),
                    )
                });
                for file in files {
                    ui.horizontal_wrapped(|ui| {
                        let name = file.key.strip_prefix(&self.prefix).unwrap_or(&file.key);
                        ui.label(name);
                        ui.label(format!("{} bytes", file.size));
                        if with_usage_tip(
                            ui.small_button("Rename…"),
                            "Rename this object",
                            "Choose a new name in the same folder.",
                        )
                        .clicked()
                        {
                            self.rename = Some(Rename::new(file.key.clone(), false));
                        }
                        if with_usage_tip(
                            ui.small_button("Download…"),
                            "Save this remote object locally",
                            "Choose where to save the downloaded copy.",
                        )
                        .clicked()
                        {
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
                        if with_usage_tip(
                            ui.small_button("Delete…"),
                            "Remove this object from the bucket",
                            "Review the object name and confirm deletion in the dialog.",
                        )
                        .clicked()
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
                    if with_usage_tip(
                        ui.button("Next Page"),
                        "Load more objects in this folder",
                        "Click to append the next page to the current listing.",
                    )
                    .clicked()
                    {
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
            self.rename = None;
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
                append,
            })) => {
                let append = self.prefix == prefix && append;
                self.prefix = prefix;
                if let Some(page) = self.page.as_mut().filter(|_| append) {
                    page.folders.extend(data.folders);
                    page.files.extend(data.files);
                    page.next_continuation_token = data.next_continuation_token;
                } else {
                    self.page = Some(data);
                }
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
        Operation::BrowseEntireFolder { prefix } => {
            let mut data = bucket.list(&prefix, None)?;
            let mut seen = std::collections::HashSet::new();
            while let Some(token) = data.next_continuation_token.take() {
                if !seen.insert(token.clone()) {
                    return Err("The server repeated a listing page".into());
                }
                let next = bucket.list(&prefix, Some(&token))?;
                data.folders.extend(next.folders);
                data.files.extend(next.files);
                data.next_continuation_token = next.next_continuation_token;
            }
            return Ok(Update::Page {
                prefix,
                data,
                status: String::new(),
                append: false,
            });
        }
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
        Operation::Rename {
            prefix,
            source,
            target,
            directory,
        } => {
            if directory {
                bucket.rename_folder(&source, &target)?;
            } else {
                bucket.rename(&source, &target)?;
            }
            (prefix, None, format!("Renamed to {target}"))
        }
    };
    let data = bucket.list(&prefix, continuation.as_deref())?;
    Ok(Update::Page {
        prefix,
        data,
        status,
        append: continuation.is_some(),
    })
}
