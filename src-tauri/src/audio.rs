use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use hound::{SampleFormat as WavSampleFormat, WavSpec, WavWriter};
use serde::Serialize;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const TARGET_SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Clone, Serialize)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioDevicesList {
    pub inputs: Vec<AudioDeviceInfo>,
    pub outputs: Vec<AudioDeviceInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecordingStatus {
    pub is_recording: bool,
    pub meeting_id: Option<String>,
    pub elapsed_sec: u64,
    pub mic_level: f32,
    pub sys_level: f32,
    pub mic_active: bool,
    pub sys_active: bool,
}

pub struct RecordingResult {
    pub meeting_id: String,
    pub duration_sec: u64,
}

struct ActiveSession {
    meeting_id: String,
    started_at: Instant,
    mic_path: Option<PathBuf>,
    sys_path: Option<PathBuf>,
    mic_writer: Option<Arc<Mutex<Option<WavWriter<BufWriter<File>>>>>>,
    sys_writer: Option<Arc<Mutex<Option<WavWriter<BufWriter<File>>>>>>,
    _mic_stream: Option<Stream>,
    _sys_stream: Option<Stream>,
    stop_flag: Arc<AtomicBool>,
    mic_level_bits: Arc<AtomicU32>,
    sys_level_bits: Arc<AtomicU32>,
}

// Streams are owned behind a Mutex and only started/dropped under lock.
unsafe impl Send for ActiveSession {}

pub struct AudioRecorder {
    session: Mutex<Option<ActiveSession>>,
}

impl AudioRecorder {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
        }
    }

    pub fn list_devices() -> Result<AudioDevicesList> {
        let host = cpal::default_host();
        let default_in = host.default_input_device().and_then(|d| d.name().ok());
        let default_out = host.default_output_device().and_then(|d| d.name().ok());

        let mut inputs = Vec::new();
        if let Ok(devs) = host.input_devices() {
            for d in devs {
                if let Ok(name) = d.name() {
                    let is_default = default_in.as_deref() == Some(name.as_str());
                    inputs.push(AudioDeviceInfo { name, is_default });
                }
            }
        }

        let mut outputs = Vec::new();
        if let Ok(devs) = host.output_devices() {
            for d in devs {
                if let Ok(name) = d.name() {
                    let is_default = default_out.as_deref() == Some(name.as_str());
                    outputs.push(AudioDeviceInfo { name, is_default });
                }
            }
        }

        Ok(AudioDevicesList { inputs, outputs })
    }

    pub fn status(&self) -> RecordingStatus {
        let guard = self.session.lock().unwrap();
        if let Some(s) = guard.as_ref() {
            RecordingStatus {
                is_recording: true,
                meeting_id: Some(s.meeting_id.clone()),
                elapsed_sec: s.started_at.elapsed().as_secs(),
                mic_level: f32::from_bits(s.mic_level_bits.load(Ordering::Relaxed)),
                sys_level: f32::from_bits(s.sys_level_bits.load(Ordering::Relaxed)),
                mic_active: s.mic_path.is_some(),
                sys_active: s.sys_path.is_some(),
            }
        } else {
            RecordingStatus {
                is_recording: false,
                meeting_id: None,
                elapsed_sec: 0,
                mic_level: 0.0,
                sys_level: 0.0,
                mic_active: false,
                sys_active: false,
            }
        }
    }

    pub fn start(
        &self,
        meeting_id: String,
        meeting_dir: &Path,
        record_mic: bool,
        record_sys: bool,
        preferred_mic: Option<&str>,
        preferred_out: Option<&str>,
    ) -> Result<()> {
        let mut guard = self.session.lock().unwrap();
        if guard.is_some() {
            return Err(anyhow!("Запись уже идёт"));
        }
        if !record_mic && !record_sys {
            return Err(anyhow!("Включите хотя бы один источник звука (микрофон или системный звук)"));
        }

        std::fs::create_dir_all(meeting_dir)?;

        let host = cpal::default_host();
        let stop_flag = Arc::new(AtomicBool::new(false));
        let mic_level_bits = Arc::new(AtomicU32::new(0));
        let sys_level_bits = Arc::new(AtomicU32::new(0));

        let mut mic_path = None;
        let mut mic_writer = None;
        let mut mic_stream = None;

        if record_mic {
            let device = find_input_device(&host, preferred_mic)
                .ok_or_else(|| anyhow!("Микрофон не найден. Проверьте подключение или настройки Windows."))?;
            let supported = device
                .default_input_config()
                .map_err(|e| anyhow!("Не удалось получить формат микрофона: {e}"))?;
            let path = meeting_dir.join("mic.wav");
            let writer = Arc::new(Mutex::new(Some(create_16k_wav(&path)?)));
            let stream = build_capture_stream(
                &device,
                supported.sample_format(),
                supported.config(),
                writer.clone(),
                stop_flag.clone(),
                mic_level_bits.clone(),
            )?;
            stream.play()?;
            mic_path = Some(path);
            mic_writer = Some(writer);
            mic_stream = Some(stream);
        }

        let mut sys_path = None;
        let mut sys_writer = None;
        let mut sys_stream = None;

        if record_sys {
            let device = find_output_device(&host, preferred_out)
                .ok_or_else(|| anyhow!("Устройство вывода звука не найдено."))?;
            let supported = device
                .default_output_config()
                .map_err(|e| anyhow!("Не удалось получить формат системного звука: {e}"))?;
            let path = meeting_dir.join("sys.wav");
            let writer = Arc::new(Mutex::new(Some(create_16k_wav(&path)?)));
            // On Windows WASAPI, calling build_input_stream on an output device automatically
            // opens it in AUDCLNT_STREAMFLAGS_LOOPBACK mode.
            let stream = build_capture_stream(
                &device,
                supported.sample_format(),
                supported.config(),
                writer.clone(),
                stop_flag.clone(),
                sys_level_bits.clone(),
            )?;
            stream.play()?;
            sys_path = Some(path);
            sys_writer = Some(writer);
            sys_stream = Some(stream);
        }

        *guard = Some(ActiveSession {
            meeting_id,
            started_at: Instant::now(),
            mic_path,
            sys_path,
            mic_writer,
            sys_writer,
            _mic_stream: mic_stream,
            _sys_stream: sys_stream,
            stop_flag,
            mic_level_bits,
            sys_level_bits,
        });

        Ok(())
    }

    pub fn stop(&self) -> Result<RecordingResult> {
        let mut guard = self.session.lock().unwrap();
        let session = guard
            .take()
            .ok_or_else(|| anyhow!("Запись не активна"))?;

        session.stop_flag.store(true, Ordering::SeqCst);
        let duration_sec = session.started_at.elapsed().as_secs();

        // Drop audio streams first so callbacks finish cleanly
        drop(session._mic_stream);
        drop(session._sys_stream);

        if let Some(w) = session.mic_writer {
            if let Ok(mut wguard) = w.lock() {
                if let Some(writer) = wguard.take() {
                    let _ = writer.finalize();
                }
            }
        }
        if let Some(w) = session.sys_writer {
            if let Ok(mut wguard) = w.lock() {
                if let Some(writer) = wguard.take() {
                    let _ = writer.finalize();
                }
            }
        }

        Ok(RecordingResult {
            meeting_id: session.meeting_id,
            duration_sec,
        })
    }
}

fn find_input_device(host: &cpal::Host, preferred: Option<&str>) -> Option<cpal::Device> {
    if let Some(name) = preferred {
        if !name.is_empty() {
            if let Ok(devs) = host.input_devices() {
                for d in devs {
                    if d.name().ok().as_deref() == Some(name) {
                        return Some(d);
                    }
                }
            }
        }
    }
    host.default_input_device()
}

fn find_output_device(host: &cpal::Host, preferred: Option<&str>) -> Option<cpal::Device> {
    if let Some(name) = preferred {
        if !name.is_empty() {
            if let Ok(devs) = host.output_devices() {
                for d in devs {
                    if d.name().ok().as_deref() == Some(name) {
                        return Some(d);
                    }
                }
            }
        }
    }
    host.default_output_device()
}

fn create_16k_wav(path: &Path) -> Result<WavWriter<BufWriter<File>>> {
    let spec = WavSpec {
        channels: 1,
        sample_rate: TARGET_SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: WavSampleFormat::Int,
    };
    Ok(WavWriter::create(path, spec)?)
}

/// Simple stateful linear resampler from arbitrary channel count & sample rate to 16kHz mono i16.
struct MonoResampler {
    channels: usize,
    step: f64,
    phase: f64,
    prev_sample: f32,
}

impl MonoResampler {
    fn new(channels: usize, in_rate: u32) -> Self {
        Self {
            channels: channels.max(1),
            step: (in_rate as f64) / (TARGET_SAMPLE_RATE as f64),
            phase: 0.0,
            prev_sample: 0.0,
        }
    }

    fn process_f32(&mut self, interleaved: &[f32], out: &mut Vec<i16>) -> f32 {
        let frames = interleaved.len() / self.channels;
        if frames == 0 {
            return 0.0;
        }
        let mut mono = Vec::with_capacity(frames);
        let mut sum_sq = 0.0f32;
        for f in 0..frames {
            let mut acc = 0.0f32;
            let base = f * self.channels;
            for c in 0..self.channels {
                acc += interleaved[base + c];
            }
            let s = acc / (self.channels as f32);
            sum_sq += s * s;
            mono.push(s);
        }

        while self.phase < (frames as f64) {
            let idx = self.phase.floor() as isize;
            let frac = (self.phase - (idx as f64)) as f32;
            let s0 = if idx < 0 {
                self.prev_sample
            } else {
                mono[idx as usize]
            };
            let s1 = if (idx + 1) as usize >= frames {
                mono[frames - 1]
            } else if idx + 1 < 0 {
                self.prev_sample
            } else {
                mono[(idx + 1) as usize]
            };
            let sample = (s0 + (s1 - s0) * frac).clamp(-1.0, 1.0);
            out.push((sample * 32767.0) as i16);
            self.phase += self.step;
        }

        self.phase -= frames as f64;
        self.prev_sample = mono[frames - 1];
        (sum_sq / (frames as f32)).sqrt().min(1.0)
    }
}

fn build_capture_stream(
    device: &cpal::Device,
    sample_format: SampleFormat,
    config: StreamConfig,
    writer: Arc<Mutex<Option<WavWriter<BufWriter<File>>>>>,
    stop_flag: Arc<AtomicBool>,
    level_bits: Arc<AtomicU32>,
) -> Result<Stream> {
    let channels = config.channels as usize;
    let sample_rate = config.sample_rate.0;
    let err_fn = |err| {
        eprintln!("Audio stream error: {err}");
    };

    match sample_format {
        SampleFormat::F32 => {
            let mut resampler = MonoResampler::new(channels, sample_rate);
            let mut buf = Vec::with_capacity(2048);
            Ok(device.build_input_stream(
                &config,
                move |data: &[f32], _| {
                    if stop_flag.load(Ordering::Relaxed) {
                        return;
                    }
                    buf.clear();
                    let rms = resampler.process_f32(data, &mut buf);
                    level_bits.store(rms.to_bits(), Ordering::Relaxed);
                    if let Ok(mut guard) = writer.lock() {
                        if let Some(w) = guard.as_mut() {
                            for &s in &buf {
                                let _ = w.write_sample(s);
                            }
                        }
                    }
                },
                err_fn,
                None,
            )?)
        }
        SampleFormat::I16 => {
            let mut resampler = MonoResampler::new(channels, sample_rate);
            let mut f32_in = Vec::with_capacity(4096);
            let mut buf = Vec::with_capacity(2048);
            Ok(device.build_input_stream(
                &config,
                move |data: &[i16], _| {
                    if stop_flag.load(Ordering::Relaxed) {
                        return;
                    }
                    f32_in.clear();
                    f32_in.extend(data.iter().map(|&s| (s as f32) / 32768.0));
                    buf.clear();
                    let rms = resampler.process_f32(&f32_in, &mut buf);
                    level_bits.store(rms.to_bits(), Ordering::Relaxed);
                    if let Ok(mut guard) = writer.lock() {
                        if let Some(w) = guard.as_mut() {
                            for &s in &buf {
                                let _ = w.write_sample(s);
                            }
                        }
                    }
                },
                err_fn,
                None,
            )?)
        }
        SampleFormat::U16 => {
            let mut resampler = MonoResampler::new(channels, sample_rate);
            let mut f32_in = Vec::with_capacity(4096);
            let mut buf = Vec::with_capacity(2048);
            Ok(device.build_input_stream(
                &config,
                move |data: &[u16], _| {
                    if stop_flag.load(Ordering::Relaxed) {
                        return;
                    }
                    f32_in.clear();
                    f32_in.extend(data.iter().map(|&s| ((s as f32) - 32768.0) / 32768.0));
                    buf.clear();
                    let rms = resampler.process_f32(&f32_in, &mut buf);
                    level_bits.store(rms.to_bits(), Ordering::Relaxed);
                    if let Ok(mut guard) = writer.lock() {
                        if let Some(w) = guard.as_mut() {
                            for &s in &buf {
                                let _ = w.write_sample(s);
                            }
                        }
                    }
                },
                err_fn,
                None,
            )?)
        }
        other => Err(anyhow!("Неподдерживаемый формат аудио: {other:?}")),
    }
}
