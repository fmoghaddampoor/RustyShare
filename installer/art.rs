use crate::installer_icon::app_icon::build_app_icon_rgba;
use std::{fs, io, path::Path};

pub fn write_bitmaps(stage: &Path) -> io::Result<()> {
    write_bitmap(&stage.join("banner.bmp"), (493, 58), (441, 5, 48), |_| {
        [255; 3]
    })?;
    write_bitmap(&stage.join("dialog.bmp"), (493, 312), (24, 98, 104), |x| {
        if x < 152 {
            [20, 24, 33]
        } else {
            [255; 3]
        }
    })
}

fn write_bitmap(
    path: &Path,
    (width, height): (u32, u32),
    (mark_x, mark_y, mark_size): (u32, u32, u32),
    background: impl Fn(u32) -> [u8; 3],
) -> io::Result<()> {
    let stride = (width * 3).div_ceil(4) * 4;
    let bytes = stride * height;
    let mark = build_app_icon_rgba(mark_size, false);
    let mut bitmap = b"BM".to_vec();
    for value in [
        54 + bytes,
        0,
        54,
        40,
        width,
        height,
        0x0018_0001,
        0,
        bytes,
        0,
        0,
        0,
        0,
    ] {
        bitmap.extend_from_slice(&value.to_le_bytes());
    }
    for y in (0..height).rev() {
        for x in 0..width {
            let mut rgb = background(x);
            if (mark_x..mark_x + mark_size).contains(&x)
                && (mark_y..mark_y + mark_size).contains(&y)
            {
                let index = (((y - mark_y) * mark_size + x - mark_x) * 4) as usize;
                let alpha = u16::from(mark[index + 3]);
                for (channel, target) in rgb.iter_mut().enumerate() {
                    *target = ((u16::from(mark[index + channel]) * alpha
                        + u16::from(*target) * (255 - alpha))
                        / 255) as u8;
                }
            }
            bitmap.extend(rgb.into_iter().rev());
        }
        bitmap.resize(bitmap.len() + (stride - width * 3) as usize, 0);
    }
    fs::write(path, bitmap)
}
