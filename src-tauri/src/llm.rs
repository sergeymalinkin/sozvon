use crate::storage::{format_transcript_text, AppSettings, Meeting, PromptTemplate};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};

fn find_prompt<'a>(settings: &'a AppSettings, template_id: &str) -> Result<&'a PromptTemplate> {
    settings
        .prompts
        .iter()
        .find(|t| t.id == template_id)
        .or_else(|| settings.prompts.first())
        .ok_or_else(|| anyhow!("Не найден шаблон промпта: {template_id}"))
}

pub fn build_copyable_prompt(
    settings: &AppSettings,
    meeting: &Meeting,
    template_id: &str,
) -> Result<String> {
    let tpl = find_prompt(settings, template_id)?;

    let transcript = format_transcript_text(meeting);
    if transcript.trim().is_empty() {
        return Err(anyhow!("Расшифровка пуста — нечего копировать."));
    }

    Ok(format!(
        "{}\n\n---\nВстреча: {}\nРасшифровка:\n\n{}",
        tpl.system_prompt, meeting.title, transcript
    ))
}

#[derive(Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    temperature: f32,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatMessage,
}

async fn call_openai_compatible(
    settings: &AppSettings,
    messages: Vec<ChatMessage>,
) -> Result<String> {
    if settings.llm_api_key.trim().is_empty()
        && !settings.llm_base_url.contains("localhost")
        && !settings.llm_base_url.contains("127.0.0.1")
    {
        return Err(anyhow!(
            "Не указан API-ключ в настройках. Вы можете использовать кнопку «Скопировать с промптом» бесплатно без ключа, либо добавить ключ DeepSeek / OpenRouter / OpenAI / Ollama."
        ));
    }

    let base = settings.llm_base_url.trim_end_matches('/');
    let url = format!("{base}/chat/completions");

    let client = reqwest::Client::new();
    let mut req = client.post(&url).json(&ChatRequest {
        model: settings.llm_model.clone(),
        messages,
        temperature: 0.2,
    });

    if !settings.llm_api_key.trim().is_empty() {
        req = req.bearer_auth(settings.llm_api_key.trim());
    }

    let resp = req.send().await?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err(anyhow!("Ошибка LLM API ({status}): {body}"));
    }

    let parsed: ChatResponse = resp.json().await?;
    let content = parsed
        .choices
        .into_iter()
        .next()
        .map(|c| c.message.content)
        .ok_or_else(|| anyhow!("Пустой ответ от LLM"))?;

    Ok(content)
}

pub async fn generate_summary(
    settings: &AppSettings,
    meeting: &Meeting,
    template_id: &str,
) -> Result<String> {
    let tpl = find_prompt(settings, template_id)?;

    let transcript = format_transcript_text(meeting);
    if transcript.trim().is_empty() {
        return Err(anyhow!("Расшифровка пуста."));
    }

    let messages = vec![
        ChatMessage {
            role: "system".into(),
            content: tpl.system_prompt.clone(),
        },
        ChatMessage {
            role: "user".into(),
            content: format!("Встреча: {}\n\nРасшифровка:\n{}", meeting.title, transcript),
        },
    ];

    call_openai_compatible(settings, messages).await
}

pub async fn ask_about_meetings(
    settings: &AppSettings,
    meetings: &[Meeting],
    question: &str,
) -> Result<String> {
    if question.trim().is_empty() {
        return Err(anyhow!("Введите вопрос."));
    }

    let mut context = String::new();
    for m in meetings.iter().take(10) {
        let tr = format_transcript_text(m);
        if tr.trim().is_empty() {
            continue;
        }
        context.push_str(&format!("\n=== Встреча: {} ({}) ===\n", m.title, m.created_at));
        if let Some(ref sum) = m.summary_md {
            context.push_str("Итоги:\n");
            context.push_str(sum);
            context.push('\n');
        }
        let trimmed: String = tr.chars().take(12_000).collect();
        context.push_str("Расшифровка:\n");
        context.push_str(&trimmed);
        context.push('\n');
    }

    if context.trim().is_empty() {
        return Err(anyhow!("Нет расшифрованных встреч для ответа на вопрос."));
    }

    let messages = vec![
        ChatMessage {
            role: "system".into(),
            content: "Ты — ассистент по архиву созвонов. Отвечай на вопросы пользователя строго по приведённым расшифровкам встреч, ссылаясь на конкретную встречу и цитаты. Если информации нет в расшифровках, так и скажи.".into(),
        },
        ChatMessage {
            role: "user".into(),
            content: format!("Контекст встреч:\n{context}\n\nВопрос пользователя: {question}"),
        },
    ];

    call_openai_compatible(settings, messages).await
}
