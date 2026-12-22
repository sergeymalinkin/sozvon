use anyhow::Result;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub speaker: String, // "Я" | "Собеседник"
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meeting {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub duration_sec: u64,
    pub status: String, // "recording" | "transcribing" | "ready" | "error"
    pub error_message: Option<String>,
    pub model_used: Option<String>,
    pub has_mic: bool,
    pub has_sys: bool,
    pub segments: Vec<TranscriptSegment>,
    pub summary_md: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptTemplate {
    pub id: String,
    pub label: String,
    pub description: String,
    pub system_prompt: String,
}

pub fn default_prompts() -> Vec<PromptTemplate> {
    vec![
        PromptTemplate {
            id: "protocol".into(),
            label: "Бизнес-протокол".into(),
            description: "Решения, задачи (кто/что/срок), открытые вопросы и риски".into(),
            system_prompt: concat!(
                "Ты — строгий бизнес-ассистент. На основе расшифровки созвона составь структурированный протокол на русском языке в Markdown.\n",
                "Без воды и общих фраз. Используй только факты из диалога.\n\n",
                "Формат:\n",
                "## Коротко о встрече\n",
                "(2–3 предложения: цель и главный итог)\n\n",
                "## О чём договорились\n",
                "- Конкретные решения и договорённости\n\n",
                "## Задачи\n",
                "- [ ] **Кто:** ... — **Что сделать:** ... — **Срок:** ...\n\n",
                "## Открытые вопросы и риски\n",
                "- Что осталось нерешённым или требует уточнения\n"
            )
            .into(),
        },
        PromptTemplate {
            id: "sales".into(),
            label: "Переговоры / продажа".into(),
            description: "Боли клиента, возражения, бюджет/сроки, следующий шаг".into(),
            system_prompt: concat!(
                "Ты — аналитик B2B-переговоров. Разбери расшифровку звонка с клиентом на русском языке в Markdown.\n\n",
                "Формат:\n",
                "## Контекст и запрос клиента\n",
                "## Главные боли и критерии выбора\n",
                "## Возражения и сомнения\n",
                "## Цифры, сроки, ЛПР\n",
                "## Следующий шаг и что отправить после звонка\n"
            )
            .into(),
        },
        PromptTemplate {
            id: "short".into(),
            label: "Короткое саммари".into(),
            description: "5–7 буллитов по сути для отправки в Telegram".into(),
            system_prompt: concat!(
                "Сожми расшифровку созвона в короткое сообщение для Telegram (5–7 буллитов, максимум 1200 символов).\n",
                "Формат: сначала 1 строка — суть встречи, затем буллиты с ключевыми тезисами и договорённостями. Без канцелярита.\n"
            )
            .into(),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub model_id: String, // "small" | "large-v3-turbo-q5_0"
    pub language: String, // "ru" | "auto" | "en"
    pub record_mic: bool,
    pub record_sys: bool,
    pub preferred_mic: String,
    pub preferred_out: String,
    pub llm_base_url: String,
    pub llm_api_key: String,
    pub llm_model: String,
    #[serde(default = "default_prompts")]
    pub prompts: Vec<PromptTemplate>,
    // Connectors & integrations (v0.3.0)
    pub export_folder: String,
    pub auto_export_md: bool,
    pub webhook_url: String,
    pub webhook_secret: String,
    pub auto_send_webhook: bool,
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
    pub auto_send_telegram: bool,
    pub notion_token: String,
    pub notion_database_id: String,
    pub auto_send_notion: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            model_id: "small".to_string(),
            language: "ru".to_string(),
            record_mic: true,
            record_sys: true,
            preferred_mic: String::new(),
            preferred_out: String::new(),
            llm_base_url: "https://api.deepseek.com/v1".to_string(),
            llm_api_key: String::new(),
            llm_model: "deepseek-chat".to_string(),
            prompts: default_prompts(),
            export_folder: String::new(),
            auto_export_md: false,
            webhook_url: String::new(),
            webhook_secret: String::new(),
            auto_send_webhook: false,
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
            auto_send_telegram: false,
            notion_token: String::new(),
            notion_database_id: String::new(),
            auto_send_notion: false,
        }
    }
}

pub fn app_data_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("SOZVON_DATA_DIR") {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            let dir = PathBuf::from(trimmed);
            let _ = fs::create_dir_all(&dir);
            return dir;
        }
    }
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Sozvon");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn meetings_root_dir() -> PathBuf {
    let dir = app_data_dir().join("meetings");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn meeting_dir(id: &str) -> PathBuf {
    meetings_root_dir().join(id)
}

pub fn bin_dir() -> PathBuf {
    let dir = app_data_dir().join("bin");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn models_dir() -> PathBuf {
    let dir = app_data_dir().join("models");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

pub fn load_settings() -> AppSettings {
    let path = settings_path();
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(parsed) = serde_json::from_str::<AppSettings>(&raw) {
            return parsed;
        }
    }
    AppSettings::default()
}

pub fn save_settings(settings: &AppSettings) -> Result<()> {
    let raw = serde_json::to_string_pretty(settings)?;
    fs::write(settings_path(), raw)?;
    Ok(())
}

pub fn save_meeting(meeting: &Meeting) -> Result<()> {
    let dir = meeting_dir(&meeting.id);
    fs::create_dir_all(&dir)?;
    let path = dir.join("meeting.json");
    let raw = serde_json::to_string_pretty(meeting)?;
    fs::write(path, raw)?;
    Ok(())
}

pub fn load_meeting(id: &str) -> Result<Meeting> {
    let path = meeting_dir(id).join("meeting.json");
    let raw = fs::read_to_string(path)?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn list_meetings(query: Option<&str>) -> Result<Vec<Meeting>> {
    let root = meetings_root_dir();
    let mut items = Vec::new();
    let q = query.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());

    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.flatten() {
            let meta_path = entry.path().join("meeting.json");
            if let Ok(raw) = fs::read_to_string(meta_path) {
                if let Ok(m) = serde_json::from_str::<Meeting>(&raw) {
                    if let Some(ref needle) = q {
                        let in_title = m.title.to_lowercase().contains(needle);
                        let in_summary = m
                            .summary_md
                            .as_deref()
                            .map(|s| s.to_lowercase().contains(needle))
                            .unwrap_or(false);
                        let in_text = m
                            .segments
                            .iter()
                            .any(|seg| seg.text.to_lowercase().contains(needle));
                        if !in_title && !in_summary && !in_text {
                            continue;
                        }
                    }
                    items.push(m);
                }
            }
        }
    }

    items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(items)
}

pub fn delete_meeting(id: &str) -> Result<()> {
    let dir = meeting_dir(id);
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

pub fn create_new_meeting(id: String, has_mic: bool, has_sys: bool) -> Meeting {
    let now = Utc::now();
    let local_label = chrono::Local::now().format("%d.%m.%Y %H:%M").to_string();
    Meeting {
        id,
        title: format!("Созвон {local_label}"),
        created_at: now.to_rfc3339(),
        duration_sec: 0,
        status: "recording".to_string(),
        error_message: None,
        model_used: None,
        has_mic,
        has_sys,
        segments: Vec::new(),
        summary_md: None,
    }
}

pub fn format_transcript_text(meeting: &Meeting) -> String {
    format_transcript_with_options(meeting, true)
}

pub fn format_transcript_with_options(meeting: &Meeting, include_timestamps: bool) -> String {
    let mut out = String::new();
    for seg in &meeting.segments {
        if include_timestamps {
            let total_sec = seg.start_ms / 1000;
            let mins = total_sec / 60;
            let secs = total_sec % 60;
            out.push_str(&format!(
                "[{:02}:{:02}] {}: {}\n",
                mins,
                secs,
                seg.speaker,
                seg.text.trim()
            ));
        } else {
            out.push_str(&format!("{}: {}\n", seg.speaker, seg.text.trim()));
        }
    }
    out
}

pub fn format_meeting_markdown(meeting: &Meeting, include_timestamps: bool) -> String {
    let escaped_title = meeting.title.replace('"', "\\\"");
    let model = meeting.model_used.as_deref().unwrap_or("none");
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("id: \"{}\"\n", meeting.id));
    out.push_str(&format!("title: \"{escaped_title}\"\n"));
    out.push_str(&format!("created_at: \"{}\"\n", meeting.created_at));
    out.push_str(&format!("duration_sec: {}\n", meeting.duration_sec));
    out.push_str(&format!("status: \"{}\"\n", meeting.status));
    out.push_str(&format!("model: \"{model}\"\n"));
    out.push_str("tags:\n  - sozvon\n  - meeting\n");
    out.push_str("---\n\n");
    out.push_str(&format!("# {}\n\n", meeting.title));

    if let Some(ref sum) = meeting.summary_md {
        if !sum.trim().is_empty() {
            out.push_str("## Итоги и протокол\n\n");
            out.push_str(sum.trim());
            out.push_str("\n\n");
        }
    }

    let tr = format_transcript_with_options(meeting, include_timestamps);
    out.push_str("## Расшифровка\n\n");
    if tr.trim().is_empty() {
        out.push_str("*(Расшифровка отсутствует)*\n");
    } else {
        out.push_str(&tr);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_json_deserializes_with_defaults() {
        let legacy = r#"{
            "model_id": "large-v3-turbo-q5_0",
            "language": "ru",
            "record_mic": true,
            "record_sys": true,
            "preferred_mic": "",
            "preferred_out": "",
            "llm_base_url": "https://api.deepseek.com/v1",
            "llm_api_key": "sk-test",
            "llm_model": "deepseek-chat"
        }"#;
        let parsed: AppSettings = serde_json::from_str(legacy).expect("legacy settings should parse");
        assert_eq!(parsed.model_id, "large-v3-turbo-q5_0");
        assert_eq!(parsed.llm_api_key, "sk-test");
        assert!(!parsed.auto_export_md);
        assert_eq!(parsed.export_folder, "");
        assert_eq!(parsed.notion_database_id, "");
    }
}
