mod audio;
mod connectors;
mod importer;
mod llm;
mod mcp;
mod storage;
mod whisper;

pub use mcp::run_mcp_stdio;

use audio::{AudioDevicesList, AudioRecorder, RecordingStatus};
use storage::{
    app_data_dir, create_new_meeting, default_prompts, delete_meeting,
    format_transcript_with_options, list_meetings, load_meeting, load_settings, meeting_dir,
    save_meeting, save_settings, AppSettings, Meeting, PromptTemplate,
};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use uuid::Uuid;
use whisper::WhisperRuntimeStatus;

struct AppState {
    recorder: AudioRecorder,
}

#[tauri::command]
fn get_settings() -> AppSettings {
    let mut s = load_settings();
    if s.prompts.is_empty() {
        s.prompts = default_prompts();
    }
    s
}

#[tauri::command]
fn update_settings(settings: AppSettings) -> Result<AppSettings, String> {
    save_settings(&settings).map_err(|e| e.to_string())?;
    Ok(settings)
}

#[tauri::command]
fn save_prompts(prompts: Vec<PromptTemplate>) -> Result<Vec<PromptTemplate>, String> {
    let mut s = load_settings();
    s.prompts = if prompts.is_empty() {
        default_prompts()
    } else {
        prompts
    };
    save_settings(&s).map_err(|e| e.to_string())?;
    Ok(s.prompts)
}

#[tauri::command]
fn get_audio_devices() -> Result<AudioDevicesList, String> {
    AudioRecorder::list_devices().map_err(|e| e.to_string())
}

#[tauri::command]
fn get_recording_status(state: State<'_, AppState>) -> RecordingStatus {
    state.recorder.status()
}

#[tauri::command]
fn get_whisper_status() -> WhisperRuntimeStatus {
    whisper::runtime_status()
}

#[tauri::command]
async fn install_whisper_binary(app: AppHandle) -> Result<WhisperRuntimeStatus, String> {
    whisper::download_whisper_binary(&app)
        .await
        .map_err(|e| e.to_string())?;
    Ok(whisper::runtime_status())
}

#[tauri::command]
async fn install_whisper_model(
    app: AppHandle,
    model_id: String,
) -> Result<WhisperRuntimeStatus, String> {
    whisper::download_model(&app, &model_id)
        .await
        .map_err(|e| e.to_string())?;
    Ok(whisper::runtime_status())
}

fn spawn_transcription(app: AppHandle, id: String, settings: AppSettings) {
    tauri::async_runtime::spawn(async move {
        let dir = meeting_dir(&id);
        let model_id = settings.model_id.clone();
        let lang = settings.language.clone();

        let res = tokio::task::spawn_blocking(move || {
            whisper::transcribe_meeting_tracks(&dir, &model_id, &lang)
        })
        .await;

        let mut should_auto_dispatch = false;
        let mut updated_meeting: Option<Meeting> = None;

        if let Ok(mut m) = load_meeting(&id) {
            match res {
                Ok(Ok(segments)) => {
                    m.segments = segments;
                    m.status = "ready".to_string();
                    m.model_used = Some(settings.model_id.clone());
                    m.error_message = None;
                    should_auto_dispatch = !m.segments.is_empty();
                }
                Ok(Err(err)) => {
                    m.status = "error".to_string();
                    m.error_message = Some(err.to_string());
                }
                Err(join_err) => {
                    m.status = "error".to_string();
                    m.error_message = Some(format!("Сбой задачи расшифровки: {join_err}"));
                }
            }
            let _ = save_meeting(&m);
            let _ = app.emit("meeting-updated", &m);
            updated_meeting = Some(m);
        }

        if should_auto_dispatch {
            if let Some(m) = updated_meeting {
                connectors::dispatch_auto_connectors(app, settings, m).await;
            }
        }
    });
}

#[tauri::command]
fn start_recording(state: State<'_, AppState>) -> Result<Meeting, String> {
    let settings = load_settings();
    let id = Uuid::new_v4().to_string();
    let dir = meeting_dir(&id);

    let pref_mic = if settings.preferred_mic.is_empty() {
        None
    } else {
        Some(settings.preferred_mic.as_str())
    };
    let pref_out = if settings.preferred_out.is_empty() {
        None
    } else {
        Some(settings.preferred_out.as_str())
    };

    state
        .recorder
        .start(
            id.clone(),
            &dir,
            settings.record_mic,
            settings.record_sys,
            pref_mic,
            pref_out,
        )
        .map_err(|e| e.to_string())?;

    let meeting = create_new_meeting(id, settings.record_mic, settings.record_sys);
    save_meeting(&meeting).map_err(|e| e.to_string())?;
    Ok(meeting)
}

#[tauri::command]
async fn stop_recording(app: AppHandle, state: State<'_, AppState>) -> Result<Meeting, String> {
    let rec = state.recorder.stop().map_err(|e| e.to_string())?;
    let mut meeting = load_meeting(&rec.meeting_id).map_err(|e| e.to_string())?;
    meeting.duration_sec = rec.duration_sec;
    meeting.status = "transcribing".to_string();
    save_meeting(&meeting).map_err(|e| e.to_string())?;

    let settings = load_settings();
    spawn_transcription(app, meeting.id.clone(), settings);

    Ok(meeting)
}

#[tauri::command]
async fn import_audio_file(app: AppHandle) -> Result<Option<Meeting>, String> {
    let app_for_dialog = app.clone();
    let picked = tokio::task::spawn_blocking(move || {
        app_for_dialog
            .dialog()
            .file()
            .set_title("Выберите аудио или видео запись для расшифровки")
            .add_filter(
                "Аудио и видео",
                &[
                    "wav", "mp3", "m4a", "mp4", "ogg", "oga", "opus", "flac", "aac", "wma",
                    "webm", "mkv", "mov", "avi", "amr", "3gp",
                ],
            )
            .add_filter("Все файлы", &["*"])
            .blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;

    let Some(file_path) = picked else {
        return Ok(None);
    };
    let path_buf = file_path
        .into_path()
        .map_err(|e| format!("Не удалось получить путь к файлу: {e}"))?;

    let id = Uuid::new_v4().to_string();
    let dir = meeting_dir(&id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let stem = path_buf
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Импорт записи")
        .to_string();

    let mut meeting = create_new_meeting(id.clone(), false, false);
    meeting.title = stem;
    meeting.status = "transcribing".to_string();
    save_meeting(&meeting).map_err(|e| e.to_string())?;

    let out_wav = dir.join("imported.wav");
    let src_clone = path_buf.clone();
    let out_clone = out_wav.clone();
    let dur = tokio::task::spawn_blocking(move || importer::convert_to_16k_wav(&src_clone, &out_clone))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| {
            let _ = delete_meeting(&id);
            e.to_string()
        })?;

    meeting.duration_sec = dur;
    save_meeting(&meeting).map_err(|e| e.to_string())?;

    let settings = load_settings();
    spawn_transcription(app, meeting.id.clone(), settings);

    Ok(Some(meeting))
}

#[tauri::command]
async fn retranscribe_meeting(app: AppHandle, id: String) -> Result<Meeting, String> {
    let mut meeting = load_meeting(&id).map_err(|e| e.to_string())?;
    meeting.status = "transcribing".to_string();
    meeting.error_message = None;
    save_meeting(&meeting).map_err(|e| e.to_string())?;

    let settings = load_settings();
    spawn_transcription(app, id, settings);

    Ok(meeting)
}

#[tauri::command]
fn get_meetings(query: Option<String>) -> Result<Vec<Meeting>, String> {
    list_meetings(query.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_meeting(id: String) -> Result<Meeting, String> {
    load_meeting(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_meeting(id: String, title: String) -> Result<Meeting, String> {
    let mut m = load_meeting(&id).map_err(|e| e.to_string())?;
    let trimmed = title.trim();
    if !trimmed.is_empty() {
        m.title = trimmed.to_string();
        save_meeting(&m).map_err(|e| e.to_string())?;
    }
    Ok(m)
}

#[tauri::command]
fn remove_meeting(id: String) -> Result<(), String> {
    delete_meeting(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_prompt_templates() -> Vec<PromptTemplate> {
    let s = load_settings();
    if s.prompts.is_empty() {
        default_prompts()
    } else {
        s.prompts
    }
}

#[tauri::command]
fn build_prompt_for_copy(id: String, template_id: String) -> Result<String, String> {
    let s = load_settings();
    let m = load_meeting(&id).map_err(|e| e.to_string())?;
    llm::build_copyable_prompt(&s, &m, &template_id).map_err(|e| e.to_string())
}

#[tauri::command]
fn copy_meeting_text(id: String, include_timestamps: bool) -> Result<String, String> {
    let m = load_meeting(&id).map_err(|e| e.to_string())?;
    let mut out = format!("{}\n\n", m.title);
    if let Some(ref sum) = m.summary_md {
        out.push_str(sum);
        out.push_str("\n\n---\n\n");
    }
    out.push_str(&format_transcript_with_options(&m, include_timestamps));
    Ok(out)
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") && !trimmed.starts_with("http://") {
        return Err("Разрешены только HTTP/HTTPS ссылки".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", trimmed])
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(trimmed).spawn();
    }
    Ok(())
}

#[tauri::command]
async fn summarize_meeting(
    app: AppHandle,
    id: String,
    template_id: String,
) -> Result<Meeting, String> {
    let settings = load_settings();
    let mut m = load_meeting(&id).map_err(|e| e.to_string())?;
    let summary = llm::generate_summary(&settings, &m, &template_id)
        .await
        .map_err(|e| e.to_string())?;
    m.summary_md = Some(summary);
    save_meeting(&m).map_err(|e| e.to_string())?;
    let m_clone = m.clone();
    tauri::async_runtime::spawn(async move {
        connectors::dispatch_auto_connectors(app, settings, m_clone).await;
    });
    Ok(m)
}

#[derive(serde::Serialize)]
struct McpConfigInfo {
    executable_path: String,
    config_json: String,
}

#[tauri::command]
fn get_mcp_config() -> McpConfigInfo {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "sozvon.exe".to_string());
    let cfg = serde_json::json!({
        "mcpServers": {
            "sozvon": {
                "command": exe,
                "args": ["--mcp"]
            }
        }
    });
    let config_json = serde_json::to_string_pretty(&cfg).unwrap_or_default();
    McpConfigInfo {
        executable_path: exe,
        config_json,
    }
}

#[tauri::command]
async fn pick_export_folder(app: AppHandle) -> Result<Option<String>, String> {
    let picked = tokio::task::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Выберите папку для Markdown / Obsidian заметок")
            .blocking_pick_folder()
    })
    .await
    .map_err(|e| e.to_string())?;

    let Some(folder) = picked else {
        return Ok(None);
    };
    let path_buf = folder
        .into_path()
        .map_err(|e| format!("Не удалось получить путь к папке: {e}"))?;
    Ok(Some(path_buf.to_string_lossy().to_string()))
}

#[tauri::command]
fn export_meeting_md(id: String) -> Result<String, String> {
    let settings = load_settings();
    let m = load_meeting(&id).map_err(|e| e.to_string())?;
    let path = connectors::export_meeting_to_folder(&settings, &m).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
async fn send_meeting_webhook(id: String) -> Result<String, String> {
    let settings = load_settings();
    let m = load_meeting(&id).map_err(|e| e.to_string())?;
    connectors::send_meeting_to_webhook(&settings, &m)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_meeting_telegram(id: String) -> Result<String, String> {
    let settings = load_settings();
    let m = load_meeting(&id).map_err(|e| e.to_string())?;
    connectors::send_meeting_to_telegram(&settings, &m)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_meeting_notion(id: String) -> Result<String, String> {
    let settings = load_settings();
    let m = load_meeting(&id).map_err(|e| e.to_string())?;
    connectors::send_meeting_to_notion(&settings, &m)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ask_meetings(meeting_id: Option<String>, question: String) -> Result<String, String> {
    let settings = load_settings();
    let meetings = if let Some(id) = meeting_id {
        vec![load_meeting(&id).map_err(|e| e.to_string())?]
    } else {
        list_meetings(None).map_err(|e| e.to_string())?
    };
    llm::ask_about_meetings(&settings, &meetings, &question)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_data_dir() -> String {
    app_data_dir().to_string_lossy().to_string()
}

fn show_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        let _ = app.emit("shortcut-toggle-recording", ());
                    }
                })
                .build(),
        )
        .manage(AppState {
            recorder: AudioRecorder::new(),
        })
        .setup(|app| {
            // Register global shortcut Ctrl+Shift+R (non-fatal if already taken by another app)
            let shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyR);
            let _ = app.global_shortcut().register(shortcut);

            // Build system tray icon and menu
            let item_open = MenuItem::with_id(app, "open", "Открыть «Созвон»", true, None::<&str>)?;
            let item_rec = MenuItem::with_id(
                app,
                "toggle_rec",
                "Начать / остановить запись (Ctrl+Shift+R)",
                true,
                None::<&str>,
            )?;
            let item_quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&item_open, &item_rec, &item_quit])?;

            let mut tray = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("Созвон — локальная запись и расшифровка встреч")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main_window(app),
                    "toggle_rec" => {
                        let _ = app.emit("shortcut-toggle-recording", ());
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            let _ = tray.build(app)?;

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.app_handle().state::<AppState>();
                if state.recorder.status().is_recording {
                    // Don't drop an active recording when user clicks X — hide to tray instead
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            update_settings,
            save_prompts,
            get_audio_devices,
            get_recording_status,
            get_whisper_status,
            install_whisper_binary,
            install_whisper_model,
            start_recording,
            stop_recording,
            import_audio_file,
            retranscribe_meeting,
            get_meetings,
            get_meeting,
            rename_meeting,
            remove_meeting,
            get_prompt_templates,
            build_prompt_for_copy,
            copy_meeting_text,
            open_external_url,
            summarize_meeting,
            ask_meetings,
            get_data_dir,
            get_mcp_config,
            pick_export_folder,
            export_meeting_md,
            send_meeting_webhook,
            send_meeting_telegram,
            send_meeting_notion,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Sozvon");
}
