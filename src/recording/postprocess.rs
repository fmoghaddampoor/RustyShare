use crate::audio::{ensure_com_initialized, AUDIO_BITS_PER_SAMPLE, AUDIO_CHANNELS, AUDIO_SAMPLE_RATE};
use crate::config::{VideoCodec, VideoContainer};
use crate::editor::draw_text_onto_rgba;
use crate::recording::gif_recorder::encode_rgba_frames_to_gif;
use crate::recording::video_mp4::Mp4SinkWriter;
use image::{imageops, imageops::FilterType, DynamicImage, ImageBuffer, Rgba, RgbaImage};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::core::{GUID, HSTRING, PROPVARIANT};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaBuffer, IMFSample, IMFSourceReader, MFAudioFormat_Float,
    MFAudioFormat_PCM, MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL,
    MFMediaType_Audio, MFMediaType_Video, MFShutdown, MFStartup, MFVideoFormat_RGB32,
    MFSTARTUP_FULL, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_PD_DURATION, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READER_ANY_STREAM,
    MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_VERSION,
};

const HNS_PER_SEC: f64 = 10_000_000.0;

/// Metadata describing a completed trimmed MP4 or exported animated GIF.
#[derive(Debug, Clone)]
pub struct PostProcessResult {
    pub file_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub duration_secs: f64,
}

#[derive(Clone, Copy)]
struct AudioFmt {
    channels: u32,
    is_float: bool,
}

/// Trims an MP4 video/audio file between `[start_secs, end_secs]` and writes a new MP4 file.
pub fn trim_mp4_clip(
    input_path: &Path,
    output_path: &Path,
    start_secs: f64,
    end_secs: f64,
) -> Result<PostProcessResult, String> {
    if !input_path.exists() {
        return Err(format!("Source video does not exist: {}", input_path.display()));
    }
    let start = start_secs.max(0.0);
    let end = end_secs.max(start + 0.1);
    ensure_com_initialized()?;
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("MFStartup failed: {e}"))?;
    }
    let res = unsafe { trim_mp4_inner(input_path, output_path, start, end) };
    unsafe {
        let _ = MFShutdown();
    }
    res
}

/// Converts a slice `[start_secs, end_secs]` of an MP4 video into an animated GIF file.
pub fn convert_mp4_to_gif(
    input_path: &Path,
    output_path: &Path,
    start_secs: f64,
    end_secs: f64,
    target_fps: u32,
    scale: f32,
) -> Result<PostProcessResult, String> {
    if !input_path.exists() {
        return Err(format!("Source video does not exist: {}", input_path.display()));
    }
    let start = start_secs.max(0.0);
    let end = end_secs.max(start + 0.1);
    let fps = target_fps.clamp(4, 24);
    let sc = scale.clamp(0.25, 1.0);
    ensure_com_initialized()?;
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("MFStartup failed: {e}"))?;
    }
    let res = unsafe { convert_mp4_to_gif_inner(input_path, output_path, start, end, fps, sc) };
    unsafe {
        let _ = MFShutdown();
    }
    res
}

unsafe fn open_mp4_reader(path: &Path) -> Result<(IMFSourceReader, u32, Option<u32>), String> {
    let mut attrs: Option<IMFAttributes> = None;
    MFCreateAttributes(&mut attrs, 1).map_err(|e| format!("MFCreateAttributes failed: {e}"))?;
    let attrs = attrs.ok_or_else(|| "Reader attributes missing".to_string())?;
    let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
    let wide = HSTRING::from(path.as_os_str());
    let reader = MFCreateSourceReaderFromURL(&wide, Some(&attrs))
        .map_err(|e| format!("Failed to open source video: {e}"))?;

    let video_in = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType: {e}"))?;
    let _ = video_in.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video);
    let _ = video_in.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32);
    reader
        .SetCurrentMediaType(
            MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
            None,
            &video_in,
        )
        .map_err(|e| format!("SetCurrentMediaType(RGB32) failed: {e}"))?;

    let audio_in = MFCreateMediaType().map_err(|e| format!("MFCreateMediaType(PCM): {e}"))?;
    let _ = audio_in.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio);
    let _ = audio_in.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM);
    let _ = audio_in.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, AUDIO_BITS_PER_SAMPLE as u32);
    let _ = audio_in.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, AUDIO_SAMPLE_RATE);
    let _ = audio_in.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, AUDIO_CHANNELS as u32);
    let has_audio = reader
        .SetCurrentMediaType(
            MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32,
            None,
            &audio_in,
        )
        .is_ok();

    let v_idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    let a_idx = if has_audio {
        Some(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32)
    } else {
        None
    };
    Ok((reader, v_idx, a_idx))
}

unsafe fn query_reader_video(reader: &IMFSourceReader, v_idx: u32) -> Result<(u32, u32, usize, bool, u32), String> {
    let cur = reader
        .GetCurrentMediaType(v_idx)
        .map_err(|e| format!("GetCurrentMediaType failed: {e}"))?;
    let packed = cur
        .GetUINT64(&MF_MT_FRAME_SIZE)
        .map_err(|e| format!("GetUINT64(FRAME_SIZE) failed: {e}"))?;
    let w = ((packed >> 32) as u32).max(2);
    let h = ((packed & 0xFFFF_FFFF) as u32).max(2);
    let (stride, bottom_up) = cur
        .GetUINT32(&MF_MT_DEFAULT_STRIDE)
        .map(|raw| {
            let signed = raw as i32;
            ((signed.unsigned_abs() as usize).max((w as usize) * 4), signed < 0)
        })
        .unwrap_or(((w as usize) * 4, false));
    let fps = cur
        .GetUINT64(&MF_MT_FRAME_RATE)
        .ok()
        .and_then(|pair| {
            let num = (pair >> 32) as u32;
            let den = (pair & 0xFFFF_FFFF) as u32;
            if den > 0 && num > 0 {
                Some((num / den).clamp(5, 60))
            } else {
                None
            }
        })
        .unwrap_or(30);
    Ok((w, h, stride, bottom_up, fps))
}

unsafe fn query_reader_audio(reader: &IMFSourceReader, a_idx: u32) -> AudioFmt {
    let Ok(cur) = reader.GetCurrentMediaType(a_idx) else {
        return AudioFmt { channels: 2, is_float: false };
    };
    let channels = cur.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2).max(1);
    let is_float = cur
        .GetGUID(&MF_MT_SUBTYPE)
        .is_ok_and(|g| g == MFAudioFormat_Float);
    AudioFmt { channels, is_float }
}

unsafe fn trim_mp4_inner(
    input_path: &Path,
    output_path: &Path,
    start_secs: f64,
    end_secs: f64,
) -> Result<PostProcessResult, String> {
    let (reader, v_idx, a_idx_opt) = open_mp4_reader(input_path)?;
    let (w, h, mut src_stride, mut bottom_up, fps) = query_reader_video(&reader, v_idx)?;
    let even_w = (w / 2) * 2;
    let even_h = (h / 2) * 2;
    let audio_fmt = a_idx_opt.map(|i| query_reader_audio(&reader, i));

    let start_hns = (start_secs * HNS_PER_SEC) as i64;
    let end_hns = (end_secs * HNS_PER_SEC) as i64;
    if start_hns > 0 {
        let prop = PROPVARIANT::from(start_hns);
        let _ = reader.SetCurrentPosition(&GUID::zeroed(), &prop);
    }

    let writer = Mp4SinkWriter::create(
        output_path,
        even_w,
        even_h,
        fps,
        6000,
        a_idx_opt.is_some(),
    )?;

    let frame_dur_hns = (10_000_000i64 / fps as i64).max(100_000);
    let mut video_written = 0u64;
    let mut audio_written = 0u64;
    let mut last_bgra_bu: Vec<u8> = Vec::new();
    let mut first_v_ts: Option<i64> = None;
    let mut first_a_ts: Option<i64> = None;

    loop {
        let mut stream_idx = 0u32;
        let mut flags = 0u32;
        let mut ts_hns = 0i64;
        let mut sample_opt: Option<IMFSample> = None;
        reader
            .ReadSample(
                MF_SOURCE_READER_ANY_STREAM.0 as u32,
                0,
                Some(&mut stream_idx),
                Some(&mut flags),
                Some(&mut ts_hns),
                Some(&mut sample_opt),
            )
            .map_err(|e| format!("ReadSample during trim failed: {e}"))?;

        if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
            if stream_idx == v_idx {
                if let Ok((_, _, s, bu, _)) = query_reader_video(&reader, v_idx) {
                    src_stride = s;
                    bottom_up = bu;
                }
            }
        }
        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
            break;
        }
        if ts_hns > end_hns {
            break;
        }
        let Some(sample) = sample_opt else {
            continue;
        };
        if ts_hns < start_hns {
            continue;
        }

        if stream_idx == v_idx {
            let base = *first_v_ts.get_or_insert(ts_hns);
            let rel_ts = (ts_hns - base).max(0);
            let bgra = sample_to_bottom_up_bgra(&sample, w, h, even_w, even_h, src_stride, bottom_up)?;
            last_bgra_bu = bgra;
            writer.write_video_frame(&last_bgra_bu, rel_ts, frame_dur_hns)?;
            video_written += 1;
        } else if Some(stream_idx) == a_idx_opt {
            if let Some(afmt) = audio_fmt {
                let pcm = sample_to_pcm_i16(&sample, afmt)?;
                if !pcm.is_empty() {
                    let base = *first_a_ts.get_or_insert(ts_hns);
                    let rel_ts = (ts_hns - base).max(0);
                    let dur_hns = ((pcm.len() as f64 / 2.0) / (AUDIO_SAMPLE_RATE as f64) * HNS_PER_SEC)
                        .round()
                        .max(10_000.0) as i64;
                    writer.write_audio_pcm(&pcm, rel_ts, dur_hns)?;
                    audio_written += 1;
                }
            }
        }
    }

    if last_bgra_bu.is_empty() {
        last_bgra_bu = vec![0u8; (even_w * even_h * 4) as usize];
    }
    while video_written < 2 {
        writer.write_video_frame(
            &last_bgra_bu,
            (video_written as i64) * frame_dur_hns,
            frame_dur_hns,
        )?;
        video_written += 1;
    }
    if a_idx_opt.is_some() {
        let silence = vec![0i16; crate::audio::CHUNK_SAMPLES_20MS];
        while audio_written < 4 {
            writer.write_audio_pcm(&silence, (audio_written as i64) * 200_000, 200_000)?;
            audio_written += 1;
        }
    }
    writer.finalize()?;

    Ok(PostProcessResult {
        file_path: output_path.to_path_buf(),
        width: even_w,
        height: even_h,
        duration_secs: (end_secs - start_secs).max(0.1),
    })
}

unsafe fn convert_mp4_to_gif_inner(
    input_path: &Path,
    output_path: &Path,
    start_secs: f64,
    end_secs: f64,
    target_fps: u32,
    scale: f32,
) -> Result<PostProcessResult, String> {
    let (reader, v_idx, _) = open_mp4_reader(input_path)?;
    let (w, h, mut src_stride, mut bottom_up, _) = query_reader_video(&reader, v_idx)?;

    let start_hns = (start_secs * HNS_PER_SEC) as i64;
    let end_hns = (end_secs * HNS_PER_SEC) as i64;
    if start_hns > 0 {
        let prop = PROPVARIANT::from(start_hns);
        let _ = reader.SetCurrentPosition(&GUID::zeroed(), &prop);
    }

    let step_hns = (HNS_PER_SEC / target_fps as f64).round() as i64;
    let delay_cs = ((100.0 / target_fps as f64).round() as u16).max(2);
    let out_w = ((w as f32) * scale).round().max(16.0) as u32;
    let out_h = ((h as f32) * scale).round().max(16.0) as u32;

    let mut next_capture_hns = start_hns;
    let mut frames: Vec<(RgbaImage, u16)> = Vec::new();

    loop {
        let mut flags = 0u32;
        let mut ts_hns = 0i64;
        let mut sample_opt: Option<IMFSample> = None;
        reader
            .ReadSample(
                v_idx,
                0,
                None,
                Some(&mut flags),
                Some(&mut ts_hns),
                Some(&mut sample_opt),
            )
            .map_err(|e| format!("ReadSample during GIF export failed: {e}"))?;

        if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
            if let Ok((_, _, s, bu, _)) = query_reader_video(&reader, v_idx) {
                src_stride = s;
                bottom_up = bu;
            }
        }
        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 || ts_hns > end_hns {
            break;
        }
        let Some(sample) = sample_opt else {
            continue;
        };
        if ts_hns < next_capture_hns {
            continue;
        }
        next_capture_hns = ts_hns + step_hns;

        let rgba = sample_to_rgba(&sample, w, h, src_stride, bottom_up)?;
        let resized = if out_w == w && out_h == h {
            rgba
        } else {
            DynamicImage::ImageRgba8(rgba)
                .resize_exact(out_w, out_h, FilterType::Triangle)
                .to_rgba8()
        };
        frames.push((resized, delay_cs));
    }

    if frames.is_empty() {
        return Err("No video frames found in selected range to convert to GIF".to_string());
    }
    encode_rgba_frames_to_gif(output_path, &frames, 12)?;

    Ok(PostProcessResult {
        file_path: output_path.to_path_buf(),
        width: out_w,
        height: out_h,
        duration_secs: (frames.len() as f64) / (target_fps as f64),
    })
}

unsafe fn sample_to_rgba(
    sample: &IMFSample,
    width: u32,
    height: u32,
    src_stride: usize,
    bottom_up: bool,
) -> Result<RgbaImage, String> {
    let buf: IMFMediaBuffer = sample
        .ConvertToContiguousBuffer()
        .map_err(|e| format!("ConvertToContiguousBuffer failed: {e}"))?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut cur_len: u32 = 0;
    buf.Lock(&mut ptr, None, Some(&mut cur_len))
        .map_err(|e| format!("Buffer Lock failed: {e}"))?;

    let w = width as usize;
    let h = height as usize;
    let dst_stride = w * 4;
    let len = cur_len as usize;
    let row_stride = src_stride.max(dst_stride);
    let mut rgba = vec![0u8; dst_stride * h];
    let buf_h = (len / row_stride.max(1)).max(h);

    if !ptr.is_null() && len >= dst_stride {
        let src = std::slice::from_raw_parts(ptr, len);
        for y in 0..h {
            let src_row = if bottom_up { buf_h - 1 - y } else { y };
            let src_off = src_row * row_stride;
            if src_off + dst_stride > src.len() {
                continue;
            }
            let dst_off = y * dst_stride;
            for x in 0..w {
                let s = src_off + x * 4;
                let d = dst_off + x * 4;
                rgba[d] = src[s + 2];
                rgba[d + 1] = src[s + 1];
                rgba[d + 2] = src[s];
                rgba[d + 3] = 255;
            }
        }
    }
    let _ = buf.Unlock();
    ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, rgba)
        .ok_or_else(|| "Frame decode mismatch".to_string())
}

unsafe fn sample_to_bottom_up_bgra(
    sample: &IMFSample,
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    src_stride: usize,
    bottom_up: bool,
) -> Result<Vec<u8>, String> {
    let buf: IMFMediaBuffer = sample
        .ConvertToContiguousBuffer()
        .map_err(|e| format!("ConvertToContiguousBuffer failed: {e}"))?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut cur_len: u32 = 0;
    buf.Lock(&mut ptr, None, Some(&mut cur_len))
        .map_err(|e| format!("Buffer Lock failed: {e}"))?;

    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let copy_w = dw.min(src_w as usize);
    let copy_h = dh.min(src_h as usize);
    let row_stride = src_stride.max((src_w as usize) * 4);
    let len = cur_len as usize;
    let buf_h = (len / row_stride.max(1)).max(src_h as usize);
    let mut bgra = vec![0u8; dw * dh * 4];

    if !ptr.is_null() && len >= copy_w * 4 {
        let src = std::slice::from_raw_parts(ptr, len);
        for y_top in 0..copy_h {
            let src_row = if bottom_up { buf_h - 1 - y_top } else { y_top };
            let src_off = src_row * row_stride;
            let dst_row = dh - 1 - y_top;
            let dst_off = dst_row * dw * 4;
            if src_off + copy_w * 4 <= src.len() && dst_off + copy_w * 4 <= bgra.len() {
                bgra[dst_off..dst_off + copy_w * 4]
                    .copy_from_slice(&src[src_off..src_off + copy_w * 4]);
            }
        }
    }
    let _ = buf.Unlock();
    Ok(bgra)
}

unsafe fn sample_to_pcm_i16(sample: &IMFSample, fmt: AudioFmt) -> Result<Vec<i16>, String> {
    let buf: IMFMediaBuffer = sample
        .ConvertToContiguousBuffer()
        .map_err(|e| format!("Audio ConvertToContiguousBuffer failed: {e}"))?;
    let mut ptr: *mut u8 = std::ptr::null_mut();
    let mut cur_len: u32 = 0;
    buf.Lock(&mut ptr, None, Some(&mut cur_len))
        .map_err(|e| format!("Audio Lock failed: {e}"))?;
    let mut out = Vec::new();
    if cur_len > 0 && !ptr.is_null() {
        let ch = fmt.channels.max(1) as usize;
        if fmt.is_float {
            let count = (cur_len as usize) / 4;
            let src = std::slice::from_raw_parts(ptr as *const f32, count);
            for frame in src.chunks(ch) {
                let l = (frame[0] * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                let r = (*frame.get(1).unwrap_or(&frame[0]) * 32767.0)
                    .round()
                    .clamp(-32768.0, 32767.0) as i16;
                out.push(l);
                out.push(r);
            }
        } else {
            let count = (cur_len as usize) / 2;
            let src = std::slice::from_raw_parts(ptr as *const i16, count);
            if ch == 2 {
                out.extend_from_slice(src);
            } else {
                for frame in src.chunks(ch) {
                    out.push(frame[0]);
                    out.push(*frame.get(1).unwrap_or(&frame[0]));
                }
            }
        }
    }
    let _ = buf.Unlock();
    Ok(out)
}

/// Generates a ShareX-style timestamped video contact sheet (`cols x rows` thumbnails) as PNG.
pub fn generate_video_contact_sheet(
    input_path: &Path,
    output_path: &Path,
    cols: u32,
    rows: u32,
    thumb_width: u32,
) -> Result<PostProcessResult, String> {
    if !input_path.exists() {
        return Err(format!("Source video does not exist: {}", input_path.display()));
    }
    let cols = cols.clamp(1, 8);
    let rows = rows.clamp(1, 8);
    let thumb_w = thumb_width.clamp(120, 640);
    ensure_com_initialized()?;
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("MFStartup failed: {e}"))?;
    }
    let res = unsafe { generate_contact_sheet_inner(input_path, output_path, cols, rows, thumb_w) };
    unsafe {
        let _ = MFShutdown();
    }
    res
}

unsafe fn query_reader_duration_secs(reader: &IMFSourceReader) -> f64 {
    let Ok(prop) = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION) else {
        return 0.0;
    };
    let hns = i64::try_from(&prop)
        .or_else(|_| u64::try_from(&prop).map(|v| v as i64))
        .unwrap_or(0);
    (hns as f64 / HNS_PER_SEC).max(0.0)
}

unsafe fn generate_contact_sheet_inner(
    input_path: &Path,
    output_path: &Path,
    cols: u32,
    rows: u32,
    thumb_w: u32,
) -> Result<PostProcessResult, String> {
    let (reader, v_idx, _) = open_mp4_reader(input_path)?;
    let (w, h, mut src_stride, mut bottom_up, _) = query_reader_video(&reader, v_idx)?;
    let duration = query_reader_duration_secs(&reader).max(0.5);
    let thumb_h = (((h as f32 / w.max(1) as f32) * thumb_w as f32).round().max(40.0)) as u32;
    let total = (cols * rows) as usize;
    let mut tiles: Vec<(RgbaImage, f64)> = Vec::with_capacity(total);

    for idx in 0..total {
        let frac = (idx as f64 + 0.5) / (total as f64);
        let t_secs = (duration * frac).clamp(0.0, (duration - 0.05).max(0.0));
        let pos_hns = (t_secs * HNS_PER_SEC) as i64;
        let prop = PROPVARIANT::from(pos_hns);
        let _ = reader.SetCurrentPosition(&GUID::zeroed(), &prop);

        let mut captured = None;
        for _ in 0..16 {
            let mut flags = 0u32;
            let mut ts_hns = 0i64;
            let mut sample_opt: Option<IMFSample> = None;
            if reader
                .ReadSample(v_idx, 0, None, Some(&mut flags), Some(&mut ts_hns), Some(&mut sample_opt))
                .is_err()
            {
                break;
            }
            if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 {
                if let Ok((_, _, s, bu, _)) = query_reader_video(&reader, v_idx) {
                    src_stride = s;
                    bottom_up = bu;
                }
            }
            if let Some(sample) = sample_opt {
                if let Ok(rgba) = sample_to_rgba(&sample, w, h, src_stride, bottom_up) {
                    captured = Some((rgba, ts_hns as f64 / HNS_PER_SEC));
                    break;
                }
            }
            if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
                break;
            }
        }
        if let Some((img, ts)) = captured {
            let resized = DynamicImage::ImageRgba8(img)
                .resize_exact(thumb_w, thumb_h, FilterType::Triangle)
                .to_rgba8();
            tiles.push((resized, ts));
        }
    }

    if tiles.is_empty() {
        return Err("Unable to decode frames from video for contact sheet".to_string());
    }
    let gap = 8u32;
    let header_h = 34u32;
    let sheet_w = cols * thumb_w + (cols + 1) * gap;
    let sheet_h = header_h + rows * thumb_h + (rows + 1) * gap;
    let mut sheet = RgbaImage::from_pixel(sheet_w, sheet_h, Rgba([18, 20, 26, 255]));
    let file_label = input_path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let header = format!("{file_label}  ({w}x{h}  {:.1}s)", duration);
    draw_text_onto_rgba(&mut sheet, 12.0, 8.0, &header, [235, 240, 248, 255], 16.0, false);

    for (idx, (mut tile, ts)) in tiles.into_iter().enumerate() {
        let r = (idx as u32) / cols;
        let c = (idx as u32) % cols;
        let mins = (ts.max(0.0) as u64) / 60;
        let secs = (ts.max(0.0) as u64) % 60;
        let badge = format!("{mins:02}:{secs:02}");
        draw_text_onto_rgba(&mut tile, 6.0, 5.0, &badge, [0, 0, 0, 210], 13.0, false);
        draw_text_onto_rgba(&mut tile, 5.0, 4.0, &badge, [255, 255, 255, 255], 13.0, false);
        let dx = (gap + c * (thumb_w + gap)) as i64;
        let dy = (header_h + gap + r * (thumb_h + gap)) as i64;
        imageops::overlay(&mut sheet, &tile, dx, dy);
    }

    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    sheet
        .save(output_path)
        .map_err(|err| format!("Failed to save contact sheet PNG: {err}"))?;

    Ok(PostProcessResult {
        file_path: output_path.to_path_buf(),
        width: sheet_w,
        height: sheet_h,
        duration_secs: duration,
    })
}

/// Converts or re-encodes a video file (optionally scaling width, changing FPS/bitrate, or using custom FFmpeg).
pub fn convert_video_file(
    input_path: &Path,
    output_path: &Path,
    target_width: Option<u32>,
    target_fps: u32,
    bitrate_kbps: u32,
    ffmpeg_path: Option<&str>,
    ffmpeg_extra_args: Option<&str>,
) -> Result<PostProcessResult, String> {
    if !input_path.exists() {
        return Err(format!("Source video does not exist: {}", input_path.display()));
    }
    if let Some(ff) = ffmpeg_path.map(str::trim).filter(|s| !s.is_empty()) {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let mut cmd = Command::new(ff);
        cmd.arg("-y").arg("-i").arg(input_path);
        if let Some(w) = target_width.filter(|&v| v >= 64) {
            cmd.args(["-vf", &format!("scale={w}:-2")]);
        }
        cmd.args(["-r", &target_fps.clamp(5, 60).to_string()]);
        cmd.args(["-b:v", &format!("{}k", bitrate_kbps.clamp(300, 50_000))]);
        if let Some(extra) = ffmpeg_extra_args.map(str::trim).filter(|s| !s.is_empty()) {
            for tok in extra.split_whitespace() {
                cmd.arg(tok);
            }
        }
        cmd.arg(output_path).creation_flags(CREATE_NO_WINDOW);
        let out = cmd
            .output()
            .map_err(|err| format!("Failed to execute FFmpeg '{}': {err}", ff))?;
        if !out.status.success() {
            return Err(format!(
                "FFmpeg failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        return Ok(PostProcessResult {
            file_path: output_path.to_path_buf(),
            width: target_width.unwrap_or(0),
            height: 0,
            duration_secs: 0.0,
        });
    }

    ensure_com_initialized()?;
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("MFStartup failed: {e}"))?;
    }
    let res = unsafe {
        convert_video_mf_inner(input_path, output_path, target_width, target_fps, bitrate_kbps)
    };
    unsafe {
        let _ = MFShutdown();
    }
    res
}

unsafe fn convert_video_mf_inner(
    input_path: &Path,
    output_path: &Path,
    target_width: Option<u32>,
    target_fps: u32,
    bitrate_kbps: u32,
) -> Result<PostProcessResult, String> {
    let (reader, v_idx, a_idx_opt) = open_mp4_reader(input_path)?;
    let (src_w, src_h, mut src_stride, mut bottom_up, _) = query_reader_video(&reader, v_idx)?;
    let duration = query_reader_duration_secs(&reader).max(0.1);
    let audio_fmt = a_idx_opt.map(|i| query_reader_audio(&reader, i));

    let (out_w, out_h) = if let Some(tw) = target_width.filter(|&v| v >= 64 && v != src_w) {
        let ew = ((tw / 2) * 2).max(2);
        let eh = ((((src_h as f32 * (ew as f32 / src_w.max(1) as f32)).round() as u32) / 2) * 2)
            .max(2);
        (ew, eh)
    } else {
        (((src_w / 2) * 2).max(2), ((src_h / 2) * 2).max(2))
    };
    let fps = target_fps.clamp(5, 60);
    let writer = Mp4SinkWriter::create_with_options(
        output_path,
        out_w,
        out_h,
        fps,
        bitrate_kbps,
        a_idx_opt.is_some(),
        VideoContainer::Mp4,
        VideoCodec::H264,
        true,
    )?;

    let frame_dur_hns = (10_000_000i64 / fps as i64).max(100_000);
    let mut video_written = 0u64;
    let mut audio_written = 0u64;
    let mut last_bgra_bu: Vec<u8> = Vec::new();
    let mut first_v_ts: Option<i64> = None;
    let mut first_a_ts: Option<i64> = None;

    loop {
        let mut stream_idx = 0u32;
        let mut flags = 0u32;
        let mut ts_hns = 0i64;
        let mut sample_opt: Option<IMFSample> = None;
        reader
            .ReadSample(
                MF_SOURCE_READER_ANY_STREAM.0 as u32,
                0,
                Some(&mut stream_idx),
                Some(&mut flags),
                Some(&mut ts_hns),
                Some(&mut sample_opt),
            )
            .map_err(|e| format!("ReadSample during convert failed: {e}"))?;
        if (flags & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32)) != 0 && stream_idx == v_idx {
            if let Ok((_, _, s, bu, _)) = query_reader_video(&reader, v_idx) {
                src_stride = s;
                bottom_up = bu;
            }
        }
        if (flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 as u32)) != 0 {
            break;
        }
        let Some(sample) = sample_opt else {
            continue;
        };
        if stream_idx == v_idx {
            let base = *first_v_ts.get_or_insert(ts_hns);
            let rel_ts = (ts_hns - base).max(0);
            let bgra = if out_w == ((src_w / 2) * 2).max(2) && out_h == ((src_h / 2) * 2).max(2) {
                sample_to_bottom_up_bgra(&sample, src_w, src_h, out_w, out_h, src_stride, bottom_up)?
            } else {
                let rgba = sample_to_rgba(&sample, src_w, src_h, src_stride, bottom_up)?;
                let resized = DynamicImage::ImageRgba8(rgba)
                    .resize_exact(out_w, out_h, FilterType::Triangle)
                    .to_rgba8();
                rgba_to_bottom_up_bgra(&resized)
            };
            last_bgra_bu = bgra;
            writer.write_video_frame(&last_bgra_bu, rel_ts, frame_dur_hns)?;
            video_written += 1;
        } else if Some(stream_idx) == a_idx_opt {
            if let Some(afmt) = audio_fmt {
                let pcm = sample_to_pcm_i16(&sample, afmt)?;
                if !pcm.is_empty() {
                    let base = *first_a_ts.get_or_insert(ts_hns);
                    let rel_ts = (ts_hns - base).max(0);
                    let dur_hns = ((pcm.len() as f64 / 2.0) / (AUDIO_SAMPLE_RATE as f64) * HNS_PER_SEC)
                        .round()
                        .max(10_000.0) as i64;
                    writer.write_audio_pcm(&pcm, rel_ts, dur_hns)?;
                    audio_written += 1;
                }
            }
        }
    }

    if last_bgra_bu.is_empty() {
        last_bgra_bu = vec![0u8; (out_w * out_h * 4) as usize];
    }
    while video_written < 2 {
        writer.write_video_frame(&last_bgra_bu, (video_written as i64) * frame_dur_hns, frame_dur_hns)?;
        video_written += 1;
    }
    if a_idx_opt.is_some() {
        let silence = vec![0i16; crate::audio::CHUNK_SAMPLES_20MS];
        while audio_written < 4 {
            writer.write_audio_pcm(&silence, (audio_written as i64) * 200_000, 200_000)?;
            audio_written += 1;
        }
    }
    writer.finalize()?;

    Ok(PostProcessResult {
        file_path: output_path.to_path_buf(),
        width: out_w,
        height: out_h,
        duration_secs: duration,
    })
}

fn rgba_to_bottom_up_bgra(img: &RgbaImage) -> Vec<u8> {
    let w = img.width() as usize;
    let h = img.height() as usize;
    let stride = w * 4;
    let mut bgra = vec![0u8; stride * h];
    let raw = img.as_raw();
    for y in 0..h {
        let src_row = y * stride;
        let dst_row = (h - 1 - y) * stride;
        for x in 0..w {
            let s = src_row + x * 4;
            let d = dst_row + x * 4;
            bgra[d] = raw[s + 2];
            bgra[d + 1] = raw[s + 1];
            bgra[d + 2] = raw[s];
            bgra[d + 3] = 255;
        }
    }
    bgra
}

/// Edits a video clip with trim range, playback speed multiplier (`0.25..=4.0`), mute, or replacement audio track.
/// Uses FFmpeg when available and falls back to clean Media Foundation trim when FFmpeg is absent.
#[allow(clippy::too_many_arguments)]
pub fn edit_video_advanced(
    source: &Path,
    dest: &Path,
    start_secs: f64,
    end_secs: f64,
    speed_factor: f32,
    mute_audio: bool,
    replace_audio: Option<&Path>,
    custom_ffmpeg: &str,
) -> Result<PostProcessResult, String> {
    if !source.exists() {
        return Err(format!("Source video does not exist: {}", source.display()));
    }
    if let Some(ff) = crate::recording::video_mp4::resolve_ffmpeg_exe(custom_ffmpeg) {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let mut cmd = Command::new(&ff);
        cmd.arg("-y");
        if start_secs > 0.01 {
            cmd.args(["-ss", &format!("{:.3}", start_secs.max(0.0))]);
        }
        if end_secs > start_secs + 0.05 {
            cmd.args(["-to", &format!("{:.3}", end_secs)]);
        }
        cmd.arg("-i").arg(source);
        if let Some(audio) = replace_audio {
            if audio.is_file() {
                cmd.arg("-i").arg(audio);
                cmd.args(["-map", "0:v:0", "-map", "1:a:0", "-shortest"]);
            }
        }
        let spd = speed_factor.clamp(0.25, 4.0);
        if (spd - 1.0).abs() > 0.01 {
            cmd.args(["-vf", &format!("setpts=PTS/{spd:.3}")]);
            if !mute_audio && replace_audio.is_none() {
                let mut atempo = spd;
                let mut filters = Vec::new();
                while atempo > 2.0 {
                    filters.push("atempo=2.0".to_string());
                    atempo *= 0.5;
                }
                while atempo < 0.5 {
                    filters.push("atempo=0.5".to_string());
                    atempo *= 2.0;
                }
                filters.push(format!("atempo={atempo:.3}"));
                cmd.args(["-af", &filters.join(",")]);
            }
        }
        if mute_audio {
            cmd.arg("-an");
        }
        if let Some(parent) = dest.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        cmd.arg(dest).creation_flags(CREATE_NO_WINDOW);
        let out = cmd
            .output()
            .map_err(|err| format!("Failed to execute FFmpeg '{}': {err}", ff))?;
        if !out.status.success() {
            return Err(format!(
                "FFmpeg video edit failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        return Ok(PostProcessResult {
            file_path: dest.to_path_buf(),
            width: 0,
            height: 0,
            duration_secs: (end_secs - start_secs).max(0.0) / (spd as f64),
        });
    }
    trim_mp4_clip(source, dest, start_secs, end_secs)
}