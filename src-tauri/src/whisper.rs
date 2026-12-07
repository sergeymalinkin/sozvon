use crate::storage::{bin_dir, models_dir, TranscriptSegment};
use anyhow::{anyhow, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[derive(Debug, Clone, Serialize)]
pub struct ModelInfo {
    pub id: String,
    pub label: String,
    pub size_hint: String,
    pub description: String,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct WhisperRuntimeStatus {
    pub binary_installed: bool,
    pub binary_path: String,
    pub models: Vec<ModelInfo>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DownloadProgress {
    pub kind: String, // "binary" | "model"
    pub target: String,
    pub downloaded: u64,
    pub total: u64,
    pub percent: u8,
    pub message: String,
}

pub fn model_catalog() -> Vec<(&'static str, &'static str, &'static str, &'static str, &'static str)> {
    vec![
        (
            "small",
            "Small (быстрая)",
            "~488 МБ",
            "Оптимальна для обычных ноутбуков без видеокарты. Хороший русский.",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.bin",
        ),
        (
            "large-v3-turbo-q5_0",
            "Large v3 Turbo Q5 (рекомендуем)",
            "~574 МБ",
            "Высокая точность русского и терминов при компактном размере.",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin",
        ),
        (
            "large-v3-turbo",
            "Large v3 Turbo (максимум)",
            "~1.62 ГБ",
            "Максимальное качество расшифровки, требует больше оперативной памяти.",
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin",
        ),
    ]
}

pub fn whisper_cli_path() -> PathBuf {
    #[cfg(windows)]
    {
        bin_dir().join("whisper-cli.exe")
    }
    #[cfg(not(windows))]
    {
        bin_dir().join("whisper-cli")
    }
}

pub fn model_file_path(model_id: &str) -> PathBuf {
    models_dir().join(format!("ggml-{model_id}.bin"))
}

pub fn runtime_status() -> WhisperRuntimeStatus {
    let cli = whisper_cli_path();
    let models = model_catalog()
        .into_iter()
        .map(|(id, label, size_hint, description, _url)| {
            let p = model_file_path(id);
            let installed = p.exists() && fs::metadata(&p).map(|m| m.len() > 10_000_000).unwrap_or(false);
            ModelInfo {
                id: id.to_string(),
                label: label.to_string(),
                size_hint: size_hint.to_string(),
                description: description.to_string(),
                installed,
            }
        })
        .collect();

    WhisperRuntimeStatus {
        binary_installed: cli.exists(),
        binary_path: cli.to_string_lossy().to_string(),
        models,
    }
}

#[derive(Deserialize)]
struct GhRelease {
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

pub async fn download_whisper_binary(app: &AppHandle) -> Result<()> {
    let client = reqwest::Client::builder()
        .user_agent("Sozvon-App/0.1 (https://malinkin.pro)")
        .build()?;

    let _ = app.emit(
        "download-progress",
        DownloadProgress {
            kind: "binary".into(),
            target: "whisper-cli".into(),
            downloaded: 0,
            total: 0,
            percent: 0,
            message: "Ищу последнюю сборку whisper.cpp для Windows…".into(),
        },
    );

    let fallback_url =
        "https://github.com/ggml-org/whisper.cpp/releases/download/b5907/whisper-bin-x64.zip"
            .to_string();

    let download_url = match client
        .get("https://api.github.com/repos/ggml-org/whisper.cpp/releases?per_page=15")
        .send()
        .await
    {
        Ok(resp) if resp.status().is_success() => {
            let rels: Vec<GhRelease> = resp.json().await.unwrap_or_default();
            rels.into_iter()
                .flat_map(|r| r.assets.into_iter())
                .find(|a| a.name.eq_ignore_ascii_case("whisper-bin-x64.zip"))
                .map(|a| a.browser_download_url)
                .unwrap_or(fallback_url)
        }
        _ => fallback_url,
    };

    let tmp_zip = bin_dir().join("whisper-bin-x64.zip.part");
    download_file_with_progress(
        &client,
        &download_url,
        &tmp_zip,
        app,
        "binary",
        "whisper-cli",
        "Скачиваю движок whisper.cpp…",
    )
    .await?;

    let _ = app.emit(
        "download-progress",
        DownloadProgress {
            kind: "binary".into(),
            target: "whisper-cli".into(),
            downloaded: 100,
            total: 100,
            percent: 100,
            message: "Распаковываю whisper-cli.exe…".into(),
        },
    );

    let file = File::open(&tmp_zip)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let out_dir = bin_dir();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_string();
        let file_name = Path::new(&name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        let lower = file_name.to_lowercase();
        if lower.ends_with(".exe") || lower.ends_with(".dll") {
            let dest = out_dir.join(file_name);
            let mut out = File::create(dest)?;
            io::copy(&mut entry, &mut out)?;
        }
    }

    let _ = fs::remove_file(&tmp_zip);

    if !whisper_cli_path().exists() {
        return Err(anyhow!("В архиве whisper.cpp не найден whisper-cli.exe"));
    }

    Ok(())
}

pub async fn download_model(app: &AppHandle, model_id: &str) -> Result<()> {
    let (_id, label, _size, _desc, url) = model_catalog()
        .into_iter()
        .find(|(id, _, _, _, _)| *id == model_id)
        .ok_or_else(|| anyhow!("Неизвестная модель: {model_id}"))?;

    let client = reqwest::Client::builder()
        .user_agent("Sozvon-App/0.1 (https://malinkin.pro)")
        .build()?;

    let final_path = model_file_path(model_id);
    let tmp_path = models_dir().join(format!("ggml-{model_id}.bin.part"));

    download_file_with_progress(
        &client,
        url,
        &tmp_path,
        app,
        "model",
        model_id,
        &format!("Скачиваю модель {label}…"),
    )
    .await?;

    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&tmp_path, &final_path)?;

    Ok(())
}

async fn download_file_with_progress(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    app: &AppHandle,
    kind: &str,
    target: &str,
    message: &str,
) -> Result<()> {
    let resp = client.get(url).send().await?.error_for_status()?;
    let total = resp.content_length().unwrap_or(0);
    let mut stream = resp.bytes_stream();
    let mut file = File::create(dest)?;
    let mut downloaded: u64 = 0;
    let mut last_percent: u8 = 255;

    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        file.write_all(&chunk)?;
        downloaded += chunk.len() as u64;
        let percent = if total > 0 {
            ((downloaded as f64 / total as f64) * 100.0).min(100.0) as u8
        } else {
            0
        };
        if percent != last_percent {
            last_percent = percent;
            let _ = app.emit(
                "download-progress",
                DownloadProgress {
                    kind: kind.to_string(),
                    target: target.to_string(),
                    downloaded,
                    total,
                    percent,
                    message: message.to_string(),
                },
            );
        }
    }

    file.flush()?;
    Ok(())
}

#[derive(Deserialize)]
struct WhisperJsonOutput {
    transcription: Vec<WhisperJsonItem>,
}

#[derive(Deserialize)]
struct WhisperJsonItem {
    offsets: WhisperOffsets,
    text: String,
}

#[derive(Deserialize)]
struct WhisperOffsets {
    from: u64,
    to: u64,
}

fn wav_has_signal(path: &Path) -> bool {
    let Ok(mut reader) = hound::WavReader::open(path) else {
        return false;
    };
    let mut max_abs: i32 = 0;
    let mut count: usize = 0;
    for s in reader.samples::<i16>().flatten() {
        let a = (s as i32).abs();
        if a > max_abs {
            max_abs = a;
        }
        count += 1;
        // Stop scanning early once clear speech signal is detected
        if max_abs > 350 && count > 8000 {
            return true;
        }
    }
    count > 4000 && max_abs > 250
}

fn is_hallucination(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    let lower = t.to_lowercase();
    let junk = [
        "[музыка]",
        "(музыка)",
        "[тишина]",
        "(тишина)",
        "[аплодисменты]",
        "[смех]",
        "субтитры сделал",
        "субтитры создавал",
        "продолжение следует",
        "редактор субтитров",
        "благодарю за внимание",
        "[blank_audio]",
    ];
    junk.iter().any(|j| lower == *j || lower.starts_with(j))
}

fn run_whisper_on_track(
    cli: &Path,
    model: &Path,
    wav_path: &Path,
    language: &str,
    speaker: &str,
) -> Result<Vec<TranscriptSegment>> {
    if !wav_path.exists() || !wav_has_signal(wav_path) {
        return Ok(Vec::new());
    }

    let out_prefix = wav_path.with_extension("whisper");
    let threads = std::thread::available_parallelism()
        .map(|n| n.get().saturating_sub(1).max(2).min(8))
        .unwrap_or(4);

    let mut cmd = std::process::Command::new(cli);
    cmd.arg("-m")
        .arg(model)
        .arg("-f")
        .arg(wav_path)
        .arg("-l")
        .arg(language)
        .arg("-oj")
        .arg("-of")
        .arg(&out_prefix)
        .arg("-t")
        .arg(threads.to_string())
        .arg("--no-prints");

    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd.output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!("Ошибка whisper-cli ({speaker}): {stderr}"));
    }

    let json_path = PathBuf::from(format!("{}.json", out_prefix.to_string_lossy()));
    let raw = fs::read_to_string(&json_path)
        .map_err(|e| anyhow!("Не найден JSON результат whisper ({speaker}): {e}"))?;
    let parsed: WhisperJsonOutput = serde_json::from_str(&raw)?;
    let _ = fs::remove_file(&json_path);

    let mut segs = Vec::new();
    for item in parsed.transcription {
        let clean = item.text.trim().to_string();
        if is_hallucination(&clean) {
            continue;
        }
        segs.push(TranscriptSegment {
            start_ms: item.offsets.from,
            end_ms: item.offsets.to,
            speaker: speaker.to_string(),
            text: clean,
        });
    }

    Ok(segs)
}

pub fn transcribe_meeting_tracks(
    meeting_dir: &Path,
    model_id: &str,
    language: &str,
) -> Result<Vec<TranscriptSegment>> {
    let cli = whisper_cli_path();
    if !cli.exists() {
        return Err(anyhow!(
            "Движок whisper.cpp не установлен. Нажмите «Установить движок» в настройках."
        ));
    }

    let model = model_file_path(model_id);
    if !model.exists() {
        return Err(anyhow!(
            "Модель «{model_id}» не скачана. Скачайте её в настройках."
        ));
    }

    let mut mic_segments = Vec::new();
    let mic_wav = meeting_dir.join("mic.wav");
    if mic_wav.exists() {
        mic_segments = run_whisper_on_track(&cli, &model, &mic_wav, language, "Я")?;
    }

    let mut sys_segments = Vec::new();
    let sys_wav = meeting_dir.join("sys.wav");
    if sys_wav.exists() {
        sys_segments = run_whisper_on_track(&cli, &model, &sys_wav, language, "Собеседник")?;
    }

    // Filter out acoustic echo: if user plays audio through speakers without headphones,
    // the microphone picks up the system audio slightly distorted/delayed.
    let filtered_mic = filter_echo_segments(mic_segments, &sys_segments);

    let mut all_segments = Vec::new();
    all_segments.extend(filtered_mic);
    all_segments.extend(sys_segments);

    let imported_wav = meeting_dir.join("imported.wav");
    if imported_wav.exists() {
        let mut imp_segs = run_whisper_on_track(&cli, &model, &imported_wav, language, "Запись")?;
        all_segments.append(&mut imp_segs);
    }

    all_segments.sort_by_key(|s| (s.start_ms, s.end_ms));

    // Merge consecutive short segments from the same speaker within 2.5 seconds
    let mut merged: Vec<TranscriptSegment> = Vec::new();
    for seg in all_segments {
        if let Some(last) = merged.last_mut() {
            if last.speaker == seg.speaker && seg.start_ms.saturating_sub(last.end_ms) <= 2500 {
                last.end_ms = last.end_ms.max(seg.end_ms);
                last.text.push(' ');
                last.text.push_str(&seg.text);
                continue;
            }
        }
        merged.push(seg);
    }

    Ok(merged)
}

fn normalize_for_echo(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn char_trigrams(s: &str) -> std::collections::HashSet<String> {
    let chars: Vec<char> = s.chars().collect();
    let mut set = std::collections::HashSet::new();
    if chars.len() < 3 {
        if !chars.is_empty() {
            set.insert(s.to_string());
        }
        return set;
    }
    for w in chars.windows(3) {
        set.insert(w.iter().collect());
    }
    set
}

fn echo_overlap_ratio(mic_norm: &str, sys_norm: &str) -> f32 {
    if mic_norm.is_empty() || sys_norm.is_empty() {
        return 0.0;
    }
    let mic_tri = char_trigrams(mic_norm);
    if mic_tri.is_empty() {
        return 0.0;
    }
    let sys_tri = char_trigrams(sys_norm);
    let hits = mic_tri.iter().filter(|t| sys_tri.contains(*t)).count();
    (hits as f32) / (mic_tri.len() as f32)
}

fn filter_echo_segments(
    mic_segments: Vec<TranscriptSegment>,
    sys_segments: &[TranscriptSegment],
) -> Vec<TranscriptSegment> {
    if sys_segments.is_empty() {
        return mic_segments;
    }

    const WINDOW_MS: u64 = 6_000;
    let mut kept = Vec::with_capacity(mic_segments.len());

    for mic in mic_segments {
        let mic_norm = normalize_for_echo(&mic.text);
        if mic_norm.is_empty() {
            continue;
        }

        // Gather all system-track text within +/- 6 seconds of this mic segment
        let mut nearby_sys = String::new();
        for sys in sys_segments {
            let overlaps = sys.end_ms + WINDOW_MS >= mic.start_ms
                && mic.end_ms + WINDOW_MS >= sys.start_ms;
            if overlaps {
                if !nearby_sys.is_empty() {
                    nearby_sys.push(' ');
                }
                nearby_sys.push_str(&sys.text);
            }
        }

        let sys_norm = normalize_for_echo(&nearby_sys);
        let ratio = echo_overlap_ratio(&mic_norm, &sys_norm);

        // If >= 42% of character trigrams in the mic phrase appear in nearby system audio,
        // it is acoustic bleed from speakers into the microphone.
        if ratio >= 0.42 {
            continue;
        }
        kept.push(mic);
    }

    kept
}
