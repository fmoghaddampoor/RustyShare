//! CPU inference and alpha compositing for ONNX subject-segmentation models.

use image::{imageops, GrayImage, RgbaImage};
use ort::{session::Session, value::Tensor};
use std::path::Path;

/// Accepts a single ImageNet-normalized RGB input and uses the first output mask.
pub(crate) fn remove_background(
    source: &RgbaImage,
    runtime: &Path,
    model: &Path,
) -> Result<RgbaImage, String> {
    ort::init_from(runtime)
        .map_err(|err| format!("Could not load ONNX Runtime: {err}"))?
        .commit();
    let mut session = Session::builder()
        .and_then(|mut builder| builder.commit_from_file(model))
        .map_err(|err| format!("Could not open segmentation model: {err}"))?;
    let [input] = session.inputs() else {
        return Err("The model must have one image input".into());
    };
    let input_shape = input
        .dtype()
        .tensor_shape()
        .ok_or("The model input must be a tensor")?;
    let (height, width, channels_last) = match &input_shape[..] {
        [1 | -1, 3, height, width] => (*height, *width, false),
        [1 | -1, height, width, 3] => (*height, *width, true),
        _ => return Err("Expected a single RGB NCHW or NHWC input".into()),
    };
    let width = input_size(width)?;
    let height = input_size(height)?;
    let resized = imageops::resize(source, width, height, imageops::FilterType::Triangle);
    let pixels = normalized_input(&resized, channels_last);
    let shape = if channels_last {
        [1, height as usize, width as usize, 3]
    } else {
        [1, 3, height as usize, width as usize]
    };
    let image =
        Tensor::from_array((shape, pixels.into_boxed_slice())).map_err(|err| err.to_string())?;
    let outputs = session
        .run(ort::inputs![image])
        .map_err(|err| format!("Model inference failed: {err}"))?;
    let (_, output) = outputs
        .iter()
        .next()
        .ok_or("The model did not return a mask")?;
    let (shape, values) = output
        .try_extract_tensor::<f32>()
        .map_err(|err| format!("Invalid output mask: {err}"))?;
    let (height, width) = match &shape[..] {
        [1, 1, height, width] | [1, height, width, 1] | [1, height, width] | [height, width] => {
            (*height, *width)
        }
        _ => return Err("Expected one grayscale mask in the first output".into()),
    };
    let width = u32::try_from(width).map_err(|_| "Invalid mask width")?;
    let height = u32::try_from(height).map_err(|_| "Invalid mask height")?;
    let mask = mask_image(width, height, values)?;
    Ok(apply_mask(source, &mask))
}

fn input_size(size: i64) -> Result<u32, String> {
    match size {
        -1 => Ok(320),
        1..=4096 => Ok(size as u32),
        _ => Err("Unsupported segmentation model input size".into()),
    }
}

fn normalized_input(image: &RgbaImage, channels_last: bool) -> Vec<f32> {
    let count = image.width() as usize * image.height() as usize;
    let mut result = vec![0.0; count * 3];
    let mean = [0.485, 0.456, 0.406];
    let deviation = [0.229, 0.224, 0.225];
    for (index, pixel) in image.pixels().enumerate() {
        for channel in 0..3 {
            let destination = if channels_last {
                index * 3 + channel
            } else {
                channel * count + index
            };
            result[destination] =
                (f32::from(pixel[channel]) / 255.0 - mean[channel]) / deviation[channel];
        }
    }
    result
}

fn mask_image(width: u32, height: u32, values: &[f32]) -> Result<GrayImage, String> {
    if width == 0 || height == 0 || values.iter().any(|value| !value.is_finite()) {
        return Err("The segmentation model produced an invalid mask".into());
    }
    let (min, max) = values
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), &value| {
            (min.min(value), max.max(value))
        });
    let range = max - min;
    let bytes = values
        .iter()
        .map(|value| {
            let intensity = if range > f32::EPSILON {
                (value - min) / range
            } else {
                *value
            };
            (intensity.clamp(0.0, 1.0) * 255.0).round() as u8
        })
        .collect();
    GrayImage::from_raw(width, height, bytes)
        .ok_or_else(|| "Mask dimensions do not match its values".into())
}

fn apply_mask(source: &RgbaImage, mask: &GrayImage) -> RgbaImage {
    let mask = imageops::resize(
        mask,
        source.width(),
        source.height(),
        imageops::FilterType::Triangle,
    );
    let mut result = source.clone();
    for (pixel, mask) in result.pixels_mut().zip(mask.pixels()) {
        pixel[3] = ((u16::from(pixel[3]) * u16::from(mask[0]) + 127) / 255) as u8;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn normalizes_soft_mask_and_preserves_existing_transparency() {
        let mask = mask_image(3, 1, &[2.0, 3.0, 4.0]).unwrap();
        let original = RgbaImage::from_pixel(3, 1, Rgba([9, 21, 33, 128]));
        let result = apply_mask(&original, &mask);
        assert_eq!(
            result.pixels().map(|pixel| pixel[3]).collect::<Vec<_>>(),
            [0, 64, 128]
        );
        assert_eq!(result.get_pixel(2, 0).0[..3], [9, 21, 33]);
    }

    #[test]
    #[ignore = "requires the official ONNX Runtime DLL and a U2NETP model"]
    fn runs_with_official_runtime_and_u2netp_model() {
        let runtime = std::env::var_os("RUSTYSHARE_TEST_ONNX_RUNTIME").unwrap();
        let model = std::env::var_os("RUSTYSHARE_TEST_ONNX_MODEL").unwrap();
        let image = RgbaImage::from_fn(48, 64, |x, y| {
            if (12..36).contains(&x) && (10..54).contains(&y) {
                Rgba([220, 70, 30, 255])
            } else {
                Rgba([22, 55, 180, 255])
            }
        });
        let output = remove_background(&image, Path::new(&runtime), Path::new(&model)).unwrap();
        assert_eq!(output.dimensions(), image.dimensions());
        assert!(output.pixels().any(|pixel| pixel[3] < 255));
    }
}
