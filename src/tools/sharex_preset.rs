use super::{ImageEffectLayer, NamedEffectPreset, WatermarkCorner};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

const MAX_ASSET_BYTES: u64 = 32 * 1024 * 1024;

pub(crate) fn import_effect_preset(
    path: &Path,
) -> Result<(NamedEffectPreset, Vec<String>), String> {
    let mut source = fs::File::open(path).map_err(|err| err.to_string())?;
    let mut marker = [0; 4];
    source
        .read_exact(&mut marker)
        .map_err(|err| err.to_string())?;
    let packaged = marker == *b"PK\x03\x04";
    let content = if packaged {
        archive_member(path, "Config.json", 2 * 1024 * 1024)?
    } else {
        read_limited(
            fs::File::open(path).map_err(|err| err.to_string())?,
            2 * 1024 * 1024,
        )?
    };
    let content = content
        .strip_prefix(&[0xef, 0xbb, 0xbf])
        .unwrap_or(&content);
    let json: Value = serde_json::from_slice(content)
        .map_err(|err| format!("Invalid effect configuration: {err}"))?;
    if json.get("base").is_some() || json.get("layers").is_some() {
        return serde_json::from_value(json)
            .map(|preset| (preset, Vec::new()))
            .map_err(|err| err.to_string());
    }
    let effects = json["Effects"]
        .as_array()
        .ok_or("The preset has no ShareX effect list")?;
    let mut preset = NamedEffectPreset {
        name: json["Name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or("ShareX preset")
            .to_string(),
        ..Default::default()
    };
    let mut skipped = Vec::new();
    for effect in effects {
        if effect["Enabled"].as_bool() == Some(false) {
            continue;
        }
        let type_name = effect["$type"]
            .as_str()
            .unwrap_or("Unknown effect")
            .split(',')
            .next()
            .unwrap_or_default()
            .rsplit('.')
            .next()
            .unwrap_or_default();
        let number = |key: &str, default: f64| effect[key].as_f64().unwrap_or(default);
        use ImageEffectLayer::*;
        let layer = match type_name {
            "Brightness" => BrightnessContrast {
                brightness: (number("Value", 0.0) * 255.0).round() as i32,
                contrast: 0.0,
            },
            "Contrast" => BrightnessContrast {
                brightness: 0,
                contrast: ((number("Value", 1.0) - 1.0) * 100.0) as f32,
            },
            "Gamma" => Gamma {
                gamma: number("Value", 1.0) as f32,
            },
            "Grayscale" => Grayscale,
            "Inverse" | "Invert" => Invert,
            "Sepia" => Sepia,
            "GaussianBlur" | "Blur" => Blur {
                sigma: number("Radius", 4.0) as f32,
            },
            "Pixelate" => Pixelate {
                block_size: number("Size", 10.0) as u32,
            },
            "AutoCrop" => AutoCrop { tolerance: 12 },
            "DrawImage" => match load_watermark(path, packaged, effect) {
                Ok(layer) => layer,
                Err(err) => {
                    skipped.push(format!("{type_name} ({err})"));
                    continue;
                }
            },
            _ => {
                skipped.push(type_name.to_string());
                continue;
            }
        };
        preset.layers.push(layer);
    }
    if preset.layers.is_empty() && !skipped.is_empty() {
        return Err(format!(
            "No enabled effects could be imported: {}",
            skipped.join(", ")
        ));
    }
    Ok((preset, skipped))
}

fn load_watermark(
    source: &Path,
    packaged: bool,
    effect: &Value,
) -> Result<ImageEffectLayer, String> {
    let asset_name = effect["ImageLocation"]
        .as_str()
        .ok_or("missing image location")?
        .replace('\\', "/");
    let relative = Path::new(&asset_name);
    if asset_name.is_empty()
        || asset_name.starts_with('-')
        || !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err("image location must be a relative asset path".into());
    }
    let pixels = if packaged {
        archive_member(source, &asset_name, MAX_ASSET_BYTES)?
    } else {
        let folder = source.parent().unwrap_or_else(|| Path::new("."));
        let directory = folder.canonicalize().map_err(|err| err.to_string())?;
        let image = folder
            .join(relative)
            .canonicalize()
            .map_err(|err| err.to_string())?;
        if !image.starts_with(directory) {
            return Err("image is outside the preset folder".into());
        }
        read_limited(
            fs::File::open(image).map_err(|err| err.to_string())?,
            MAX_ASSET_BYTES,
        )?
    };
    let image_hash = crate::uploader::crypto::sha256_hex(&pixels);
    let folder = crate::config::AppSettings::config_directory().join("effect-assets");
    fs::create_dir_all(&folder).map_err(|err| err.to_string())?;
    let image_path: PathBuf = folder.join(format!("{image_hash}.png"));
    let image = image::load_from_memory(&pixels).map_err(|err| err.to_string())?;
    image.save(&image_path).map_err(|err| err.to_string())?;
    let corner = match effect["Placement"].as_str().unwrap_or("TopLeft") {
        "TopRight" => WatermarkCorner::TopRight,
        "BottomLeft" => WatermarkCorner::BottomLeft,
        "BottomRight" => WatermarkCorner::BottomRight,
        "Center" | "MiddleCenter" => WatermarkCorner::Center,
        _ => WatermarkCorner::TopLeft,
    };
    Ok(ImageEffectLayer::ImageWatermark {
        image_path,
        corner,
        margin: 0,
        scale_pct: 20,
        opacity: (effect["Opacity"]
            .as_f64()
            .unwrap_or(100.0)
            .clamp(0.0, 100.0)
            * 2.55)
            .round() as u8,
    })
}

fn read_limited(input: impl Read, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    input
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| err.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("Preset or asset exceeds the supported size".into());
    }
    Ok(bytes)
}

fn archive_member(archive: &Path, member: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut child = Command::new("tar.exe")
        .arg("-xOf")
        .arg(archive)
        .arg("--")
        .arg(member)
        .creation_flags(0x08000000)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| err.to_string())?;
    let bytes = read_limited(child.stdout.take().expect("tar stdout was piped"), limit);
    if bytes.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|err| err.to_string())?;
    if status.success() {
        bytes
    } else {
        Err(format!("Could not extract {member} from the preset"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_supported_sharex_effects_and_names_skipped_types() {
        let source = std::env::temp_dir().join(format!("rustyshare-{}.sxie", uuid::Uuid::new_v4()));
        fs::write(
            &source,
            r#"{"Name":"Example","Effects":[
          {"$type":"ShareX.ImageEffectsLib.Gamma, ShareX.ImageEffectsLib","Value":1.5},
          {"$type":"ShareX.ImageEffectsLib.Sepia, ShareX.ImageEffectsLib","Enabled":false},
          {"$type":"ShareX.ImageEffectsLib.Unknown, ShareX.ImageEffectsLib"}
        ]}"#,
        )
        .unwrap();
        let result = import_effect_preset(&source);
        let _ = fs::remove_file(source);
        let (preset, skipped) = result.unwrap();
        assert_eq!(preset.name, "Example");
        assert_eq!(preset.layers, [ImageEffectLayer::Gamma { gamma: 1.5 }]);
        assert_eq!(skipped, ["Unknown"]);
    }
}
