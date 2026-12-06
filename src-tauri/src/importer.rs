use anyhow::{anyhow, Result};
use hound::{SampleFormat as WavSampleFormat, WavSpec, WavWriter};
use std::fs::File;
use std::path::Path;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

const TARGET_RATE: u32 = 16_000;

/// Converts an audio/video file to 16kHz mono 16-bit PCM WAV using Symphonia
/// (with ffmpeg fallback for unsupported codecs like Opus/WebM).
/// Returns duration in seconds.
pub fn convert_to_16k_wav(input_path: &Path, output_wav: &Path) -> Result<u64> {
    match decode_with_symphonia(input_path, output_wav) {
        Ok(dur) => Ok(dur),
        Err(sym_err) => {
            if let Ok(dur) = decode_with_ffmpeg(input_path, output_wav) {
                return Ok(dur);
            }
            Err(anyhow!(
                "Не удалось декодировать файл ({sym_err}). Поддерживаются WAV, MP3, M4A, MP4 (AAC), OGG (Vorbis), FLAC. Для WebM/Opus/MKV установите ffmpeg в PATH."
            ))
        }
    }
}

fn decode_with_symphonia(input_path: &Path, output_wav: &Path) -> Result<u64> {
    let file = File::open(input_path)?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(ext) = input_path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }

    let probed = symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;

    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| anyhow!("В файле не найдена аудиодорожка"))?;

    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())?;

    let spec = WavSpec {
        channels: 1,
        sample_rate: TARGET_RATE,
        bits_per_sample: 16,
        sample_format: WavSampleFormat::Int,
    };
    let mut writer = WavWriter::create(output_wav, spec)?;

    let mut phase: f64 = 0.0;
    let mut prev_sample: f32 = 0.0;
    let mut total_out_samples: u64 = 0;

    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymphoniaError::IoError(ref e))
                if e.kind() == std::io::ErrorKind::UnexpectedEof =>
            {
                break;
            }
            Err(SymphoniaError::ResetRequired) => break,
            Err(e) => return Err(e.into()),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(SymphoniaError::IoError(_)) => break,
            Err(e) => return Err(e.into()),
        };

        let spec_in = *decoded.spec();
        let channels = spec_in.channels.count().max(1);
        let in_rate = spec_in.rate.max(1);
        let step = (in_rate as f64) / (TARGET_RATE as f64);

        let mut sample_buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec_in);
        sample_buf.copy_interleaved_ref(decoded);
        let samples = sample_buf.samples();
        let frames = samples.len() / channels;
        if frames == 0 {
            continue;
        }

        let mut mono = Vec::with_capacity(frames);
        for f in 0..frames {
            let mut acc = 0.0f32;
            let base = f * channels;
            for c in 0..channels {
                acc += samples[base + c];
            }
            mono.push(acc / (channels as f32));
        }

        while phase < (frames as f64) {
            let idx = phase.floor() as isize;
            let frac = (phase - (idx as f64)) as f32;
            let s0 = if idx < 0 {
                prev_sample
            } else {
                mono[idx as usize]
            };
            let s1 = if (idx + 1) as usize >= frames {
                mono[frames - 1]
            } else if idx + 1 < 0 {
                prev_sample
            } else {
                mono[(idx + 1) as usize]
            };
            let s = (s0 + (s1 - s0) * frac).clamp(-1.0, 1.0);
            writer.write_sample((s * 32767.0) as i16)?;
            total_out_samples += 1;
            phase += step;
        }

        phase -= frames as f64;
        prev_sample = mono[frames - 1];
    }

    writer.finalize()?;
    if total_out_samples == 0 {
        return Err(anyhow!("Аудиодорожка пуста"));
    }

    Ok(total_out_samples / (TARGET_RATE as u64))
}

fn decode_with_ffmpeg(input_path: &Path, output_wav: &Path) -> Result<u64> {
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.arg("-y")
        .arg("-i")
        .arg(input_path)
        .arg("-ar")
        .arg("16000")
        .arg("-ac")
        .arg("1")
        .arg("-c:a")
        .arg("pcm_s16le")
        .arg(output_wav);

    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let out = cmd.output()?;
    if !out.status.success() {
        return Err(anyhow!("ffmpeg error"));
    }

    let reader = hound::WavReader::open(output_wav)?;
    let dur = (reader.len() as u64) / (TARGET_RATE as u64);
    Ok(dur)
}
