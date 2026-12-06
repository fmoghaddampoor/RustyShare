#[path = "../src/tray/app_icon.rs"]
pub(crate) mod app_icon;

use std::fs;
use std::io;
use std::path::Path;

pub fn write_app_icon(path: &Path) -> io::Result<()> {
    let sizes = [16, 24, 32, 48, 64, 128];
    let mut icon = vec![0, 0, 1, 0];
    icon.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = (6 + sizes.len() * 16) as u32;
    let mut images = Vec::new();
    for size in sizes {
        let rgba = app_icon::build_app_icon_rgba(size, false);
        let pixels = rgba.len() as u32;
        let mask_stride = size.div_ceil(32) * 4;
        let entry_size = 40 + pixels + mask_stride * size;

        icon.extend_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        icon.extend_from_slice(&entry_size.to_le_bytes());
        icon.extend_from_slice(&offset.to_le_bytes());
        offset += entry_size;

        for value in [40, size, size * 2, 0x0020_0001, 0, pixels, 0, 0, 0, 0] {
            images.extend_from_slice(&value.to_le_bytes());
        }
        for row in rgba.chunks_exact(size as usize * 4).rev() {
            for pixel in row.as_chunks::<4>().0 {
                images.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
            }
        }
        // The 32-bit color data carries alpha. The legacy monochrome mask is unused.
        images.resize(images.len() + (mask_stride * size) as usize, 0);
    }
    icon.extend(images);
    fs::write(path, icon)
}
