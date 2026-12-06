use crate::capture::save_image_to_file;
use crate::config::ImageFormatSetting;
use crate::editor::rasterizer::draw_text_onto_rgba;
use crate::uploader::crypto::hex_lower;
use crate::uploader::{sftp, FtpProtocol, UploaderSettings};
use image::{imageops, DynamicImage, Rgba, RgbaImage};
use std::fmt::Write as _;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Color conversions for ShareX Color Picker dialog.
pub fn rgb_to_hsl(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0, l * 100.0);
    }
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let mut h = if (max - r).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    (h * 360.0, s * 100.0, l * 100.0)
}

/// Converts HSL `(h: 0..360, s: 0..100, l: 0..100)` back to `[r, g, b]`.
pub fn hsl_to_rgb(h_deg: f32, s_pct: f32, l_pct: f32) -> [u8; 3] {
    let h = ((h_deg % 360.0) + 360.0) % 360.0 / 360.0;
    let s = (s_pct / 100.0).clamp(0.0, 1.0);
    let l = (l_pct / 100.0).clamp(0.0, 1.0);
    if s < 1e-6 {
        let v = (l * 255.0).round() as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue2rgb = |mut t: f32| -> f32 {
        if t < 0.0 { t += 1.0; }
        if t > 1.0 { t -= 1.0; }
        if t < 1.0 / 6.0 { return p + (q - p) * 6.0 * t; }
        if t < 0.5 { return q; }
        if t < 2.0 / 3.0 { return p + (q - p) * (2.0 / 3.0 - t) * 6.0; }
        p
    };
    [
        (hue2rgb(h + 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8,
        (hue2rgb(h) * 255.0).round().clamp(0.0, 255.0) as u8,
        (hue2rgb(h - 1.0 / 3.0) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Converts `[r, g, b]` to HSV `(h: 0..360, s: 0..100, v: 0..100)`.
pub fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let s = if max < 1e-6 { 0.0 } else { d / max };
    let h = if d < 1e-6 {
        0.0
    } else if (max - r).abs() < 1e-6 {
        ((g - b) / d + if g < b { 6.0 } else { 0.0 }) * 60.0
    } else if (max - g).abs() < 1e-6 {
        ((b - r) / d + 2.0) * 60.0
    } else {
        ((r - g) / d + 4.0) * 60.0
    };
    (h, s * 100.0, max * 100.0)
}

/// Converts `[r, g, b]` to CMYK percentages `(c, m, y, k)`.
pub fn rgb_to_cmyk(rgb: [u8; 3]) -> (f32, f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let k = 1.0 - r.max(g).max(b);
    if k >= 0.9999 {
        return (0.0, 0.0, 0.0, 100.0);
    }
    let c = (1.0 - r - k) / (1.0 - k);
    let m = (1.0 - g - k) / (1.0 - k);
    let y = (1.0 - b - k) / (1.0 - k);
    (c * 100.0, m * 100.0, y * 100.0, k * 100.0)
}

/// All standard ShareX color notation strings for a single RGB color.
#[derive(Debug, Clone)]
pub struct ColorVariants {
    pub hex: String,
    pub rgb: String,
    pub hsl: String,
    pub hsv: String,
    pub cmyk: String,
    pub decimal: u32,
}

/// Formats `[r, g, b]` into Hex, RGB, HSL, HSV, CMYK, and 24-bit Decimal.
pub fn format_color_variants(rgb: [u8; 3]) -> ColorVariants {
    let (h, sl, l) = rgb_to_hsl(rgb);
    let (hv, sv, v) = rgb_to_hsv(rgb);
    let (c, m, y, k) = rgb_to_cmyk(rgb);
    let decimal = ((rgb[0] as u32) << 16) | ((rgb[1] as u32) << 8) | (rgb[2] as u32);
    ColorVariants {
        hex: format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
        rgb: format!("rgb({}, {}, {})", rgb[0], rgb[1], rgb[2]),
        hsl: format!("hsl({h:.0}, {sl:.0}%, {l:.0}%)"),
        hsv: format!("hsv({hv:.0}, {sv:.0}%, {v:.0}%)"),
        cmyk: format!("cmyk({c:.0}%, {m:.0}%, {y:.0}%, {k:.0}%)"),
        decimal,
    }
}

/// Computes IEEE 802.3 CRC-32 lowercase hex digest.
pub fn crc32_hex(data: &[u8]) -> String {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    format!("{:08x}", !crc)
}

/// Computes RFC 1321 MD5 lowercase hex digest.
pub fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let mut k = [0u32; 64];
    for (i, slot) in k.iter_mut().enumerate() {
        *slot = ((((i as f64 + 1.0).sin()).abs()) * 4294967296.0) as u32;
    }
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let mut a0 = 0x6745_2301u32;
    let mut b0 = 0xefcd_ab89u32;
    let mut c0 = 0x98ba_dcfeu32;
    let mut d0 = 0x1032_5476u32;

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = if i < 16 {
                ((b & c) | ((!b) & d), i)
            } else if i < 32 {
                ((d & b) | ((!d) & c), (5 * i + 1) % 16)
            } else if i < 48 {
                (b ^ c ^ d, (3 * i + 5) % 16)
            } else {
                (c ^ (b | (!d)), (7 * i) % 16)
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    hex_lower(&out)
}

/// Computes FIPS 180-4 SHA-1 lowercase hex digest.
pub fn sha1_hex(data: &[u8]) -> String {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDCu32),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (idx, word) in h.iter().enumerate() {
        out[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    hex_lower(&out)
}

/// Computes FIPS 180-4 SHA-512 lowercase hex digest.
pub fn sha512_hex(data: &[u8]) -> String {
    const K: [u64; 80] = [
        0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc,
        0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b, 0xab1c5ed5da6d8118,
        0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2,
        0x72be5d74f27b896f, 0x80deb1fe3b1696b1, 0x9bdc06a725c71235, 0xc19bf174cf692694,
        0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65,
        0x2de92c6f592b0275, 0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5,
        0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
        0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70,
        0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed, 0x53380d139d95b3df,
        0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b,
        0xa2bfe8a14cf10364, 0xa81a664bbc423001, 0xc24b8b70d0f89791, 0xc76c51a30654be30,
        0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8,
        0x19a4c116b8d2d0c8, 0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8,
        0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
        0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec,
        0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915, 0xc67178f2e372532b,
        0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178,
        0x06f067aa72176fba, 0x0a637dc5a2c898a6, 0x113f9804bef90dae, 0x1b710b35131c471b,
        0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c,
        0x4cc5d4becb3e42b6, 0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817,
    ];
    let mut h: [u64; 8] = [
        0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
        0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
    ];
    let bit_len = (data.len() as u128).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 128 != 112 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for block in msg.chunks_exact(128) {
        let mut w = [0u64; 80];
        for i in 0..16 {
            w[i] = u64::from_be_bytes([
                block[i * 8], block[i * 8 + 1], block[i * 8 + 2], block[i * 8 + 3],
                block[i * 8 + 4], block[i * 8 + 5], block[i * 8 + 6], block[i * 8 + 7],
            ]);
        }
        for i in 16..80 {
            let s0 = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let s1 = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 64];
    for (idx, word) in h.iter().enumerate() {
        out[idx * 8..idx * 8 + 8].copy_from_slice(&word.to_be_bytes());
    }
    hex_lower(&out)
}

/// Complete hash summary returned by `compute_file_hashes`.
#[derive(Debug, Clone)]
pub struct FileHashReport {
    pub size_bytes: u64,
    pub crc32: String,
    pub md5: String,
    pub sha1: String,
    pub sha256: String,
    pub sha512: String,
}

/// Computes CRC32, MD5, SHA-1, SHA-256, and SHA-512 digests for `path`.
pub fn compute_file_hashes(path: &Path) -> Result<FileHashReport, String> {
    let data = fs::read(path)
        .map_err(|err| format!("Failed to read {} for hashing: {err}", path.display()))?;
    Ok(FileHashReport {
        size_bytes: data.len() as u64,
        crc32: crc32_hex(&data),
        md5: md5_hex(&data),
        sha1: sha1_hex(&data),
        sha256: crate::uploader::crypto::sha256_hex(&data),
        sha512: sha512_hex(&data),
    })
}

/// Output format for the Directory Indexer tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndexFormat {
    #[default]
    Markdown,
    Html,
    PlainText,
}

/// Walks `dir` up to `max_depth` and formats a clean directory listing report.
pub fn generate_directory_index(
    dir: &Path,
    max_depth: usize,
    include_hidden: bool,
    format: IndexFormat,
) -> Result<String, String> {
    if !dir.is_dir() {
        return Err(format!("Directory does not exist: {}", dir.display()));
    }
    let mut lines: Vec<(usize, String, bool, u64)> = Vec::new();
    collect_dir_entries(dir, 0, max_depth.clamp(1, 10), include_hidden, &mut lines);

    let title = dir.display().to_string();
    match format {
        IndexFormat::PlainText => {
            let mut out = format!("Directory Index: {title}\n\n");
            for (depth, name, is_dir, size) in &lines {
                let indent = "  ".repeat(*depth);
                if *is_dir {
                    let _ = writeln!(out, "{indent}[DIR] {name}/");
                } else {
                    let _ = writeln!(out, "{indent}{name} ({size} bytes)");
                }
            }
            Ok(out)
        }
        IndexFormat::Markdown => {
            let mut out = format!("# Directory Index: `{title}`\n\n");
            for (depth, name, is_dir, size) in &lines {
                let indent = "  ".repeat(*depth);
                if *is_dir {
                    let _ = writeln!(out, "{indent}- **{name}/**");
                } else {
                    let _ = writeln!(out, "{indent}- `{name}` ({size} bytes)");
                }
            }
            Ok(out)
        }
        IndexFormat::Html => {
            let mut out = format!(
                "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Index of {title}</title>\
                <style>body{{font-family:system-ui,sans-serif;background:#11151d;color:#e6edf3;padding:24px}}\
                li{{margin:3px 0}}.dir{{color:#38bdf8;font-weight:600}}.sz{{color:#94a3b8;font-size:12px}}</style>\
                </head><body><h2>Directory Index: {title}</h2><ul>\n"
            );
            for (depth, name, is_dir, size) in &lines {
                let pad = depth * 18;
                if *is_dir {
                    let _ = writeln!(out, "<li style=\"margin-left:{pad}px\" class=\"dir\">{name}/</li>");
                } else {
                    let _ = writeln!(
                        out,
                        "<li style=\"margin-left:{pad}px\">{name} <span class=\"sz\">({size} bytes)</span></li>"
                    );
                }
            }
            out.push_str("</ul></body></html>");
            Ok(out)
        }
    }
}

fn collect_dir_entries(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    include_hidden: bool,
    out: &mut Vec<(usize, String, bool, u64)>,
) {
    if depth >= max_depth {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if !include_hidden && name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            out.push((depth, name, true, 0));
            collect_dir_entries(&p, depth + 1, max_depth, include_hidden, out);
        } else {
            let size = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            out.push((depth, name, false, size));
        }
    }
}

/// Batch-converts `inputs` into `format` (with optional `max_width` resize) inside `out_dir`.
pub fn batch_convert_images(
    inputs: &[PathBuf],
    out_dir: &Path,
    format: ImageFormatSetting,
    max_width: u32,
) -> Result<usize, String> {
    fs::create_dir_all(out_dir)
        .map_err(|err| format!("Failed to create output folder {}: {err}", out_dir.display()))?;
    let mut converted = 0usize;
    let ext = format.extension();
    for src in inputs {
        let Ok(img) = image::open(src) else {
            continue;
        };
        let mut rgba = img.to_rgba8();
        if max_width > 0 && rgba.width() > max_width {
            let ratio = max_width as f32 / rgba.width() as f32;
            let new_h = (rgba.height() as f32 * ratio).round().max(1.0) as u32;
            rgba = DynamicImage::ImageRgba8(rgba)
                .resize_exact(max_width, new_h, imageops::FilterType::Lanczos3)
                .to_rgba8();
        }
        let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
        let dest = out_dir.join(format!("{stem}.{ext}"));
        save_image_to_file(&rgba, &dest, format)?;
        converted += 1;
    }
    Ok(converted)
}

/// Renders source code text into a sleek dark/light window image snapshot (ShareX Code Snapshot tool).
pub fn render_code_snippet_image(code: &str, title: &str, dark_theme: bool) -> RgbaImage {
    let lines: Vec<&str> = code.lines().take(60).collect();
    let line_count = lines.len().max(1);
    let max_cols = lines
        .iter()
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(24)
        .clamp(24, 120);
    let pad_x = 24u32;
    let pad_y = 20u32;
    let header_h = 34u32;
    let line_h = 20u32;
    let gutter_w = 42u32;
    let win_w = (pad_x * 2 + gutter_w + (max_cols as u32) * 9).clamp(420, 1280);
    let win_h = (pad_y * 2 + header_h + (line_count as u32) * line_h + 18).clamp(160, 1600);

    let outer_bg = if dark_theme { [15, 23, 42, 255] } else { [226, 232, 240, 255] };
    let card_bg = if dark_theme { [24, 28, 36, 255] } else { [255, 255, 255, 255] };
    let title_bg = if dark_theme { [33, 38, 50, 255] } else { [241, 245, 249, 255] };
    let text_fg = if dark_theme { [226, 232, 240, 255] } else { [30, 41, 59, 255] };
    let gutter_fg = if dark_theme { [100, 116, 139, 255] } else { [148, 163, 184, 255] };

    let mut out = RgbaImage::from_pixel(win_w, win_h, Rgba(outer_bg));
    let cx0 = pad_x;
    let cy0 = pad_y;
    let cw = win_w - pad_x * 2;
    let ch = win_h - pad_y * 2;
    for y in cy0..(cy0 + ch) {
        for x in cx0..(cx0 + cw) {
            let col = if y < cy0 + header_h { title_bg } else { card_bg };
            out.put_pixel(x, y, Rgba(col));
        }
    }
    let dots = [
        (cx0 + 18, [239, 68, 68, 255]),
        (cx0 + 36, [245, 158, 11, 255]),
        (cx0 + 54, [34, 197, 94, 255]),
    ];
    for (dx, dcol) in dots {
        let dy_c = cy0 + header_h / 2;
        for dy in -5i32..=5 {
            for dxo in -5i32..=5 {
                if dxo * dxo + dy * dy <= 25 {
                    out.put_pixel((dx as i32 + dxo) as u32, (dy_c as i32 + dy) as u32, Rgba(dcol));
                }
            }
        }
    }
    let header_title = if title.trim().is_empty() { "snippet.rs" } else { title.trim() };
    draw_text_onto_rgba(&mut out, (cx0 + 74) as f32, (cy0 + 9) as f32, header_title, text_fg, 14.0, false);

    for (idx, line) in lines.iter().enumerate() {
        let ty = (cy0 + header_h + 10 + (idx as u32) * line_h) as f32;
        let ln = format!("{:>2}", idx + 1);
        draw_text_onto_rgba(&mut out, (cx0 + 10) as f32, ty, &ln, gutter_fg, 14.0, false);
        let trimmed = line.trim_start();
        let line_col = if trimmed.starts_with("//") || trimmed.starts_with('#') {
            [106, 153, 85, 255]
        } else if trimmed.starts_with("fn ")
            || trimmed.starts_with("pub ")
            || trimmed.starts_with("use ")
            || trimmed.starts_with("def ")
            || trimmed.starts_with("let ")
        {
            [86, 156, 214, 255]
        } else {
            text_fg
        };
        draw_text_onto_rgba(&mut out, (cx0 + gutter_w) as f32, ty, line, line_col, 14.0, false);
    }
    out
}

/// Built-in quick DNS presets for Windows network adapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DnsPreset {
    Dhcp,
    Cloudflare,
    Google,
    Quad9,
}

impl DnsPreset {
    /// Returns all DNS presets.
    pub fn all() -> &'static [DnsPreset] {
        &[
            DnsPreset::Dhcp,
            DnsPreset::Cloudflare,
            DnsPreset::Google,
            DnsPreset::Quad9,
        ]
    }

    /// Display label.
    pub fn label(self) -> &'static str {
        match self {
            DnsPreset::Dhcp => "Automatic (DHCP)",
            DnsPreset::Cloudflare => "Cloudflare (1.1.1.1 / 1.0.0.1)",
            DnsPreset::Google => "Google DNS (8.8.8.8 / 8.8.4.4)",
            DnsPreset::Quad9 => "Quad9 Security (9.9.9.9)",
        }
    }

    /// Primary and secondary DNS servers (`None` for DHCP).
    pub fn servers(self) -> Option<(&'static str, &'static str)> {
        match self {
            DnsPreset::Dhcp => None,
            DnsPreset::Cloudflare => Some(("1.1.1.1", "1.0.0.1")),
            DnsPreset::Google => Some(("8.8.8.8", "8.8.4.4")),
            DnsPreset::Quad9 => Some(("9.9.9.9", "149.112.112.112")),
        }
    }
}

/// Lists Windows network interface names via `netsh interface show interface`.
pub fn list_network_adapters() -> Vec<String> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let Ok(out) = Command::new("netsh")
        .args(["interface", "show", "interface"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let mut adapters = Vec::new();
    for line in text.lines().skip(3) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("total ") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split_whitespace().collect();
        if cols.len() >= 4 {
            adapters.push(cols[3..].join(" "));
        }
    }
    adapters
}

/// Applies `preset` DNS configuration to `adapter` via an elevated `netsh` PowerShell prompt.
pub fn apply_dns_preset(adapter: &str, preset: DnsPreset) -> Result<String, String> {
    let clean = adapter.trim();
    if clean.is_empty() {
        return Err("Select a network adapter first".to_string());
    }
    let escaped = clean.replace('"', "");
    let ps_cmd = match preset.servers() {
        None => format!("netsh interface ip set dns name=\"{escaped}\" dhcp"),
        Some((p1, p2)) => format!(
            "netsh interface ip set dns name=\"{escaped}\" static {p1}; netsh interface ip add dns name=\"{escaped}\" {p2} index=2"
        ),
    };
    let status = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-Command",
            &format!(
                "Start-Process -FilePath netsh -Verb RunAs -Wait -ArgumentList 'interface ip set dns name=\"{escaped}\" {}'",
                match preset.servers() {
                    None => "dhcp".to_string(),
                    Some((p1, _)) => format!("static {p1}"),
                }
            ),
        ])
        .status()
        .map_err(|err| format!("Failed to launch DNS helper: {err}"))?;
    let _ = ps_cmd;
    if status.success() {
        Ok(format!("Requested DNS change ({}) on {clean}", preset.label()))
    } else {
        Err("DNS update was cancelled or elevated permission was denied".to_string())
    }
}

/// Remote directory item returned by the built-in FTP/SFTP browser.
#[derive(Debug, Clone)]
pub struct FtpRemoteEntry {
    pub name: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified: String,
}

fn build_ftp_base_url(settings: &UploaderSettings, remote_dir: &str) -> Result<(String, String), String> {
    let host = settings.ftp_host.trim();
    if host.is_empty() {
        return Err("Configure FTP/FTPS/SFTP Host in Settings -> Uploaders first".to_string());
    }
    let port = if settings.ftp_port == 0 {
        match settings.ftp_protocol {
            FtpProtocol::Ftp | FtpProtocol::Ftps => 21,
            FtpProtocol::Sftp => 22,
        }
    } else {
        settings.ftp_port
    };
    let dir_clean = remote_dir.trim().trim_matches('/');
    let scheme = if settings.ftp_protocol == FtpProtocol::Ftps && port == 21 {
        "ftp"
    } else {
        settings.ftp_protocol.scheme()
    };
    let url = if dir_clean.is_empty() {
        format!("{scheme}://{host}:{port}/")
    } else {
        let directory = dir_clean.split('/').map(crate::uploader::crypto::url_encode).collect::<Vec<_>>().join("/");
        format!("{scheme}://{host}:{port}/{directory}/")
    };
    let userpass = format!("{}:{}", settings.ftp_username.trim(), settings.ftp_password);
    Ok((url, userpass))
}

fn ftp_command(settings: &UploaderSettings) -> Command {
    let mut curl = Command::new("curl.exe");
    if settings.ftp_protocol == FtpProtocol::Ftps {
        curl.arg("--ssl-reqd");
    }
    curl.creation_flags(0x08000000);
    curl
}

/// Lists files and subfolders in `remote_dir`.
pub fn list_ftp_directory(
    settings: &UploaderSettings,
    remote_dir: &str,
) -> Result<Vec<FtpRemoteEntry>, String> {
    if settings.ftp_protocol == FtpProtocol::Sftp {
        let path = sftp::remote_path(remote_dir, "");
        let entries = sftp::connect(settings)?.readdir(path).map_err(|err| err.to_string())?;
        return Ok(entries.into_iter().filter_map(|(path, stat)| {
            let name = path.file_name()?.to_str()?.to_owned();
            let modified = stat.mtime
                .and_then(|time| i64::try_from(time).ok())
                .and_then(|time| chrono::DateTime::from_timestamp(time, 0))
                .map(|date| date.to_rfc3339()).unwrap_or_default();
            Some(FtpRemoteEntry { name, is_dir: stat.is_dir(), size_bytes: stat.size.unwrap_or_default(), modified })
        }).collect());
    }
    let (url, userpass) = build_ftp_base_url(settings, remote_dir)?;
    let out = ftp_command(settings)
        .args(["-sS", "--max-time", "30", "--user", &userpass, &url])
        .output()
        .map_err(|err| format!("Failed to invoke curl.exe: {err}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let mut entries = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        if parts.len() >= 9 {
            let is_dir = parts[0].starts_with('d');
            let size_bytes = parts[4].parse::<u64>().unwrap_or(0);
            let name = trimmed[parts[8].as_ptr() as usize - trimmed.as_ptr() as usize..].to_owned();
            if name != "." && name != ".." {
                entries.push(FtpRemoteEntry {
                    name,
                    is_dir,
                    size_bytes,
                    modified: ftp_modified(parts[5], parts[6], parts[7]),
                });
            }
        } else {
            entries.push(FtpRemoteEntry {
                name: trimmed.to_string(),
                is_dir: trimmed.ends_with('/'),
                size_bytes: 0,
                modified: String::new(),
            });
        }
    }
    Ok(entries)
}

fn ftp_modified(month: &str, day: &str, year_or_time: &str) -> String {
    if let Ok(date) = chrono::NaiveDate::parse_from_str(&format!("{month} {day} {year_or_time}"), "%b %d %Y") {
        return format!("{date}T00:00:00");
    }
    let now = chrono::Local::now().naive_local();
    use chrono::Datelike;
    for year in [now.year(), now.year() - 1] {
        let value = format!("{month} {day} {year} {year_or_time}");
        if let Ok(date) = chrono::NaiveDateTime::parse_from_str(&value, "%b %d %Y %H:%M") {
            if date <= now + chrono::Duration::days(1) {
                return date.format("%Y-%m-%dT%H:%M:%S").to_string();
            }
        }
    }
    String::new()
}

/// Downloads a remote FTP/FTPS/SFTP file into `dest_file`.
pub fn download_ftp_file(
    settings: &UploaderSettings,
    remote_dir: &str,
    file_name: &str,
    dest_file: &Path,
) -> Result<PathBuf, String> {
    validate_ftp_name(file_name)?;
    if settings.ftp_protocol == FtpProtocol::Sftp {
        let path = sftp::remote_path(remote_dir, file_name);
        let sftp = sftp::connect(settings)?;
        let mut source = sftp.open(Path::new(&path)).map_err(|err| err.to_string())?;
        let temporary = dest_file.with_file_name(format!(".rustyshare-{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| {
            let mut file = fs::File::create_new(&temporary)?;
            std::io::copy(&mut source, &mut file)?;
            drop(file);
            fs::rename(&temporary, dest_file)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        return result.map(|_| dest_file.to_path_buf()).map_err(|err| err.to_string());
    }
    let (base, userpass) = build_ftp_base_url(settings, remote_dir)?;
    let url = format!("{base}{}", crate::uploader::crypto::url_encode(file_name));
    let out = ftp_command(settings)
        .args(["-sS", "--connect-timeout", "15", "--user", &userpass, "-o"])
        .arg(dest_file)
        .arg(&url)
        .output()
        .map_err(|err| format!("Failed to invoke curl.exe: {err}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(dest_file.to_path_buf())
}

/// Renames an entry in the current FTP, FTPS, or SFTP directory.
pub fn rename_ftp_entry(settings: &UploaderSettings, remote_dir: &str, old: &str, new: &str) -> Result<(), String> {
    validate_ftp_name(old)?;
    validate_ftp_name(new)?;
    if old == new { return Ok(()); }
    if settings.ftp_protocol == FtpProtocol::Sftp {
        let old = sftp::remote_path(remote_dir, old);
        let new = sftp::remote_path(remote_dir, new);
        return sftp::connect(settings)?
            .rename(Path::new(&old), Path::new(&new), Some(ssh2::RenameFlags::empty()))
            .map_err(|err| err.to_string());
    }
    if list_ftp_directory(settings, remote_dir)?.iter().any(|entry| entry.name == new) {
        return Err("An item with that name is already present".into());
    }
    let (base, credentials) = build_ftp_base_url(settings, remote_dir)?;
    let mut curl = ftp_command(settings);
    curl.args(["-sS", "--max-time", "30", "--user", &credentials]);
    curl.args(["-Q", &format!("+RNFR {old}"), "-Q", &format!("+RNTO {new}")]);
    let result = curl.arg(base).output().map_err(|err| err.to_string())?;
    if result.status.success() { Ok(()) }
    else { Err(String::from_utf8_lossy(&result.stderr).trim().to_owned()) }
}

fn validate_ftp_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name == "." || name == ".."
        || name.chars().any(|ch| ch == '/' || ch == '\\' || ch.is_control())
    {
        return Err("Use a name inside the selected remote folder".into());
    }
    Ok(())
}

/// Deletes a remote FTP/FTPS/SFTP file.
pub fn delete_ftp_file(
    settings: &UploaderSettings,
    remote_dir: &str,
    file_name: &str,
) -> Result<(), String> {
    validate_ftp_name(file_name)?;
    if settings.ftp_protocol == FtpProtocol::Sftp {
        let path = sftp::remote_path(remote_dir, file_name);
        return sftp::connect(settings)?.unlink(Path::new(&path)).map_err(|err| err.to_string());
    }
    let (base, userpass) = build_ftp_base_url(settings, remote_dir)?;
    let quote_cmd = format!("+DELE {file_name}");
    let out = ftp_command(settings)
        .args(["-sS", "--max-time", "30", "--user", &userpass, "-Q", &quote_cmd, &base])
        .output()
        .map_err(|err| format!("Failed to invoke curl.exe: {err}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(())
}
