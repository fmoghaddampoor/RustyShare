use crate::audio::ensure_com_initialized;
use image::{ImageFormat, RgbaImage};
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::Path;
use windows::core::HSTRING;
use windows::Globalization::Language;
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

fn default_installed_true() -> bool {
    true
}

/// Installed Windows OCR recognizer language metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcrLanguageInfo {
    pub tag: String,
    pub display_name: String,
    #[serde(default = "default_installed_true")]
    pub installed: bool,
}

/// Extracted text result returned by the Windows WinRT OCR engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcrExtractionResult {
    pub language: String,
    pub full_text: String,
    pub lines: Vec<String>,
}

/// Lists all OCR recognition languages currently installed on Windows.
pub fn list_available_ocr_languages() -> Result<Vec<OcrLanguageInfo>, String> {
    ensure_com_initialized()?;
    let langs = OcrEngine::AvailableRecognizerLanguages()
        .map_err(|err| format!("Failed to query OCR languages: {err}"))?;
    let count = langs
        .Size()
        .map_err(|err| format!("Failed to read OCR language count: {err}"))?;
    let mut out = Vec::with_capacity(count as usize);
    for idx in 0..count {
        if let Ok(lang) = langs.GetAt(idx) {
            let tag = lang
                .LanguageTag()
                .map(|s| s.to_string_lossy())
                .unwrap_or_default();
            let display_name = lang
                .DisplayName()
                .map(|s| s.to_string_lossy())
                .unwrap_or_else(|_| tag.clone());
            if !tag.is_empty() {
                out.push(OcrLanguageInfo {
                    tag,
                    display_name,
                    installed: true,
                });
            }
        }
    }
    Ok(out)
}

/// Lists installed Windows OCR languages plus ensured English (`en-US`), German (`de-DE`), and Italian (`it-IT`) choices.
pub fn list_supported_ocr_languages() -> Vec<OcrLanguageInfo> {
    let mut out = list_available_ocr_languages().unwrap_or_default();
    let defaults = [
        ("en-US", "English (United States)"),
        ("de-DE", "German (Germany)"),
        ("it-IT", "Italian (Italy)"),
    ];
    for (tag, display_name) in defaults {
        let exists = out.iter().any(|l| l.tag.eq_ignore_ascii_case(tag));
        if !exists {
            out.push(OcrLanguageInfo {
                tag: tag.to_string(),
                display_name: display_name.to_string(),
                installed: false,
            });
        }
    }
    out
}

/// Runs Windows WinRT OCR on an in-memory `RgbaImage`.
pub fn recognize_rgba_image(
    image: &RgbaImage,
    language_tag: Option<&str>,
) -> Result<OcrExtractionResult, String> {
    ensure_com_initialized()?;
    if image.width() == 0 || image.height() == 0 {
        return Err("Cannot run OCR on an empty image".to_string());
    }

    let mut png_bytes: Vec<u8> = Vec::new();
    let dyn_img = image::DynamicImage::ImageRgba8(image.clone());
    dyn_img
        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .map_err(|err| format!("Failed to encode image for OCR: {err}"))?;

    let stream = InMemoryRandomAccessStream::new()
        .map_err(|err| format!("Failed to create WinRT memory stream: {err}"))?;
    let writer = DataWriter::CreateDataWriter(&stream)
        .map_err(|err| format!("DataWriter creation failed: {err}"))?;
    writer
        .WriteBytes(&png_bytes)
        .map_err(|err| format!("DataWriter::WriteBytes failed: {err}"))?;
    writer
        .StoreAsync()
        .map_err(|err| format!("DataWriter::StoreAsync failed: {err}"))?
        .get()
        .map_err(|err| format!("DataWriter store await failed: {err}"))?;
    let _ = writer.DetachStream();
    stream
        .Seek(0)
        .map_err(|err| format!("Stream seek failed: {err}"))?;

    let decoder = BitmapDecoder::CreateAsync(&stream)
        .map_err(|err| format!("BitmapDecoder::CreateAsync failed: {err}"))?
        .get()
        .map_err(|err| format!("BitmapDecoder await failed: {err}"))?;
    let bitmap = decoder
        .GetSoftwareBitmapAsync()
        .map_err(|err| format!("GetSoftwareBitmapAsync failed: {err}"))?
        .get()
        .map_err(|err| format!("SoftwareBitmap await failed: {err}"))?;

    let (engine, pack_missing_tag) = create_ocr_engine(language_tag)?;
    let lang_used = engine
        .RecognizerLanguage()
        .and_then(|l| l.LanguageTag())
        .map(|s| s.to_string_lossy())
        .unwrap_or_else(|_| "default".to_string());
    let lang_report = if let Some(missing) = pack_missing_tag {
        format!("{lang_used} (requested {missing} pack not installed in Windows)")
    } else {
        lang_used
    };

    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|err| format!("OcrEngine::RecognizeAsync failed: {err}"))?
        .get()
        .map_err(|err| format!("OCR recognition await failed: {err}"))?;

    let mut lines = Vec::new();
    if let Ok(line_list) = result.Lines() {
        let count = line_list.Size().unwrap_or(0);
        for idx in 0..count {
            if let Ok(line) = line_list.GetAt(idx) {
                if let Ok(text) = line.Text() {
                    let s = text.to_string_lossy();
                    if !s.trim().is_empty() {
                        lines.push(s);
                    }
                }
            }
        }
    }

    let full_text = if !lines.is_empty() {
        lines.join("\n")
    } else {
        result
            .Text()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default()
    };

    Ok(OcrExtractionResult {
        language: lang_report,
        full_text,
        lines,
    })
}

/// Loads an image file from disk and runs Windows OCR on it.
pub fn recognize_image_file(
    path: &Path,
    language_tag: Option<&str>,
) -> Result<OcrExtractionResult, String> {
    let dyn_img = image::open(path)
        .map_err(|err| format!("Failed to open image {} for OCR: {err}", path.display()))?;
    recognize_rgba_image(&dyn_img.to_rgba8(), language_tag)
}

fn create_ocr_engine(language_tag: Option<&str>) -> Result<(OcrEngine, Option<String>), String> {
    let mut missing_requested: Option<String> = None;
    if let Some(tag) = language_tag.map(str::trim).filter(|s| !s.is_empty()) {
        let wide = HSTRING::from(tag);
        if let Ok(lang) = Language::CreateLanguage(&wide) {
            if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                return Ok((engine, None));
            }
        }
        missing_requested = Some(tag.to_string());
    }

    if let Ok(engine) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok((engine, missing_requested));
    }

    let langs = OcrEngine::AvailableRecognizerLanguages()
        .map_err(|err| format!("No Windows OCR languages available: {err}"))?;
    let count = langs.Size().unwrap_or(0);
    for idx in 0..count {
        if let Ok(lang) = langs.GetAt(idx) {
            if let Ok(engine) = OcrEngine::TryCreateFromLanguage(&lang) {
                return Ok((engine, missing_requested));
            }
        }
    }
    Err("No usable Windows OCR language pack is installed".to_string())
}