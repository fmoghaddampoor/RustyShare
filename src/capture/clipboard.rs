use arboard::{Clipboard, ImageData};
use image::RgbaImage;
use std::borrow::Cow;

/// Copies an `RgbaImage` onto the Windows clipboard.
pub fn copy_image_to_clipboard(image: &RgbaImage) -> Result<(), String> {
    let mut clipboard =
        Clipboard::new().map_err(|err| format!("Failed to open clipboard: {err}"))?;
    let data = ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: Cow::Borrowed(image.as_raw()),
    };
    clipboard
        .set_image(data)
        .map_err(|err| format!("Failed to copy image to clipboard: {err}"))
}

/// Reads an `RgbaImage` currently stored on the Windows clipboard, if any.
pub fn read_image_from_clipboard() -> Result<RgbaImage, String> {
    let mut clipboard =
        Clipboard::new().map_err(|err| format!("Failed to open clipboard: {err}"))?;
    let img = clipboard
        .get_image()
        .map_err(|err| format!("No image on clipboard: {err}"))?;
    RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())
        .ok_or_else(|| "Clipboard image dimensions did not match pixel buffer".to_string())
}

/// Copies a plain text string onto the Windows clipboard.
pub fn copy_text_to_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard =
        Clipboard::new().map_err(|err| format!("Failed to open clipboard: {err}"))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|err| format!("Failed to copy text to clipboard: {err}"))
}

/// Reads a plain text string currently stored on the Windows clipboard, if any.
pub fn read_text_from_clipboard() -> Result<String, String> {
    let mut clipboard =
        Clipboard::new().map_err(|err| format!("Failed to open clipboard: {err}"))?;
    clipboard
        .get_text()
        .map_err(|err| format!("No text on clipboard: {err}"))
}
/// Copies a saved file as a native file item for pasting in Explorer.
pub fn copy_file_to_clipboard(path: &std::path::Path) -> Result<(), String> {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set().file_list(&[path]))
        .map_err(|err| format!("Could not copy file to clipboard: {err}"))
}
