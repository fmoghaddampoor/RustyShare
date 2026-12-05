/// Generates RustyShare's original `size`x`size` RGBA Hex-Shutter icon (forged rust hexagon + cyan shutter).
pub fn build_app_icon_rgba(size: u32, recording: bool) -> Vec<u8> {
    let sz = size.max(16) as usize;
    let mut rgba = vec![0u8; sz * sz * 4];
    let scale = 32.0f32 / (sz as f32);
    let half = (sz as f32 - 1.0) * 0.5;

    for y in 0..sz {
        for x in 0..sz {
            let dx = (x as f32 - half) * scale;
            let dy = (y as f32 - half) * scale;
            let ax = dx.abs();
            let ay = dy.abs();
            // Pointy-top regular hexagon distance metric
            let hex_dist = (ax * 0.8660254 + ay * 0.5).max(ay);
            // Inner rotated shutter diamond (L1 norm)
            let diamond_dist = ax + ay;
            let euclid = (dx * dx + dy * dy).sqrt();
            let idx = (y * sz + x) * 4;

            if hex_dist <= 13.6 {
                let (r, g, b) = if hex_dist >= 10.2 {
                    // Forged rust-orange outer hexagon frame
                    (242u8, 100u8, 25u8)
                } else if (diamond_dist - 8.2).abs() <= 1.35 {
                    // Cyber-cyan optical shutter diamond
                    (6, 182, 212)
                } else if euclid <= 3.6 {
                    if recording {
                        (235, 52, 46)
                    } else {
                        (255, 166, 43)
                    }
                } else {
                    (20, 24, 33)
                };

                let alpha = if hex_dist > 12.6 {
                    ((13.6 - hex_dist).clamp(0.0, 1.0) * 255.0) as u8
                } else {
                    255
                };
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = alpha;
            }

            if recording {
                let bdx = x as f32 * scale - 24.5;
                let bdy = y as f32 * scale - 24.5;
                let bdist = (bdx * bdx + bdy * bdy).sqrt();
                if bdist <= 6.0 {
                    if bdist >= 4.6 {
                        rgba[idx] = 255;
                        rgba[idx + 1] = 255;
                        rgba[idx + 2] = 255;
                        rgba[idx + 3] = 255;
                    } else {
                        rgba[idx] = 235;
                        rgba[idx + 1] = 52;
                        rgba[idx + 2] = 46;
                        rgba[idx + 3] = 255;
                    }
                }
            }
        }
    }

    rgba
}
