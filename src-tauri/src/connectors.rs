use crate::storage::{
    format_meeting_markdown, format_transcript_with_options, AppSettings, Meeting,
};
use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const HTTP_TIMEOUT_SECS: u64 = 15;
const NOTION_VERSION: &str = "2022-06-28";

#[derive(Debug, Clone, Serialize)]
pub struct ConnectorNotice {
    pub message: String,
    pub is_error: bool,
}

fn http_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .build()
        .map_err(|e| anyhow!("Не удалось инициализировать HTTP-клиент: {e}"))
}

pub fn sanitize_filename_component(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '-',
            c if c.is_control() => ' ',
            _ => c,
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(|c| c == '.' || c == ' ' || c == '-');
    let capped: String = trimmed.chars().take(80).collect();
    let final_name = capped.trim();
    if final_name.is_empty() {
        "sozvon".to_string()
    } else {
        final_name.to_string()
    }
}

pub fn meeting_export_filename(meeting: &Meeting) -> String {
    let date_part: String = meeting
        .created_at
        .get(..10)
        .filter(|d| d.chars().all(|c| c.is_ascii_digit() || c == '-'))
        .unwrap_or("meeting")
        .to_string();
    let short_id: String = meeting.id.chars().take(8).collect();
    let title = sanitize_filename_component(&meeting.title);
    format!("{date_part} {title} [{short_id}].md")
}

pub fn export_meeting_to_folder(settings: &AppSettings, meeting: &Meeting) -> Result<PathBuf> {
    let folder_raw = settings.export_folder.trim();
    if folder_raw.is_empty() {
        return Err(anyhow!(
            "Папка для экспорта (Obsidian / Markdown) не указана в Настройках."
        ));
    }
    let dir = Path::new(folder_raw);
    fs::create_dir_all(dir)?;

    let filename = meeting_export_filename(meeting);
    let target = dir.join(&filename);
    let short_id: String = meeting.id.chars().take(8).collect();
    let id_suffix = format!("[{short_id}].md");

    // Clean up older filename if the user renamed this meeting later
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p != target {
                if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                    if name.ends_with(&id_suffix) {
                        let _ = fs::remove_file(&p);
                    }
                }
            }
        }
    }

    let md = format_meeting_markdown(meeting, true);
    fs::write(&target, md.as_bytes())?;
    Ok(target)
}

pub fn build_webhook_payload(meeting: &Meeting) -> Value {
    json!({
        "event": "meeting.exported",
        "source": "sozvon",
        "version": env!("CARGO_PKG_VERSION"),
        "meeting": {
            "id": meeting.id,
            "title": meeting.title,
            "created_at": meeting.created_at,
            "duration_sec": meeting.duration_sec,
            "status": meeting.status,
            "model_used": meeting.model_used,
            "summary_md": meeting.summary_md,
            "transcript_text": format_transcript_with_options(meeting, true),
            "segments_count": meeting.segments.len()
        }
    })
}

pub async fn send_meeting_to_webhook(settings: &AppSettings, meeting: &Meeting) -> Result<String> {
    let url = settings.webhook_url.trim();
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(anyhow!(
            "Укажите корректный HTTP/HTTPS URL вебхука в Настройках."
        ));
    }

    let client = http_client()?;
    let mut req = client.post(url).json(&build_webhook_payload(meeting));
    let secret = settings.webhook_secret.trim();
    if !secret.is_empty() {
        req = req.header("X-Sozvon-Secret", secret);
    }

    let resp = req.send().await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        let preview: String = body.chars().take(240).collect();
        return Err(anyhow!("Webhook вернул {status}: {preview}"));
    }
    Ok(format!("Webhook принял встречу ({status})"))
}

fn split_text_chunks(text: &str, max_chars: usize) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();

    for line in text.lines() {
        let line_len = line.chars().count();
        let cur_len = current.chars().count();
        if !current.is_empty() && cur_len + 1 + line_len > max_chars {
            chunks.push(current.trim_end().to_string());
            current.clear();
        }
        if line_len > max_chars {
            let mut buf = String::new();
            for ch in line.chars() {
                buf.push(ch);
                if buf.chars().count() >= max_chars {
                    chunks.push(buf.clone());
                    buf.clear();
                }
            }
            if !buf.is_empty() {
                current.push_str(&buf);
                current.push('\n');
            }
        } else {
            current.push_str(line);
            current.push('\n');
        }
    }

    if !current.trim().is_empty() {
        chunks.push(current.trim_end().to_string());
    }
    chunks
}

pub fn format_telegram_chunks(meeting: &Meeting) -> Vec<String> {
    let date_part = meeting.created_at.get(..10).unwrap_or(&meeting.created_at);
    let mins = meeting.duration_sec / 60;
    let header = format!("Созвон: {}\nДата: {} · {} мин\n\n", meeting.title, date_part, mins);

    let body = match meeting
        .summary_md
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(sum) => sum.to_string(),
        None => {
            let tr = format_transcript_with_options(meeting, true);
            if tr.trim().is_empty() {
                "(Расшифровка пока пуста)".to_string()
            } else {
                tr
            }
        }
    };

    let full = format!("{header}{body}");
    split_text_chunks(&full, 3900)
}

pub async fn send_meeting_to_telegram(settings: &AppSettings, meeting: &Meeting) -> Result<String> {
    let token = settings.telegram_bot_token.trim();
    let chat_id = settings.telegram_chat_id.trim();
    if token.is_empty() || chat_id.is_empty() {
        return Err(anyhow!(
            "Укажите Telegram Bot Token и Chat ID в Настройках."
        ));
    }

    let chunks = format_telegram_chunks(meeting);
    let client = http_client()?;
    let url = format!("https://api.telegram.org/bot{token}/sendMessage");

    for chunk in &chunks {
        let resp = client
            .post(&url)
            .json(&json!({
                "chat_id": chat_id,
                "text": chunk,
                "disable_web_page_preview": true
            }))
            .send()
            .await?;

        let status = resp.status();
        let body_json: Value = resp.json().await.unwrap_or_else(|_| json!({}));
        if !status.is_success() || body_json.get("ok").and_then(|v| v.as_bool()) != Some(true) {
            let desc = body_json
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("ошибка Telegram API");
            return Err(anyhow!("Telegram ({status}): {desc}"));
        }
    }

    Ok(format!("Отправлено в Telegram (сообщений: {})", chunks.len()))
}

pub fn normalize_notion_database_id(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("Укажите Notion Database ID в Настройках."));
    }
    // Accept raw UUID, 32-char hex, or full Notion database URL
    let before_query = trimmed.split('?').next().unwrap_or(trimmed);
    let tail = before_query.rsplit('/').next().unwrap_or(before_query);
    let hex_only: String = tail.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex_only.len() >= 32 {
        let slice = &hex_only[hex_only.len() - 32..];
        Ok(format!(
            "{}-{}-{}-{}-{}",
            &slice[0..8],
            &slice[8..12],
            &slice[12..16],
            &slice[16..20],
            &slice[20..32]
        ))
    } else {
        Err(anyhow!(
            "Некорректный Notion Database ID: ожидается 32-символьный ID или ссылка на базу Notion."
        ))
    }
}

fn notion_paragraph_block(text: &str) -> Value {
    json!({
        "object": "block",
        "type": "paragraph",
        "paragraph": {
            "rich_text": [{
                "type": "text",
                "text": { "content": text }
            }]
        }
    })
}

fn notion_heading_block(text: &str) -> Value {
    json!({
        "object": "block",
        "type": "heading_2",
        "heading_2": {
            "rich_text": [{
                "type": "text",
                "text": { "content": text }
            }]
        }
    })
}

pub fn build_notion_page_payload(
    database_id: &str,
    title_property: &str,
    meeting: &Meeting,
) -> Value {
    let mut children: Vec<Value> = Vec::new();
    let date_part = meeting.created_at.get(..10).unwrap_or(&meeting.created_at);
    children.push(notion_paragraph_block(&format!(
        "Дата: {} · Длительность: {} мин · ID: {}",
        date_part,
        meeting.duration_sec / 60,
        meeting.id
    )));

    if let Some(ref sum) = meeting.summary_md {
        if !sum.trim().is_empty() {
            children.push(notion_heading_block("Итоги и протокол"));
            for chunk in split_text_chunks(sum.trim(), 1900) {
                if children.len() >= 95 {
                    break;
                }
                children.push(notion_paragraph_block(&chunk));
            }
        }
    }

    let tr = format_transcript_with_options(meeting, true);
    if !tr.trim().is_empty() && children.len() < 95 {
        children.push(notion_heading_block("Расшифровка"));
        for chunk in split_text_chunks(tr.trim(), 1900) {
            if children.len() >= 95 {
                children.push(notion_paragraph_block(
                    "… (полная расшифровка обрезана по лимиту 100 блоков Notion API)",
                ));
                break;
            }
            children.push(notion_paragraph_block(&chunk));
        }
    }

    json!({
        "parent": { "database_id": database_id },
        "properties": {
            title_property: {
                "title": [{
                    "type": "text",
                    "text": { "content": meeting.title }
                }]
            }
        },
        "children": children
    })
}

pub async fn send_meeting_to_notion(settings: &AppSettings, meeting: &Meeting) -> Result<String> {
    let token = settings.notion_token.trim();
    if token.is_empty() {
        return Err(anyhow!("Укажите Notion Integration Token в Настройках."));
    }
    let db_id = normalize_notion_database_id(&settings.notion_database_id)?;
    let client = http_client()?;

    // Discover the actual title column name in the user's Notion database
    let db_resp = client
        .get(format!("https://api.notion.com/v1/databases/{db_id}"))
        .bearer_auth(token)
        .header("Notion-Version", NOTION_VERSION)
        .send()
        .await?;

    let db_status = db_resp.status();
    let db_json: Value = db_resp.json().await.unwrap_or_else(|_| json!({}));
    if !db_status.is_success() {
        let msg = db_json
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("нет доступа к базе");
        return Err(anyhow!("Notion ({db_status}): {msg}"));
    }

    let title_prop = db_json
        .get("properties")
        .and_then(|p| p.as_object())
        .and_then(|obj| {
            obj.iter()
                .find(|(_, v)| v.get("type").and_then(|t| t.as_str()) == Some("title"))
                .map(|(k, _)| k.clone())
        })
        .unwrap_or_else(|| "Name".to_string());

    let payload = build_notion_page_payload(&db_id, &title_prop, meeting);
    let page_resp = client
        .post("https://api.notion.com/v1/pages")
        .bearer_auth(token)
        .header("Notion-Version", NOTION_VERSION)
        .json(&payload)
        .send()
        .await?;

    let page_status = page_resp.status();
    let page_json: Value = page_resp.json().await.unwrap_or_else(|_| json!({}));
    if !page_status.is_success() {
        let msg = page_json
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("ошибка создания страницы");
        return Err(anyhow!("Notion ({page_status}): {msg}"));
    }

    let url = page_json
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("создана");
    Ok(format!("Отправлено в Notion: {url}"))
}

pub async fn dispatch_auto_connectors(app: AppHandle, settings: AppSettings, meeting: Meeting) {
    let mut ok_parts: Vec<String> = Vec::new();
    let mut err_parts: Vec<String> = Vec::new();

    if settings.auto_export_md && !settings.export_folder.trim().is_empty() {
        match export_meeting_to_folder(&settings, &meeting) {
            Ok(p) => ok_parts.push(format!("MD: {}", p.file_name().unwrap_or_default().to_string_lossy())),
            Err(e) => err_parts.push(format!("MD: {e}")),
        }
    }

    if settings.auto_send_webhook && !settings.webhook_url.trim().is_empty() {
        match send_meeting_to_webhook(&settings, &meeting).await {
            Ok(_) => ok_parts.push("Webhook".to_string()),
            Err(e) => err_parts.push(format!("Webhook: {e}")),
        }
    }

    if settings.auto_send_telegram
        && !settings.telegram_bot_token.trim().is_empty()
        && !settings.telegram_chat_id.trim().is_empty()
    {
        match send_meeting_to_telegram(&settings, &meeting).await {
            Ok(_) => ok_parts.push("Telegram".to_string()),
            Err(e) => err_parts.push(format!("Telegram: {e}")),
        }
    }

    if settings.auto_send_notion
        && !settings.notion_token.trim().is_empty()
        && !settings.notion_database_id.trim().is_empty()
    {
        match send_meeting_to_notion(&settings, &meeting).await {
            Ok(_) => ok_parts.push("Notion".to_string()),
            Err(e) => err_parts.push(format!("Notion: {e}")),
        }
    }

    if !err_parts.is_empty() {
        let _ = app.emit(
            "connector-notice",
            ConnectorNotice {
                message: format!("Ошибка автоотправки: {}", err_parts.join(" | ")),
                is_error: true,
            },
        );
    } else if !ok_parts.is_empty() {
        let _ = app.emit(
            "connector-notice",
            ConnectorNotice {
                message: format!("Автоэкспорт: {}", ok_parts.join(", ")),
                is_error: false,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::TranscriptSegment;

    fn sample_meeting() -> Meeting {
        Meeting {
            id: "abcdef12-3456-7890-abcd-ef1234567890".into(),
            title: "Созвон с клиентом: 22/12?".into(),
            created_at: "2026-12-22T09:30:00Z".into(),
            duration_sec: 300,
            status: "ready".into(),
            error_message: None,
            model_used: Some("small".into()),
            has_mic: true,
            has_sys: true,
            segments: vec![TranscriptSegment {
                start_ms: 1000,
                end_ms: 4000,
                speaker: "Я".into(),
                text: "Договорились на старт в понедельник".into(),
            }],
            summary_md: Some("## Итоги\n- Старт в понедельник.".into()),
        }
    }

    #[test]
    fn sanitize_and_export_markdown_is_idempotent() {
        let tmp = std::env::temp_dir().join(format!("sozvon_export_test_{}", uuid::Uuid::new_v4()));
        let mut settings = AppSettings::default();
        settings.export_folder = tmp.to_string_lossy().to_string();

        let mut m = sample_meeting();
        let path1 = export_meeting_to_folder(&settings, &m).unwrap();
        assert!(path1.exists());
        let name1 = path1.file_name().unwrap().to_string_lossy().to_string();
        assert!(!name1.contains(':'));
        assert!(!name1.contains('?'));
        assert!(name1.starts_with("2026-12-22 "));
        assert!(name1.ends_with("[abcdef12].md"));

        // Rename meeting and re-export: old file is replaced, no duplicate
        m.title = "Переименованный созвон".into();
        let path2 = export_meeting_to_folder(&settings, &m).unwrap();
        assert!(path2.exists());
        assert!(!path1.exists());

        let content = fs::read_to_string(&path2).unwrap();
        assert!(content.contains("title: \"Переименованный созвон\""));
        assert!(content.contains("## Итоги и протокол"));
        assert!(content.contains("[00:01] Я: Договорились на старт в понедельник"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn normalize_notion_id_accepts_url_and_uuid() {
        assert_eq!(
            normalize_notion_database_id("https://www.notion.so/myorg/1234567890abcdef1234567890abcdef?v=999").unwrap(),
            "12345678-90ab-cdef-1234-567890abcdef"
        );
        assert_eq!(
            normalize_notion_database_id("12345678-90ab-cdef-1234-567890abcdef").unwrap(),
            "12345678-90ab-cdef-1234-567890abcdef"
        );
        assert!(normalize_notion_database_id("not-an-id").is_err());
    }

    #[test]
    fn webhook_telegram_and_notion_payloads_are_valid() {
        let m = sample_meeting();
        let wh = build_webhook_payload(&m);
        assert_eq!(wh["event"], "meeting.exported");
        assert_eq!(wh["meeting"]["segments_count"], 1);

        let tg = format_telegram_chunks(&m);
        assert_eq!(tg.len(), 1);
        assert!(tg[0].contains("Старт в понедельник"));

        let notion = build_notion_page_payload("12345678-90ab-cdef-1234-567890abcdef", "Название", &m);
        assert_eq!(
            notion["properties"]["Название"]["title"][0]["text"]["content"],
            "Созвон с клиентом: 22/12?"
        );
    }
}
