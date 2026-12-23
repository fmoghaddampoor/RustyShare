//! Tooltip texts that tell what each button does, looked up by the button's element id.
//!
//! An id ending in `-` describes every button whose id starts with it, such as one per history item.

/// Element id (or id prefix ending in `-`) and what a click does.
const BUTTON_HELP: &[(&str, &str)] = &[
    // Sidebar: capture
    ("sb-capture-region", "Select a screen region, then annotate, save or copy it"),
    ("sb-capture-light", "Select a screen region without annotation tools, then save, copy or pin it"),
    ("sb-repeat-region", "Capture the last selected region again"),
    ("sb-capture-full", "Capture all monitors in one image"),
    ("sb-capture-window", "Capture the window that is in use"),
    ("sb-scrolling", "Select a region and scroll it to capture a long page in one image"),
    ("sb-ruler", "Measure distances on the screen in pixels"),
    ("sb-scan-qr", "Select a QR code on the screen and read it"),
    ("sb-ocr-region", "Select a screen region and turn its text into editable text"),
    ("sb-color-picker", "Pick a color from anywhere on the screen"),
    ("sb-delay-", "Set how many seconds to wait before a capture starts"),
    ("sb-capture-own-window", "Keep the RustyShare window visible in captures"),
    // Sidebar: recording
    ("sb-rec-video-region", "Select a screen region and record it as a video"),
    ("sb-rec-video-screen", "Record the whole primary monitor as a video"),
    ("sb-rec-gif", "Select a screen region and record it as an animated GIF"),
    ("sb-rec-audio", "Record sound only, without the screen"),
    ("sb-stop-recording", "Stop recording and save the file"),
    // Sidebar: upload
    ("sb-upload-file", "Choose a file and upload it"),
    ("sb-upload-folder", "Choose a folder, pack it into a ZIP file and upload it"),
    ("sb-upload-clipboard", "Upload the image or text that is on the clipboard"),
    ("sb-upload-text", "Type or paste text and upload it"),
    ("sb-upload-url", "Download a file from a web address and upload it again"),
    ("sb-upload-queue", "Show running and finished uploads"),
    // Sidebar: library and configuration
    ("sb-nav-", "Open this page"),
    ("sb-nav-history", "Browse all captures and recordings"),
    ("sb-nav-editor", "Open the image editor to annotate, crop and adjust an image"),
    ("sb-nav-tools", "Open the tools: QR codes, colors, image effects, OCR and more"),
    ("sb-nav-settings", "Change capture, recording, upload and app settings"),
    ("sb-nav-hotkeys", "Change the keyboard shortcuts"),
    ("sb-open-folder", "Open the folder where captures are saved"),
    ("sb-after-copy", "Copy each new capture to the clipboard"),
    ("sb-after-save", "Save each new capture as a file"),
    ("sb-after-editor", "Open each new capture in the image editor"),
    ("sb-after-toast", "Show a notification with quick actions after each capture"),
    // Home
    ("home-open-hotkeys", "Change the keyboard shortcuts"),
    ("home-view-history", "Browse all captures and recordings"),
    // Image editor
    ("editor-open-file", "Choose an image file and open it in the editor"),
    ("editor-open-history", "Go back to History to choose a capture"),
    ("editor-text-done", "Place the typed text on the image"),
    ("editor-text-cancel", "Discard the typed text"),
    // History items
    ("hist-open-", "Open this item in the viewer"),
    ("hist-fav-", "Add this item to the favorites or remove it from them"),
    ("hist-copy-", "Copy the file path to the clipboard"),
    ("hist-upload-", "Upload this file"),
    ("hist-reveal-", "Show this file in Windows Explorer"),
    ("hist-tags-", "Add or change the tags of this item"),
    ("hist-edit-", "Open this image in the image editor"),
    ("hist-pin-", "Keep this image on top of other windows"),
    ("hist-qr-", "Read the QR code in this image and copy its content"),
    ("hist-ocr-", "Recognize the text in this image"),
    ("hist-copyurl-", "Copy the link of the uploaded file"),
    ("hist-openurl-", "Open the uploaded file in the browser"),
    ("hist-remote-", "Delete the uploaded copy from the server"),
    ("hist-del-", "Remove this item from History and delete its file"),
    ("hist-check-", "Select or deselect this item for actions on several items"),
    ("hist-lcheck-", "Select or deselect this item for actions on several items"),
    // History toolbar
    ("hist-f-all", "Show all items"),
    ("hist-f-img", "Show only images"),
    ("hist-f-gif", "Show only GIFs"),
    ("hist-f-vid", "Show only videos"),
    ("hist-f-aud", "Show only audio recordings"),
    ("hist-f-fav", "Show only favorites"),
    ("hist-view-mode", "Switch between grid and list view"),
    ("hist-sort", "Switch to the next sort order"),
    ("hist-refresh", "Load the history from disk again"),
    ("hist-exp-csv", "Save the history list as a CSV table"),
    ("hist-exp-html", "Save the history list as a web page"),
    ("hist-exp-json", "Save the history list as a JSON file that can be imported again"),
    ("hist-imp-json", "Add the items of an exported JSON file to the history"),
    ("hist-sel-upload", "Upload all selected items"),
    ("hist-sel-comb-h", "Join the selected images side by side into one image"),
    ("hist-sel-comb-v", "Join the selected images below each other into one image"),
    ("hist-sel-delete", "Remove the selected items from History and delete their files"),
    ("hist-sel-clear", "Deselect all items"),
    ("hist-sel-all", "Select every item that is shown"),
    ("hist-load-more", "Show more items below"),
    // Hotkeys and workflows
    ("hk-capture-cancel", "Stop waiting for a key press and keep the old shortcut"),
    ("hk-rec-", "Press this, then the keys for the new shortcut"),
    ("hk-toggle-", "Turn this shortcut on or off"),
    ("hk-reset-", "Restore the default shortcut"),
    ("hk-ov-", "Set what happens after a capture with this shortcut"),
    ("wf-action-", "Switch to the next action for this workflow"),
    ("wf-rec-", "Press this, then the keys for the new shortcut"),
    ("wf-toggle-", "Turn this workflow on or off"),
    ("wf-ov-", "Set what happens after this workflow captures"),
    ("wf-del-", "Delete this workflow"),
    ("wf-add", "Add a workflow with its own shortcut and actions"),
    ("wf-rx", "left edge of the region"),
    ("wf-ry", "top edge of the region"),
    ("wf-rw", "width of the region"),
    ("wf-rh", "height of the region"),
    // Recording controls
    ("hud-desktop-mute", "Turn recording of the computer sound on or off"),
    ("hud-mic-mute", "Turn recording of the microphone on or off"),
    ("hud-pause", "Pause or continue the recording"),
    ("hud-stop", "Stop and save the recording"),
    ("hud-countdown-cancel", "Cancel before the recording starts"),
    // Pinned images
    ("pin-copy", "Copy this image to the clipboard"),
    ("pin-save", "Save this image as a file"),
    ("pin-close", "Close this pinned image"),
    // Dialogs
    ("about-open-log", "Open the log of this session"),
    ("about-reveal-log", "Show the log file in Windows Explorer"),
    ("about-copy-log", "Copy the path of the log file"),
    ("about-check-updates", "Check whether a newer RustyShare version is available"),
    ("about-close-btn", "Close this window"),
    ("confirm-upload-cancel", "Do not upload"),
    ("confirm-upload-ok", "Start the upload"),
    ("upload-result-copy", "Copy the link to the clipboard"),
    ("upload-result-open", "Open the link in the browser"),
    ("upload-result-done", "Close this window"),
    ("upload-text-cancel", "Close without uploading"),
    ("upload-text-send", "Upload the text above"),
    ("upload-url-cancel", "Close without uploading"),
    ("upload-url-go", "Download the file from this address and upload it"),
    ("oauth-cancel", "Close without connecting the account"),
    ("oauth-connect", "Sign in to the account in your browser"),
    ("after-edit", "Open this capture in the image editor"),
    ("after-copy", "Copy this capture to the clipboard"),
    ("after-path", "Copy the path of the saved file"),
    ("after-upload", "Upload this capture"),
    ("after-pin", "Keep this capture on top of other windows"),
    ("after-done", "Close this window"),
    ("ocr-copy-text", "Copy the recognized text"),
    ("ocr-copy-lines", "Copy the recognized text with one line per text line"),
    ("ocr-close", "Close this window"),
    ("scroll-discard", "Throw this scrolling capture away"),
    ("scroll-save", "Keep this scrolling capture"),
    ("tags-cancel", "Close without changing the tags"),
    ("tags-save", "Save the tags of this item"),
    // Settings
    ("settings-tab-General", "Files, capture behavior, tray and actions after a capture"),
    ("settings-tab-Image", "Image format, effects, scrolling capture and GIF options"),
    ("settings-tab-VideoAudio", "Video, webcam, sound and FFmpeg options"),
    ("settings-tab-Uploaders", "Upload services, link shorteners and watched folders"),
    ("settings-tab-McpControl", "Browser and program control, portable mode and settings backup"),
    ("settings-tab-Updates", "App version, updates, FFmpeg and logs"),
    ("set-output-browse", "Choose the folder where captures are saved"),
    ("fx-del-", "Remove this effect"),
    ("fx-add-", "Add this effect to every new capture"),
    ("aud-desktop-vol", "Drag to set how loud the computer sound is recorded"),
    ("aud-mic-vol", "Drag to set how loud the microphone is recorded"),
    ("aud-play-vol", "Drag to set the volume used when playing recordings"),
    ("up-oauth-connect", "Sign in to the upload service in your browser"),
    ("watch-del-", "Stop watching this folder and remove it from the list"),
    ("watch-en-", "Turn watching of this folder on or off"),
    ("watch-up-", "Upload new files in this folder"),
    ("watch-fx-", "Apply the image effects to new files in this folder"),
    ("watch-copy-", "Copy the link after each upload"),
    ("watch-delete-", "Delete the local file after its upload"),
    ("watch-add-btn", "Choose a folder whose new files are handled automatically"),
    ("mcp-restart", "Restart the local control server with the port above"),
    ("mcp-export", "Save all settings to a file"),
    ("mcp-import", "Load the settings from a file"),
    ("upd-check", "Check whether a newer version is available"),
    ("upd-download", "Download the installer of the new version"),
    ("upd-install", "Start the installer of the new version"),
    ("ffmpeg-install", "Download FFmpeg and use it for recording"),
    ("upd-open-logs", "Open the folder with the log files"),
    // Tools: tabs
    ("tools-tab-QrCode", "Create QR codes and read them from images or the screen"),
    ("tools-tab-Effects", "Apply effects such as blur or a watermark to an image"),
    ("tools-tab-Colors", "Pick a color and copy its values"),
    ("tools-tab-Combine", "Join several images into one"),
    ("tools-tab-Split", "Cut an image into equal tiles"),
    ("tools-tab-BatchConvert", "Convert and resize many images at once"),
    ("tools-tab-HashCheck", "Calculate the checksums of a file"),
    ("tools-tab-DirIndexer", "List the contents of a folder as text or a web page"),
    ("tools-tab-Ocr", "Recognize the text in an image or on the screen"),
    ("tools-tab-CodeShot", "Turn program code into an image"),
    ("tools-tab-DnsChanger", "Switch the DNS server of a network adapter"),
    ("tools-tab-Network", "Show the network adapters and their addresses"),
    ("tools-tab-AutoCapture", "Capture the screen again and again at a fixed interval"),
    ("tools-tab-BackgroundRemover", "Make the background of an image transparent"),
    ("tools-tab-PhotoEditor", "Adjust brightness, contrast and blur of an image"),
    ("tools-tab-UploadQueue", "Show, stop and retry uploads"),
    // Tools: buttons
    ("tool-preview-save", "Save the result as a file and add it to History"),
    ("tool-preview-copy", "Copy the result to the clipboard"),
    ("tool-preview-pin", "Keep the result on top of other windows"),
    ("qr-copy-", "Copy the content of this QR code"),
    ("qr-generate", "Create a QR code from the text above"),
    ("qr-decode-file", "Choose an image file and read its QR codes"),
    ("qr-scan-screen", "Select a QR code on the screen and read it"),
    ("teff-del-", "Remove this effect"),
    ("teff-pick", "Choose the image to change"),
    ("teff-last", "Use the most recent capture"),
    ("teff-preset", "Also apply the border, padding and shadow from Settings"),
    ("teff-apply", "Apply the effects and show the result"),
    ("teff-reset", "Remove the result; the source image is kept"),
    ("teff-add-", "Add this effect to the list"),
    ("color-copy-", "Copy the color in this format"),
    ("color-pick-screen", "Pick a color from anywhere on the screen"),
    ("color-copy-hex", "Copy the color as a hex code such as #FF8800"),
    ("color-hist-", "Use this color again"),
    ("combine-del-", "Remove this image from the list"),
    ("combine-add", "Choose the images to join"),
    ("combine-add-last", "Add the most recent capture to the list"),
    ("combine-dir", "Switch between joining side by side and below each other"),
    ("combine-run", "Join the images and show the result"),
    ("combine-clear", "Remove all images from the list"),
    ("split-pick", "Choose the image to cut"),
    ("split-last", "Use the most recent capture"),
    ("split-rows", "number of rows"),
    ("split-cols", "number of columns"),
    ("split-run", "Cut the image into tiles"),
    ("split-save-all", "Save every tile in the folder for captures"),
    ("batch-del-", "Remove this image from the list"),
    ("batch-add", "Choose the images to convert"),
    ("batch-fmt", "Switch to the next image format"),
    ("batch-maxw", "largest width of the converted images"),
    ("batch-run", "Convert all images in the list and save them"),
    ("batch-clear", "Remove all images from the list"),
    ("hash-copy-", "Copy this checksum"),
    ("hash-pick", "Choose the file to check"),
    ("index-pick", "Choose the folder to list"),
    ("index-hidden", "Include hidden files and folders in the list"),
    ("index-format", "Switch to the next output format"),
    ("index-depth", "number of folder levels to list"),
    ("index-run", "Create the list of files and folders"),
    ("index-copy", "Copy the list to the clipboard"),
    ("index-save", "Save the list as a file"),
    ("ocr-file", "Choose an image file and recognize its text"),
    ("ocr-region", "Select a screen region and recognize its text"),
    ("ocr-last", "Recognize the text in the most recent capture"),
    ("ocr-open-dialog", "Show the last recognized text in its own window"),
    ("tools-code-dark", "Switch between a dark and a light code image"),
    ("tools-code-render", "Create an image of the code above"),
    ("dns-adapter-", "Select this network adapter"),
    ("dns-preset-", "Use this DNS service for the selected adapter"),
    ("dns-refresh", "Search for network adapters again"),
    ("net-refresh", "Read the network adapters again"),
    ("autocap-stop", "Stop capturing automatically"),
    ("autocap-start", "Capture the full screen again and again at the interval above"),
    ("autocap-reset", "Set the number of captures back to 0"),
    ("bg-pick", "Choose the image whose background is removed"),
    ("bg-last", "Use the most recent capture"),
    ("bg-tol", "Drag to set how different the removed background colors may be"),
    ("bg-apply", "Make the background transparent and show the result"),
    ("photo-pick", "Choose the image to adjust"),
    ("photo-last", "Use the most recent capture"),
    ("photo-reset", "Set all adjustments back to their start values"),
    ("photo-gray", "Turn the image into shades of gray"),
    ("photo-sepia", "Give the image a brown, old-photo tone"),
    ("photo-invert", "Swap light and dark colors"),
    ("photo-b", "brightness"),
    ("photo-c", "contrast"),
    ("photo-blur", "blur strength"),
    ("uq-cancel-", "Stop this upload"),
    ("uq-retry-", "Try this upload again"),
    ("uq-file", "Choose a file and upload it"),
    ("uq-clip", "Upload the image or text that is on the clipboard"),
    ("uq-folder", "Choose a folder, pack it into a ZIP file and upload it"),
    ("uq-text", "Type or paste text and upload it"),
    ("uq-url", "Download a file from a web address and upload it again"),
    ("uq-stop", "Stop all running and waiting uploads"),
    ("uq-clear", "Remove finished uploads from this list"),
    // Viewer
    ("viewer-back-missing", "Go back to History"),
    ("viewer-back", "Go back to History"),
    ("viewer-reveal", "Show this file in Windows Explorer"),
    ("viewer-copy", "Copy this image to the clipboard"),
    ("viewer-upload", "Upload this file"),
    ("viewer-edit", "Open this image in the image editor"),
    ("viewer-pin", "Keep this image on top of other windows"),
    ("viewer-copy-url", "Copy the link of the uploaded file"),
    ("viewer-open-url", "Open the uploaded file in the browser"),
    ("viewer-delete", "Remove this item from History and delete its file"),
    ("gif-play", "Play or pause the animation"),
    ("gif-restart", "Play from the beginning"),
    ("vid-play", "Play or pause the video"),
    ("vid-restart", "Play from the beginning"),
    ("vid-mute", "Turn the sound on or off"),
    ("vid-loop", "Start again automatically at the end"),
    ("vid-trim-toggle", "Show or hide the tools for cutting the video and exporting a GIF"),
    ("vid-trim-mp4", "Save the chosen part as a new video"),
    ("vid-export-gif", "Save the chosen part as an animated GIF"),
    ("aud-play", "Play or pause the recording"),
    ("aud-restart", "Play from the beginning"),
    ("vid-seek", "Drag to move to another time in the video"),
    ("vid-vol", "Drag to change the volume"),
    ("vid-trim-start", "Drag to set where the saved part starts"),
    ("vid-trim-end", "Drag to set where the saved part ends"),
    ("aud-seek", "Drag to move to another time in the recording"),
    ("aud-vol", "Drag to change the volume"),
    // Values changed with minus and plus buttons in the image editor and Capture Region
    ("editor-sw", "line width"),
    ("editor-fs", "text size"),
    ("ov-width", "line width"),
    ("ov-font", "text size"),
    ("ov-alpha", "opacity"),
    ("ov-blur", "blur strength"),
    ("ov-pixel", "pixel size"),
    ("ov-zoom", "magnification"),
    ("aud-noise", "Reduce background noise during playback"),
];

/// Returns what the button with this element id does.
pub fn button_help(element_id: &str) -> Option<&'static str> {
    let exact_match = BUTTON_HELP.iter().find(|(id, _)| *id == element_id);
    exact_match
        .or_else(|| {
            BUTTON_HELP
                .iter()
                .filter(|(id, _)| id.ends_with('-') && element_id.starts_with(id))
                .max_by_key(|(id, _)| id.len())
        })
        .map(|(_, description)| *description)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Builders in `widgets.rs` and the pages that look their tooltip up here.
    const BUTTON_BUILDERS: &[&str] = &[
        "accent_button(",
        "styled_button(",
        "danger_button(",
        "chip_button(",
        "mini_icon_button(",
        "tab_button(",
        "styled_checkbox(",
        "slider_bar(",
        "sidebar_row(",
        "action_button(",
        "header_chip(",
        "stepper(",
        "help_tooltip(palette, ",
        "help_tooltip(&palette, ",
    ];

    /// Returns the id literal when the call's first argument is a string or a formatted string.
    fn literal_id(call_arguments: &str) -> Option<&str> {
        let (before_literal, from_literal) = call_arguments.split_once('"')?;
        let is_first_argument = before_literal
            .replace("gpui::", "")
            .replace("SharedString::from(", "")
            .replace("format!(", "")
            .trim()
            .is_empty();
        is_first_argument.then(|| from_literal.split('"').next().unwrap_or_default())
    }

    #[test]
    fn every_button_tells_what_it_does() {
        let ui_folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let mut checked_buttons = 0;
        let mut undescribed_buttons = Vec::new();
        for folder_entry in std::fs::read_dir(ui_folder).unwrap() {
            let source_path = folder_entry.unwrap().path();
            let file_name = source_path.file_name().unwrap().to_string_lossy().to_string();
            if source_path.extension().is_none_or(|extension| extension != "rs")
                || ["button_help.rs", "widgets.rs"].contains(&file_name.as_str())
            {
                continue;
            }
            let source = std::fs::read_to_string(&source_path).unwrap();

            // The egui-era views do not use the shared GPUI builders.
            if !source.contains("gpui") {
                continue;
            }
            for builder in BUTTON_BUILDERS {
                for (position, _) in source.match_indices(builder) {
                    let Some(id) = literal_id(&source[position + builder.len()..]) else {
                        continue;
                    };
                    let known_part = id.split('{').next().unwrap_or_default();
                    checked_buttons += 1;
                    let is_described = button_help(known_part).is_some()
                        || (id.contains('{')
                            && BUTTON_HELP.iter().any(|(help_id, _)| help_id.starts_with(known_part)));
                    if !is_described {
                        undescribed_buttons.push(format!("{file_name}: {id}"));
                    }
                }
            }
        }
        assert!(checked_buttons > 250, "only {checked_buttons} buttons found");
        assert!(undescribed_buttons.is_empty(), "no tooltip text for: {undescribed_buttons:#?}");
    }

    #[test]
    fn ids_are_unique_and_the_most_specific_one_wins() {
        let mut known_ids = std::collections::HashSet::new();
        for (id, description) in BUTTON_HELP {
            assert!(known_ids.insert(id), "{id} is listed twice");
            assert!(!description.is_empty());
        }
        assert_eq!(button_help("hist-del-42"), Some("Remove this item from History and delete its file"));
        assert_ne!(button_help("sb-nav-editor"), button_help("sb-nav-history"));
        assert_eq!(button_help("unknown"), None);
    }
}
