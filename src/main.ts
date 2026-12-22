import "./styles.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

interface TranscriptSegment {
  start_ms: number;
  end_ms: number;
  speaker: string;
  text: string;
}

interface Meeting {
  id: string;
  title: string;
  created_at: string;
  duration_sec: number;
  status: "recording" | "transcribing" | "ready" | "error";
  error_message: string | null;
  model_used: string | null;
  has_mic: boolean;
  has_sys: boolean;
  segments: TranscriptSegment[];
  summary_md: string | null;
}

interface AppSettings {
  model_id: string;
  language: string;
  record_mic: boolean;
  record_sys: boolean;
  preferred_mic: string;
  preferred_out: string;
  llm_base_url: string;
  llm_api_key: string;
  llm_model: string;
  export_folder: string;
  auto_export_md: boolean;
  webhook_url: string;
  webhook_secret: string;
  auto_send_webhook: boolean;
  telegram_bot_token: string;
  telegram_chat_id: string;
  auto_send_telegram: boolean;
  notion_token: string;
  notion_database_id: string;
  auto_send_notion: boolean;
}

interface McpConfigInfo {
  executable_path: string;
  config_json: string;
}

interface ConnectorNotice {
  message: string;
  is_error: boolean;
}

interface ModelInfo {
  id: string;
  label: string;
  size_hint: string;
  description: string;
  installed: boolean;
}

interface WhisperRuntimeStatus {
  binary_installed: boolean;
  binary_path: string;
  models: ModelInfo[];
}

interface RecordingStatus {
  is_recording: boolean;
  meeting_id: string | null;
  elapsed_sec: number;
  mic_level: number;
  sys_level: number;
  mic_active: boolean;
  sys_active: boolean;
}

interface AudioDevicesList {
  inputs: { name: string; is_default: boolean }[];
  outputs: { name: string; is_default: boolean }[];
}

interface PromptTemplate {
  id: string;
  label: string;
  description: string;
  system_prompt: string;
}

interface DownloadProgress {
  kind: string;
  target: string;
  downloaded: number;
  total: number;
  percent: number;
  message: string;
}

const state = {
  meetings: [] as Meeting[],
  selectedId: null as string | null,
  searchQuery: "",
  activeTab: "transcript" as "transcript" | "chat",
  selectedTemplate: "protocol",
  templates: [] as PromptTemplate[],
  settings: null as AppSettings | null,
  whisper: null as WhisperRuntimeStatus | null,
  devices: null as AudioDevicesList | null,
  dataDir: "",
  mcpConfig: null as McpConfigInfo | null,
  recording: {
    is_recording: false,
    meeting_id: null,
    elapsed_sec: 0,
    mic_level: 0,
    sys_level: 0,
    mic_active: false,
    sys_active: false,
  } as RecordingStatus,
  download: null as DownloadProgress | null,
  modal: null as null | "models" | "settings" | "prompts" | "feedback",
  includeTimestamps: true,
  busyAction: null as string | null,
  chatScope: "current" as "current" | "all",
  chatQuestion: "",
  chatAnswer: "",
  toast: "",
};

let toastTimer: number | null = null;
let pollTimer: number | null = null;

function showToast(msg: string) {
  state.toast = msg;
  renderToast();
  if (toastTimer) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    state.toast = "";
    renderToast();
  }, 3200);
}

function formatDuration(sec: number): string {
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
}

function formatMs(ms: number): string {
  return formatDuration(Math.floor(ms / 1000));
}

function formatDate(iso: string): string {
  try {
    const d = new Date(iso);
    return d.toLocaleString("ru-RU", {
      day: "2-digit",
      month: "2-digit",
      hour: "2-digit",
      minute: "2-digit",
    });
  } catch {
    return iso;
  }
}

function statusLabel(status: Meeting["status"]): string {
  switch (status) {
    case "recording":
      return "Идёт запись";
    case "transcribing":
      return "Расшифровка…";
    case "ready":
      return "Готово";
    case "error":
      return "Ошибка";
  }
}

function esc(s: string): string {
  return s
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function selectedMeeting(): Meeting | undefined {
  return state.meetings.find((m) => m.id === state.selectedId);
}

function isRuntimeReady(): boolean {
  if (!state.whisper || !state.settings) return false;
  if (!state.whisper.binary_installed) return false;
  const currentModel = state.whisper.models.find((m) => m.id === state.settings!.model_id);
  return Boolean(currentModel?.installed);
}

async function refreshMeetings() {
  state.meetings = await invoke<Meeting[]>("get_meetings", {
    query: state.searchQuery.trim() || null,
  });
  if (state.selectedId && !state.meetings.some((m) => m.id === state.selectedId)) {
    state.selectedId = state.meetings[0]?.id ?? null;
  }
  if (!state.selectedId && state.meetings.length > 0) {
    state.selectedId = state.meetings[0].id;
  }
  render();
}

async function bootstrap() {
  const [settings, whisper, templates, dataDir, devices] = await Promise.all([
    invoke<AppSettings>("get_settings"),
    invoke<WhisperRuntimeStatus>("get_whisper_status"),
    invoke<PromptTemplate[]>("get_prompt_templates"),
    invoke<string>("get_data_dir"),
    invoke<AudioDevicesList>("get_audio_devices").catch(() => ({ inputs: [], outputs: [] })),
  ]);

  state.settings = settings;
  state.whisper = whisper;
  state.templates = templates;
  state.dataDir = dataDir;
  state.devices = devices;

  await refreshMeetings();

  await listen<Meeting>("meeting-updated", (event) => {
    const updated = event.payload;
    const idx = state.meetings.findIndex((m) => m.id === updated.id);
    if (idx >= 0) {
      state.meetings[idx] = updated;
    } else {
      state.meetings.unshift(updated);
    }
    if (updated.status === "ready") {
      showToast(`Расшифровка готова: ${updated.title}`);
    } else if (updated.status === "error") {
      showToast(`Ошибка расшифровки: ${updated.error_message ?? "неизвестная"}`);
    }
    render();
  });

  await listen<DownloadProgress>("download-progress", (event) => {
    state.download = event.payload;
    renderDownloadBar();
  });

  await listen("shortcut-toggle-recording", () => {
    void handleToggleRecording();
  });

  await listen<ConnectorNotice>("connector-notice", (event) => {
    showToast(event.payload.message);
  });
}

function startRecordingPoll() {
  if (pollTimer) window.clearInterval(pollTimer);
  pollTimer = window.setInterval(async () => {
    try {
      state.recording = await invoke<RecordingStatus>("get_recording_status");
      updateRecordingWidgets();
      if (!state.recording.is_recording && pollTimer) {
        window.clearInterval(pollTimer);
        pollTimer = null;
      }
    } catch {
      // ignore
    }
  }, 150);
}

function updateRecordingWidgets() {
  const timerEl = document.getElementById("rec-timer");
  if (timerEl) timerEl.textContent = formatDuration(state.recording.elapsed_sec);

  const micEl = document.getElementById("meter-mic");
  if (micEl) {
    const pct = Math.min(100, Math.round(state.recording.mic_level * 280));
    micEl.style.width = `${pct}%`;
  }
  const sysEl = document.getElementById("meter-sys");
  if (sysEl) {
    const pct = Math.min(100, Math.round(state.recording.sys_level * 280));
    sysEl.style.width = `${pct}%`;
  }
}

async function handleToggleRecording() {
  try {
    if (state.recording.is_recording) {
      const m = await invoke<Meeting>("stop_recording");
      state.recording.is_recording = false;
      if (pollTimer) {
        window.clearInterval(pollTimer);
        pollTimer = null;
      }
      state.selectedId = m.id;
      await refreshMeetings();
      showToast("Запись остановлена. Запущена локальная расшифровка…");
    } else {
      const m = await invoke<Meeting>("start_recording");
      state.recording.is_recording = true;
      state.recording.meeting_id = m.id;
      state.recording.elapsed_sec = 0;
      state.selectedId = m.id;
      await refreshMeetings();
      startRecordingPoll();
      showToast("Запись началась (микрофон + системный звук)");
    }
  } catch (err) {
    showToast(`Ошибка: ${String(err)}`);
  }
}

async function handleImportFile() {
  try {
    state.busyAction = "import";
    render();
    const m = await invoke<Meeting | null>("import_audio_file");
    if (m) {
      state.selectedId = m.id;
      await refreshMeetings();
      showToast(`Файл «${m.title}» импортирован. Запущена расшифровка…`);
    }
  } catch (err) {
    showToast(`Ошибка импорта: ${String(err)}`);
  } finally {
    state.busyAction = null;
    render();
  }
}

async function handleOneClickSetup() {
  if (!state.whisper || !state.settings) return;
  try {
    state.busyAction = "setup";
    render();
    if (!state.whisper.binary_installed) {
      state.whisper = await invoke<WhisperRuntimeStatus>("install_whisper_binary");
    }
    const targetModel = state.settings.model_id || "small";
    const info = state.whisper.models.find((m) => m.id === targetModel);
    if (!info?.installed) {
      state.whisper = await invoke<WhisperRuntimeStatus>("install_whisper_model", {
        modelId: targetModel,
      });
    }
    state.download = null;
    showToast("Локальный движок и модель готовы к работе!");
  } catch (err) {
    showToast(`Ошибка установки: ${String(err)}`);
  } finally {
    state.busyAction = null;
    state.download = null;
    render();
  }
}

async function handleInstallBinary() {
  try {
    state.busyAction = "binary";
    render();
    state.whisper = await invoke<WhisperRuntimeStatus>("install_whisper_binary");
    showToast("Движок whisper.cpp установлен");
  } catch (err) {
    showToast(`Ошибка установки движка: ${String(err)}`);
  } finally {
    state.busyAction = null;
    state.download = null;
    render();
  }
}

async function handleInstallModel(modelId: string) {
  try {
    state.busyAction = `model:${modelId}`;
    render();
    state.whisper = await invoke<WhisperRuntimeStatus>("install_whisper_model", { modelId });
    if (state.settings) {
      state.settings.model_id = modelId;
      await invoke("update_settings", { settings: state.settings });
    }
    showToast(`Модель ${modelId} скачана и выбрана`);
  } catch (err) {
    showToast(`Ошибка скачивания модели: ${String(err)}`);
  } finally {
    state.busyAction = null;
    state.download = null;
    render();
  }
}

async function handleCopyWithPrompt(id: string) {
  try {
    const text = await invoke<string>("build_prompt_for_copy", {
      id,
      templateId: state.selectedTemplate,
    });
    await navigator.clipboard.writeText(text);
    showToast("Расшифровка с промптом скопирована — вставьте в любой чат (ChatGPT / DeepSeek / Claude)");
  } catch (err) {
    showToast(String(err));
  }
}

async function handleCopyMeeting(id: string) {
  try {
    const text = await invoke<string>("copy_meeting_text", {
      id,
      includeTimestamps: state.includeTimestamps,
    });
    await navigator.clipboard.writeText(text);
    showToast(
      state.includeTimestamps
        ? "Скопировано с таймкодами"
        : "Скопировано без таймкодов"
    );
  } catch (err) {
    showToast(String(err));
  }
}

async function openExternal(url: string) {
  try {
    await invoke("open_external_url", { url });
  } catch (err) {
    showToast(`Не удалось открыть ссылку: ${String(err)}`);
  }
}

type ConnectorKind = "export_meeting_md" | "send_meeting_telegram" | "send_meeting_webhook" | "send_meeting_notion";

async function handleSendConnector(command: ConnectorKind, id: string, busyKey: string) {
  try {
    state.busyAction = busyKey;
    render();
    const res = await invoke<string>(command, { id });
    showToast(
      command === "export_meeting_md" ? `Сохранено: ${res}` : res
    );
  } catch (err) {
    showToast(String(err));
  } finally {
    state.busyAction = null;
    render();
  }
}

async function handleGenerateSummary(id: string) {
  try {
    state.busyAction = "summarize";
    render();
    const updated = await invoke<Meeting>("summarize_meeting", {
      id,
      templateId: state.selectedTemplate,
    });
    const idx = state.meetings.findIndex((m) => m.id === updated.id);
    if (idx >= 0) state.meetings[idx] = updated;
    showToast("Протокол сгенерирован");
  } catch (err) {
    showToast(String(err));
  } finally {
    state.busyAction = null;
    render();
  }
}

async function handleAskQuestion() {
  const q = state.chatQuestion.trim();
  if (!q) return;
  try {
    state.busyAction = "ask";
    render();
    const answer = await invoke<string>("ask_meetings", {
      meetingId: state.chatScope === "current" ? state.selectedId : null,
      question: q,
    });
    state.chatAnswer = answer;
  } catch (err) {
    showToast(String(err));
  } finally {
    state.busyAction = null;
    render();
  }
}

function renderDownloadBar() {
  const host = document.getElementById("download-slot");
  if (!host) return;
  if (!state.download) {
    host.innerHTML = "";
    return;
  }
  const mbDone = (state.download.downloaded / (1024 * 1024)).toFixed(1);
  const mbTotal =
    state.download.total > 0 ? ` / ${(state.download.total / (1024 * 1024)).toFixed(0)} МБ` : "";
  host.innerHTML = `
    <div class="progress-banner">
      <span>${esc(state.download.message)} (${mbDone}${mbTotal})</span>
      <div class="progress-track">
        <div class="progress-fill" style="width:${state.download.percent}%"></div>
      </div>
      <strong>${state.download.percent}%</strong>
    </div>
  `;
}

function renderToast() {
  let el = document.getElementById("toast-el");
  if (!state.toast) {
    el?.remove();
    return;
  }
  if (!el) {
    el = document.createElement("div");
    el.id = "toast-el";
    el.className = "toast";
    document.body.appendChild(el);
  }
  el.textContent = state.toast;
}

function renderModal(): string {
  if (state.modal === "models" && state.whisper && state.settings) {
    const modelsHtml = state.whisper.models
      .map((m) => {
        const isSelected = state.settings!.model_id === m.id;
        const isBusy = state.busyAction === `model:${m.id}`;
        return `
          <div class="model-row">
            <div>
              <strong>${esc(m.label)} · ${esc(m.size_hint)}</strong>
              <p>${esc(m.description)}</p>
            </div>
            <div style="display:flex; gap:6px; align-items:center;">
              ${
                m.installed
                  ? `<button class="btn ${isSelected ? "btn-primary" : ""}" data-select-model="${esc(m.id)}">${
                      isSelected ? "Выбрана" : "Выбрать"
                    }</button>`
                  : `<button class="btn btn-primary" data-install-model="${esc(m.id)}" ${
                      state.busyAction ? "disabled" : ""
                    }>${isBusy ? "Скачиваю…" : "Скачать"}</button>`
              }
            </div>
          </div>
        `;
      })
      .join("");

    return `
      <div class="modal-backdrop" id="modal-backdrop">
        <div class="modal">
          <div class="modal-head">
            <h2>Локальный движок и модели Whisper</h2>
            <button class="btn" id="close-modal">Закрыть</button>
          </div>
          <div class="model-row">
            <div>
              <strong>Движок whisper.cpp (Windows x64)</strong>
              <p>${
                state.whisper.binary_installed
                  ? "Установлен и готов к локальной расшифровке."
                  : "Нужен для офлайн-расшифровки речи без отправки аудио в облако (~15 МБ)."
              }</p>
            </div>
            <button class="btn ${state.whisper.binary_installed ? "" : "btn-primary"}" id="btn-install-bin" ${
              state.busyAction ? "disabled" : ""
            }>${state.whisper.binary_installed ? "Переустановить" : "Установить"}</button>
          </div>
          <div style="margin:14px 0 8px; font-weight:600; font-size:13px;">Модели распознавания речи</div>
          ${modelsHtml}
        </div>
      </div>
    `;
  }

  if (state.modal === "settings" && state.settings) {
    const s = state.settings;
    const inOpts = [
      `<option value="">По умолчанию (системный)</option>`,
      ...(state.devices?.inputs ?? []).map(
        (d) =>
          `<option value="${esc(d.name)}" ${s.preferred_mic === d.name ? "selected" : ""}>${esc(
            d.name
          )}${d.is_default ? " ★" : ""}</option>`
      ),
    ].join("");

    const outOpts = [
      `<option value="">По умолчанию (системный)</option>`,
      ...(state.devices?.outputs ?? []).map(
        (d) =>
          `<option value="${esc(d.name)}" ${s.preferred_out === d.name ? "selected" : ""}>${esc(
            d.name
          )}${d.is_default ? " ★" : ""}</option>`
      ),
    ].join("");

    return `
      <div class="modal-backdrop" id="modal-backdrop">
        <div class="modal">
          <div class="modal-head">
            <h2>Настройки</h2>
            <button class="btn" id="close-modal">Закрыть</button>
          </div>

          <div class="field">
            <label>Источники записи</label>
            <div class="checkbox-row">
              <label><input type="checkbox" id="set-rec-mic" ${s.record_mic ? "checked" : ""}/> Микрофон («Я»)</label>
              <label><input type="checkbox" id="set-rec-sys" ${s.record_sys ? "checked" : ""}/> Системный звук («Собеседник»)</label>
            </div>
          </div>

          <div class="field">
            <label>Микрофон</label>
            <select id="set-mic">${inOpts}</select>
          </div>

          <div class="field">
            <label>Системный звук (наушники / колонки)</label>
            <select id="set-out">${outOpts}</select>
          </div>

          <div class="field">
            <label>Язык расшифровки</label>
            <select id="set-lang">
              <option value="ru" ${s.language === "ru" ? "selected" : ""}>Русский (быстрее и точнее)</option>
              <option value="auto" ${s.language === "auto" ? "selected" : ""}>Автоопределение</option>
              <option value="en" ${s.language === "en" ? "selected" : ""}>English</option>
            </select>
          </div>

          <hr style="border:none; border-top:1px solid var(--border); margin:16px 0;" />

          <div class="field">
            <label>ИИ для протоколов и чата (опционально, свой API-ключ)</label>
            <div style="display:flex; gap:6px; margin-bottom:8px; flex-wrap:wrap;">
              <button class="btn" type="button" data-preset="deepseek">DeepSeek</button>
              <button class="btn" type="button" data-preset="openrouter">OpenRouter</button>
              <button class="btn" type="button" data-preset="openai">OpenAI</button>
              <button class="btn" type="button" data-preset="ollama">Ollama (локально)</button>
            </div>
            <input type="text" id="set-llm-url" value="${esc(s.llm_base_url)}" placeholder="https://api.deepseek.com/v1" />
            <div class="field-hint">Любой OpenAI-совместимый URL. Без ключа всегда работает кнопка «Скопировать с промптом».</div>
          </div>

          <div class="field">
            <label>Модель LLM</label>
            <input type="text" id="set-llm-model" value="${esc(s.llm_model)}" placeholder="deepseek-chat" />
          </div>

          <div class="field">
            <label>API-ключ (хранится только локально на вашем ПК)</label>
            <input type="password" id="set-llm-key" value="${esc(s.llm_api_key)}" placeholder="sk-..." />
          </div>

          <hr style="border:none; border-top:1px solid var(--border); margin:16px 0;" />

          <div class="section-heading">Интеграции и коннекторы</div>

          <div class="connector-box">
            <div class="connector-head">
              <div>
                <strong>Локальный MCP-сервер (Claude, Cursor, Antigravity)</strong>
                <div class="field-hint">Читает ваши встречи локально через stdio без открытия портов.</div>
              </div>
              <button class="btn" type="button" id="btn-copy-mcp">Скопировать конфиг MCP</button>
            </div>
            ${
              state.mcpConfig
                ? `<pre class="mcp-code">${esc(state.mcpConfig.config_json)}</pre>`
                : ""
            }
          </div>

          <div class="connector-box">
            <div class="field" style="margin-bottom:8px;">
              <label>Obsidian / папка Markdown-заметок</label>
              <div style="display:flex; gap:6px;">
                <input type="text" id="set-export-folder" value="${esc(s.export_folder)}" placeholder="C:\\Users\\...\\Obsidian\\Meetings" style="flex:1;" />
                <button class="btn" type="button" id="btn-pick-folder">Выбрать…</button>
              </div>
            </div>
            <div class="checkbox-row">
              <label><input type="checkbox" id="set-auto-md" ${s.auto_export_md ? "checked" : ""}/> Автоэкспорт .md после расшифровки и протокола</label>
            </div>
          </div>

          <div class="connector-box">
            <div class="field" style="margin-bottom:8px;">
              <label>Webhook (POST JSON в n8n, Make, CRM)</label>
              <input type="text" id="set-webhook-url" value="${esc(s.webhook_url)}" placeholder="https://example.com/webhook/sozvon" />
            </div>
            <div class="field" style="margin-bottom:8px;">
              <label>Секрет заголовка X-Sozvon-Secret (опционально)</label>
              <input type="password" id="set-webhook-secret" value="${esc(s.webhook_secret)}" placeholder="secret-token" />
            </div>
            <div class="checkbox-row">
              <label><input type="checkbox" id="set-auto-webhook" ${s.auto_send_webhook ? "checked" : ""}/> Автоотправка на Webhook</label>
            </div>
          </div>

          <div class="connector-box">
            <div class="field" style="margin-bottom:8px;">
              <label>Telegram Bot Token</label>
              <input type="password" id="set-tg-token" value="${esc(s.telegram_bot_token)}" placeholder="123456:ABC-..." />
            </div>
            <div class="field" style="margin-bottom:8px;">
              <label>Telegram Chat ID</label>
              <input type="text" id="set-tg-chat" value="${esc(s.telegram_chat_id)}" placeholder="-1001234567890 или ваш ID" />
            </div>
            <div class="checkbox-row">
              <label><input type="checkbox" id="set-auto-tg" ${s.auto_send_telegram ? "checked" : ""}/> Автоотправка итогов в Telegram</label>
            </div>
          </div>

          <div class="connector-box">
            <div class="field" style="margin-bottom:8px;">
              <label>Notion Integration Token</label>
              <input type="password" id="set-notion-token" value="${esc(s.notion_token)}" placeholder="ntn_..." />
            </div>
            <div class="field" style="margin-bottom:8px;">
              <label>Notion Database ID или ссылка на базу</label>
              <input type="text" id="set-notion-db" value="${esc(s.notion_database_id)}" placeholder="https://www.notion.so/... или 32-символьный ID" />
            </div>
            <div class="checkbox-row">
              <label><input type="checkbox" id="set-auto-notion" ${s.auto_send_notion ? "checked" : ""}/> Автоотправка в базу Notion</label>
            </div>
          </div>

          <div class="field-hint" style="margin-bottom:14px;">
            Папка данных: <code>${esc(state.dataDir)}</code>
          </div>

          <div style="display:flex; justify-content:flex-end; gap:8px;">
            <button class="btn" id="cancel-settings">Отмена</button>
            <button class="btn btn-primary" id="save-settings">Сохранить</button>
          </div>
        </div>
      </div>
    `;
  }

  if (state.modal === "prompts") {
    const cards = state.templates
      .map(
        (t, idx) => `
        <div class="prompt-card" data-prompt-idx="${idx}">
          <div style="display:flex; gap:8px; align-items:center; margin-bottom:6px;">
            <input type="text" class="prompt-label" value="${esc(t.label)}" placeholder="Название шаблона" style="flex:1; font-weight:600;" />
            ${
              state.templates.length > 1
                ? `<button class="btn btn-danger" type="button" data-del-prompt="${idx}">Удалить</button>`
                : ""
            }
          </div>
          <textarea class="prompt-body" placeholder="Инструкция для ИИ…">${esc(t.system_prompt)}</textarea>
        </div>
      `
      )
      .join("");

    return `
      <div class="modal-backdrop" id="modal-backdrop">
        <div class="modal" style="max-width:660px;">
          <div class="modal-head">
            <h2>Свои промпты для протоколов</h2>
            <button class="btn" id="close-modal">Закрыть</button>
          </div>
          <p style="font-size:12.5px; color:var(--muted); margin-bottom:14px;">
            Эти шаблоны используются и для бесплатной кнопки «Скопировать с промптом», и для генерации по API-ключу.
          </p>
          <div id="prompts-editor-list">${cards}</div>
          <div style="display:flex; justify-content:space-between; align-items:center; margin-top:12px;">
            <button class="btn" type="button" id="btn-add-prompt">+ Добавить шаблон</button>
            <div style="display:flex; gap:8px;">
              <button class="btn" type="button" id="cancel-prompts">Отмена</button>
              <button class="btn btn-primary" type="button" id="save-prompts">Сохранить промпты</button>
            </div>
          </div>
        </div>
      </div>
    `;
  }

  if (state.modal === "feedback") {
    return `
      <div class="modal-backdrop" id="modal-backdrop">
        <div class="modal">
          <div class="modal-head">
            <h2>Обратная связь и идеи</h2>
            <button class="btn" id="close-modal">Закрыть</button>
          </div>
          <p style="font-size:13px; color:var(--muted); margin-bottom:14px;">
            «Созвон» развивается по реальным запросам пользователей. Напишите, чего не хватает или что работает неудобно — всё читаю лично.
          </p>

          <div class="feedback-card">
            <div>
              <strong>Написать в Telegram</strong>
              <p>Быстрый способ предложить идею или рассказать о проблеме (@svmalinkin).</p>
            </div>
            <button class="btn btn-primary" id="btn-fb-tg">Открыть Telegram</button>
          </div>

          <div class="feedback-card">
            <div>
              <strong>Идея или баг на GitHub</strong>
              <p>Публичный список задач и улучшений проекта sergeymalinkin/sozvon.</p>
            </div>
            <button class="btn" id="btn-fb-gh">Открыть GitHub</button>
          </div>

          <div class="feedback-card">
            <div>
              <strong>Страница проекта на malinkin.pro</strong>
              <p>Обновления, инструкция и другие бесплатные инструменты.</p>
            </div>
            <button class="btn" id="btn-fb-site">Открыть сайт</button>
          </div>

          <div style="display:flex; justify-content:space-between; align-items:center; margin-top:14px; font-size:12px; color:var(--muted);">
            <span>Версия: Созвон v0.3.0 · Модель: ${esc(state.settings?.model_id ?? "—")}</span>
            <button class="btn" id="btn-fb-copy-diag">Скопировать инфо о версии</button>
          </div>
        </div>
      </div>
    `;
  }

  return "";
}

function renderMainContent(): string {
  const m = selectedMeeting();
  if (!m) {
    return `
      <div class="empty-state">
        <h1>Созвон — тихий конспект ваших встреч</h1>
        <p>
          Нажмите «Начать запись» перед звонком в Zoom, Telegram, Яндекс Телемост или Google Meet.
          Никаких ботов в звонке и никакой отправки аудио в чужое облако.
        </p>
        <button class="btn btn-primary" id="btn-empty-start" style="padding:10px 20px; font-size:14px;">
          Начать первый созвон
        </button>
        <div class="feature-grid">
          <div class="feature-card">
            <strong>Две дорожки автоматически</strong>
            <span>Микрофон пишется как «Я», системный звук — как «Собеседник». Без виртуальных кабелей.</span>
          </div>
          <div class="feature-card">
            <strong>100% локально на Whisper</strong>
            <span>Аудио и расшифровки остаются только на вашем компьютере.</span>
          </div>
          <div class="feature-card">
            <strong>Протокол без API-ключа</strong>
            <span>Скопируйте расшифровку с готовым бизнес-промптом в 1 клик.</span>
          </div>
          <div class="feature-card">
            <strong>Архив и чат по встречам</strong>
            <span>Поиск по всем созвонам, а со своим ключом — ИИ-итоги и ответы по базе.</span>
          </div>
        </div>
      </div>
    `;
  }

  const tplOptions = state.templates
    .map(
      (t) =>
        `<option value="${esc(t.id)}" ${t.id === state.selectedTemplate ? "selected" : ""}>${esc(
          t.label
        )}</option>`
    )
    .join("");

  const segmentsHtml =
    m.segments.length === 0
      ? `<div style="color:var(--muted); padding:16px 4px;">${
          m.status === "recording"
            ? "Идёт запись. После остановки появится расшифровка."
            : m.status === "transcribing"
              ? "Локальная расшифровка через whisper.cpp… Это может занять от нескольких секунд до пары минут."
              : "Речь не обнаружена или расшифровка пуста."
        }</div>`
      : `<div class="segments">${m.segments
          .map(
            (seg) => `
          <div class="segment">
            <span class="seg-time">${formatMs(seg.start_ms)}</span>
            <span class="seg-speaker ${
              seg.speaker === "Я" ? "me" : seg.speaker === "Собеседник" ? "other" : "file"
            }">${esc(seg.speaker)}</span>
            <span class="seg-text">${esc(seg.text)}</span>
          </div>
        `
          )
          .join("")}</div>`;

  const chatHtml = `
    <div class="chat-box">
      <div class="toolbar">
        <label style="font-size:12.5px; color:var(--muted);">Искать ответ:</label>
        <select id="chat-scope">
          <option value="current" ${state.chatScope === "current" ? "selected" : ""}>По этой встрече</option>
          <option value="all" ${state.chatScope === "all" ? "selected" : ""}>По всем созвонам (до 10 последних)</option>
        </select>
      </div>
      <div class="chat-form">
        <input type="text" id="chat-input" value="${esc(
          state.chatQuestion
        )}" placeholder="Например: о каком бюджете и сроках мы договорились?" />
        <button class="btn btn-primary" id="btn-ask" ${state.busyAction === "ask" ? "disabled" : ""}>
          ${state.busyAction === "ask" ? "Думаю…" : "Спросить"}
        </button>
      </div>
      ${
        state.chatAnswer
          ? `<div class="chat-answer">${esc(state.chatAnswer)}</div>`
          : `<div style="font-size:12.5px; color:var(--muted);">Для чата внутри приложения нужен свой API-ключ в Настройках (DeepSeek / OpenRouter / OpenAI / локальная Ollama).</div>`
      }
    </div>
  `;

  return `
    <div class="meeting-header">
      <div style="flex:1; min-width:0;">
        <input class="title-input" id="meeting-title-input" value="${esc(m.title)}" />
        <div class="meeting-submeta">
          <span class="badge ${m.status}">${statusLabel(m.status)}</span>
          <span>${formatDate(m.created_at)}</span>
          <span>· ${formatDuration(m.duration_sec)}</span>
          ${m.model_used ? `<span>· Whisper ${esc(m.model_used)}</span>` : ""}
        </div>
      </div>
      <div class="header-actions">
        <button class="btn btn-copy-red" id="btn-copy-meeting" ${
          m.segments.length === 0 ? "disabled" : ""
        }>Копировать</button>
        <label class="ts-toggle" title="Включать или убирать [00:00] при копировании">
          <input type="checkbox" id="chk-timestamps" ${state.includeTimestamps ? "checked" : ""} />
          <span>Таймкоды</span>
        </label>
        <button class="btn" id="btn-retranscribe" ${
          m.status === "recording" || m.status === "transcribing" ? "disabled" : ""
        }>Перерасшифровать</button>
        <button class="btn btn-danger" id="btn-delete-meeting">Удалить</button>
      </div>
    </div>

    ${
      m.error_message
        ? `<div class="error-box"><strong>Ошибка:</strong> ${esc(m.error_message)}</div>`
        : ""
    }

    <div class="card">
      <div class="card-head">
        <div class="card-title">Итоги и протокол</div>
        <div class="toolbar">
          <select id="tpl-select">${tplOptions}</select>
          <button class="btn" id="btn-edit-prompts" title="Редактировать и добавлять свои промпты">Промпты</button>
          <button class="btn" id="btn-copy-prompt" ${m.segments.length === 0 ? "disabled" : ""}>
            Скопировать с промптом
          </button>
          <button class="btn btn-primary" id="btn-gen-summary" ${
            m.segments.length === 0 || state.busyAction === "summarize" ? "disabled" : ""
          }>
            ${state.busyAction === "summarize" ? "Генерирую…" : "Сделать ИИ-протокол"}
          </button>
        </div>
      </div>
      ${
        m.summary_md
          ? `<div class="summary-body">${esc(m.summary_md)}</div>`
          : `<div style="font-size:12.5px; color:var(--muted);">Нажмите «Скопировать с промптом», чтобы бесплатно вставить расшифровку в свой ChatGPT/DeepSeek/Claude, или добавьте API-ключ в Настройках для генерации в 1 клик.</div>`
      }
      <div class="connector-actions">
        <span class="connector-actions-label">Отправить:</span>
        <button class="btn" id="btn-send-md" ${m.segments.length === 0 || state.busyAction ? "disabled" : ""}>
          ${state.busyAction === "conn:md" ? "Сохраняю…" : "В папку .md"}
        </button>
        <button class="btn" id="btn-send-tg" ${m.segments.length === 0 || state.busyAction ? "disabled" : ""}>
          ${state.busyAction === "conn:tg" ? "Шлю в TG…" : "Telegram"}
        </button>
        <button class="btn" id="btn-send-webhook" ${m.segments.length === 0 || state.busyAction ? "disabled" : ""}>
          ${state.busyAction === "conn:wh" ? "Отправляю…" : "Webhook"}
        </button>
        <button class="btn" id="btn-send-notion" ${m.segments.length === 0 || state.busyAction ? "disabled" : ""}>
          ${state.busyAction === "conn:notion" ? "Шлю в Notion…" : "Notion"}
        </button>
      </div>
    </div>

    <div class="tabs">
      <button class="tab ${state.activeTab === "transcript" ? "active" : ""}" data-tab="transcript">
        Расшифровка (${m.segments.length})
      </button>
      <button class="tab ${state.activeTab === "chat" ? "active" : ""}" data-tab="chat">
        Вопросы по встрече
      </button>
    </div>

    ${state.activeTab === "transcript" ? segmentsHtml : chatHtml}
  `;
}

function render() {
  const app = document.getElementById("app");
  if (!app) return;

  const listHtml =
    state.meetings.length === 0
      ? `<div style="padding:18px 12px; font-size:12.5px; color:var(--sidebar-muted); text-align:center;">Пока нет созвонов</div>`
      : state.meetings
          .map(
            (m) => `
          <div class="meeting-item ${m.id === state.selectedId ? "active" : ""}" data-meeting-id="${esc(
              m.id
            )}">
            <div class="meeting-item-title">${esc(m.title)}</div>
            <div class="meeting-item-meta">
              <span>${formatDate(m.created_at)} · ${formatDuration(m.duration_sec)}</span>
              <span>${statusLabel(m.status)}</span>
            </div>
          </div>
        `
          )
          .join("");

  const needSetup = state.whisper && state.settings && !isRuntimeReady();

  app.innerHTML = `
    <div class="layout">
      <aside class="sidebar">
        <div class="brand">
          <div class="brand-title">
            <span class="brand-dot"></span>
            <span>Созвон</span>
          </div>
          <span class="brand-tag">локально</span>
        </div>

        <div class="record-box">
          <button class="btn-record ${state.recording.is_recording ? "recording" : ""}" id="btn-record">
            ${
              state.recording.is_recording
                ? `<span class="rec-pulse"></span><span>Остановить · <span id="rec-timer">${formatDuration(
                    state.recording.elapsed_sec
                  )}</span></span>`
                : `<span>● Начать запись</span>`
            }
          </button>
          <button class="btn-import" id="btn-import-file" ${state.busyAction === "import" ? "disabled" : ""}>
            ${state.busyAction === "import" ? "Конвертирую файл…" : "+ Импорт аудио / видео файла"}
          </button>
          <div class="hotkey-hint">Горячая клавиша: Ctrl + Shift + R</div>
          ${
            state.recording.is_recording
              ? `
            <div class="meters">
              <div class="meter-row">
                <span>Я (микр.)</span>
                <div class="meter-bar"><div class="meter-fill" id="meter-mic"></div></div>
              </div>
              <div class="meter-row">
                <span>Собеседник</span>
                <div class="meter-bar"><div class="meter-fill sys" id="meter-sys"></div></div>
              </div>
            </div>
          `
              : ""
          }
        </div>

        <div class="search-wrap">
          <input class="search-input" id="search-input" type="text" value="${esc(
            state.searchQuery
          )}" placeholder="Поиск по встречам и тексту…" />
        </div>

        <div class="meeting-list">${listHtml}</div>

        <div class="sidebar-footer">
          <div class="footer-btns">
            <button class="btn-side" id="btn-open-models">Движок и модели</button>
            <button class="btn-side" id="btn-open-settings">Настройки</button>
          </div>
          <button class="btn-side-feedback" id="btn-open-feedback">Обратная связь / Идеи</button>
          <div class="footer-credit">Сделано для malinkin.pro · без облака</div>
        </div>
      </aside>

      <main class="main">
        ${
          needSetup
            ? `
          <div class="setup-banner">
            <span>Чтобы расшифровывать встречи локально, один раз скачайте движок <strong>whisper.cpp</strong> и модель распознавания (~500 МБ).</span>
            <button class="btn btn-primary" id="btn-quick-setup" ${
              state.busyAction === "setup" ? "disabled" : ""
            }>${state.busyAction === "setup" ? "Устанавливаю…" : "Установить в 1 клик"}</button>
          </div>
        `
            : ""
        }
        <div id="download-slot"></div>
        <div class="content">${renderMainContent()}</div>
      </main>
    </div>
    ${renderModal()}
  `;

  renderDownloadBar();
  bindEvents();
}

function bindEvents() {
  document.getElementById("btn-record")?.addEventListener("click", handleToggleRecording);
  document.getElementById("btn-import-file")?.addEventListener("click", handleImportFile);
  document.getElementById("btn-empty-start")?.addEventListener("click", handleToggleRecording);
  document.getElementById("btn-quick-setup")?.addEventListener("click", handleOneClickSetup);

  document.getElementById("btn-open-models")?.addEventListener("click", () => {
    state.modal = "models";
    render();
  });
  document.getElementById("btn-open-feedback")?.addEventListener("click", () => {
    state.modal = "feedback";
    render();
  });
  document.getElementById("btn-open-settings")?.addEventListener("click", async () => {
    const [devices, mcpConfig] = await Promise.all([
      invoke<AudioDevicesList>("get_audio_devices").catch(() => ({
        inputs: [],
        outputs: [],
      })),
      invoke<McpConfigInfo>("get_mcp_config").catch(() => null),
    ]);
    state.devices = devices;
    state.mcpConfig = mcpConfig;
    state.modal = "settings";
    render();
  });

  const searchInput = document.getElementById("search-input") as HTMLInputElement | null;
  searchInput?.addEventListener("input", () => {
    state.searchQuery = searchInput.value;
    void refreshMeetings();
  });

  document.querySelectorAll<HTMLElement>("[data-meeting-id]").forEach((el) => {
    el.addEventListener("click", () => {
      state.selectedId = el.dataset.meetingId ?? null;
      state.chatAnswer = "";
      render();
    });
  });

  const m = selectedMeeting();
  if (m) {
    const titleInput = document.getElementById("meeting-title-input") as HTMLInputElement | null;
    titleInput?.addEventListener("blur", async () => {
      if (titleInput.value.trim() && titleInput.value.trim() !== m.title) {
        const updated = await invoke<Meeting>("rename_meeting", {
          id: m.id,
          title: titleInput.value.trim(),
        });
        const idx = state.meetings.findIndex((x) => x.id === updated.id);
        if (idx >= 0) state.meetings[idx] = updated;
        render();
      }
    });

    document.getElementById("btn-retranscribe")?.addEventListener("click", async () => {
      try {
        const updated = await invoke<Meeting>("retranscribe_meeting", { id: m.id });
        const idx = state.meetings.findIndex((x) => x.id === updated.id);
        if (idx >= 0) state.meetings[idx] = updated;
        render();
        showToast("Запущена повторная расшифровка…");
      } catch (err) {
        showToast(String(err));
      }
    });

    document.getElementById("btn-copy-meeting")?.addEventListener("click", () => handleCopyMeeting(m.id));
    const chkTs = document.getElementById("chk-timestamps") as HTMLInputElement | null;
    chkTs?.addEventListener("change", () => {
      state.includeTimestamps = chkTs.checked;
    });
    document.getElementById("btn-delete-meeting")?.addEventListener("click", async () => {
      if (!confirm(`Удалить созвон «${m.title}» и его аудиозаписи?`)) return;
      await invoke("remove_meeting", { id: m.id });
      state.selectedId = null;
      await refreshMeetings();
      showToast("Встреча удалена");
    });

    const tplSelect = document.getElementById("tpl-select") as HTMLSelectElement | null;
    tplSelect?.addEventListener("change", () => {
      state.selectedTemplate = tplSelect.value;
    });

    document.getElementById("btn-edit-prompts")?.addEventListener("click", () => {
      state.modal = "prompts";
      render();
    });

    document.getElementById("btn-copy-prompt")?.addEventListener("click", () => handleCopyWithPrompt(m.id));
    document.getElementById("btn-gen-summary")?.addEventListener("click", () => handleGenerateSummary(m.id));
    document.getElementById("btn-send-md")?.addEventListener("click", () => handleSendConnector("export_meeting_md", m.id, "conn:md"));
    document.getElementById("btn-send-tg")?.addEventListener("click", () => handleSendConnector("send_meeting_telegram", m.id, "conn:tg"));
    document.getElementById("btn-send-webhook")?.addEventListener("click", () => handleSendConnector("send_meeting_webhook", m.id, "conn:wh"));
    document.getElementById("btn-send-notion")?.addEventListener("click", () => handleSendConnector("send_meeting_notion", m.id, "conn:notion"));

    document.querySelectorAll<HTMLElement>("[data-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        state.activeTab = btn.dataset.tab as "transcript" | "chat";
        render();
      });
    });

    const chatScope = document.getElementById("chat-scope") as HTMLSelectElement | null;
    chatScope?.addEventListener("change", () => {
      state.chatScope = chatScope.value as "current" | "all";
    });

    const chatInput = document.getElementById("chat-input") as HTMLInputElement | null;
    chatInput?.addEventListener("input", () => {
      state.chatQuestion = chatInput.value;
    });
    chatInput?.addEventListener("keydown", (e) => {
      if (e.key === "Enter") void handleAskQuestion();
    });
    document.getElementById("btn-ask")?.addEventListener("click", handleAskQuestion);
  }

  // Modal bindings
  document.getElementById("close-modal")?.addEventListener("click", () => {
    state.modal = null;
    render();
  });
  document.getElementById("cancel-settings")?.addEventListener("click", () => {
    state.modal = null;
    render();
  });
  document.getElementById("cancel-prompts")?.addEventListener("click", () => {
    state.modal = null;
    render();
  });

  const readPromptsFromDom = (): PromptTemplate[] => {
    const cards = Array.from(document.querySelectorAll<HTMLElement>("[data-prompt-idx]"));
    return cards
      .map((card, i) => {
        const label = (card.querySelector(".prompt-label") as HTMLInputElement)?.value.trim() || `Шаблон ${i + 1}`;
        const body = (card.querySelector(".prompt-body") as HTMLTextAreaElement)?.value.trim() || "";
        const prev = state.templates[i];
        return {
          id: prev?.id || `custom_${Date.now()}_${i}`,
          label,
          description: prev?.description || "",
          system_prompt: body,
        };
      })
      .filter((p) => p.system_prompt.length > 0);
  };

  document.getElementById("btn-add-prompt")?.addEventListener("click", () => {
    const current = readPromptsFromDom();
    state.templates = [
      ...current,
      {
        id: `custom_${Date.now()}`,
        label: "Новый шаблон",
        description: "",
        system_prompt: "Сделай разбор встречи по следующим пунктам:\n1. ...\n2. ...\n",
      },
    ];
    render();
  });

  document.querySelectorAll<HTMLElement>("[data-del-prompt]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const idx = Number(btn.dataset.delPrompt);
      const current = readPromptsFromDom();
      current.splice(idx, 1);
      if (current.length > 0) {
        state.templates = current;
      }
      render();
    });
  });

  document.getElementById("save-prompts")?.addEventListener("click", async () => {
    try {
      const updated = readPromptsFromDom();
      const saved = await invoke<PromptTemplate[]>("save_prompts", { prompts: updated });
      state.templates = saved;
      if (!saved.some((t) => t.id === state.selectedTemplate)) {
        state.selectedTemplate = saved[0]?.id ?? "protocol";
      }
      state.modal = null;
      showToast("Промпты сохранены");
      render();
    } catch (err) {
      showToast(`Ошибка сохранения промптов: ${String(err)}`);
    }
  });
  document.getElementById("modal-backdrop")?.addEventListener("click", (e) => {
    if (e.target === e.currentTarget) {
      state.modal = null;
      render();
    }
  });

  document.getElementById("btn-install-bin")?.addEventListener("click", handleInstallBinary);

  document.getElementById("btn-fb-tg")?.addEventListener("click", () =>
    openExternal("https://t.me/svmalinkin")
  );
  document.getElementById("btn-fb-gh")?.addEventListener("click", () =>
    openExternal("https://github.com/sergeymalinkin/sozvon/issues/new")
  );
  document.getElementById("btn-fb-site")?.addEventListener("click", () =>
    openExternal("https://malinkin.pro/projects/#sozvon")
  );
  document.getElementById("btn-fb-copy-diag")?.addEventListener("click", async () => {
    const info = `Созвон v0.3.0 | Модель: ${state.settings?.model_id ?? "—"} | Язык: ${
      state.settings?.language ?? "—"
    } | Микр: ${state.settings?.record_mic ? "да" : "нет"} | Сист: ${
      state.settings?.record_sys ? "да" : "нет"
    }`;
    await navigator.clipboard.writeText(info);
    showToast("Информация о версии скопирована");
  });

  document.getElementById("btn-copy-mcp")?.addEventListener("click", async () => {
    const cfg = state.mcpConfig ?? (await invoke<McpConfigInfo>("get_mcp_config").catch(() => null));
    if (!cfg) {
      showToast("Не удалось сформировать конфиг MCP");
      return;
    }
    state.mcpConfig = cfg;
    await navigator.clipboard.writeText(cfg.config_json);
    showToast("JSON-конфиг MCP скопирован в буфер");
  });

  document.getElementById("btn-pick-folder")?.addEventListener("click", async () => {
    try {
      const picked = await invoke<string | null>("pick_export_folder");
      if (picked) {
        const input = document.getElementById("set-export-folder") as HTMLInputElement | null;
        if (input) input.value = picked;
      }
    } catch (err) {
      showToast(String(err));
    }
  });

  document.querySelectorAll<HTMLElement>("[data-install-model]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const id = btn.dataset.installModel!;
      void handleInstallModel(id);
    });
  });

  document.querySelectorAll<HTMLElement>("[data-select-model]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      if (!state.settings) return;
      state.settings.model_id = btn.dataset.selectModel!;
      await invoke("update_settings", { settings: state.settings });
      showToast(`Выбрана модель ${state.settings.model_id}`);
      render();
    });
  });

  document.querySelectorAll<HTMLElement>("[data-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const urlEl = document.getElementById("set-llm-url") as HTMLInputElement | null;
      const modelEl = document.getElementById("set-llm-model") as HTMLInputElement | null;
      if (!urlEl || !modelEl) return;
      const p = btn.dataset.preset;
      if (p === "deepseek") {
        urlEl.value = "https://api.deepseek.com/v1";
        modelEl.value = "deepseek-chat";
      } else if (p === "openrouter") {
        urlEl.value = "https://openrouter.ai/api/v1";
        modelEl.value = "anthropic/claude-3.5-sonnet";
      } else if (p === "openai") {
        urlEl.value = "https://api.openai.com/v1";
        modelEl.value = "gpt-4o-mini";
      } else if (p === "ollama") {
        urlEl.value = "http://127.0.0.1:11434/v1";
        modelEl.value = "qwen2.5:7b";
      }
    });
  });

  document.getElementById("save-settings")?.addEventListener("click", async () => {
    if (!state.settings) return;
    const updated: AppSettings = {
      ...state.settings,
      record_mic: (document.getElementById("set-rec-mic") as HTMLInputElement).checked,
      record_sys: (document.getElementById("set-rec-sys") as HTMLInputElement).checked,
      preferred_mic: (document.getElementById("set-mic") as HTMLSelectElement).value,
      preferred_out: (document.getElementById("set-out") as HTMLSelectElement).value,
      language: (document.getElementById("set-lang") as HTMLSelectElement).value,
      llm_base_url: (document.getElementById("set-llm-url") as HTMLInputElement).value.trim(),
      llm_model: (document.getElementById("set-llm-model") as HTMLInputElement).value.trim(),
      llm_api_key: (document.getElementById("set-llm-key") as HTMLInputElement).value.trim(),
      export_folder: (document.getElementById("set-export-folder") as HTMLInputElement).value.trim(),
      auto_export_md: (document.getElementById("set-auto-md") as HTMLInputElement).checked,
      webhook_url: (document.getElementById("set-webhook-url") as HTMLInputElement).value.trim(),
      webhook_secret: (document.getElementById("set-webhook-secret") as HTMLInputElement).value.trim(),
      auto_send_webhook: (document.getElementById("set-auto-webhook") as HTMLInputElement).checked,
      telegram_bot_token: (document.getElementById("set-tg-token") as HTMLInputElement).value.trim(),
      telegram_chat_id: (document.getElementById("set-tg-chat") as HTMLInputElement).value.trim(),
      auto_send_telegram: (document.getElementById("set-auto-tg") as HTMLInputElement).checked,
      notion_token: (document.getElementById("set-notion-token") as HTMLInputElement).value.trim(),
      notion_database_id: (document.getElementById("set-notion-db") as HTMLInputElement).value.trim(),
      auto_send_notion: (document.getElementById("set-auto-notion") as HTMLInputElement).checked,
    };
    state.settings = await invoke<AppSettings>("update_settings", { settings: updated });
    state.modal = null;
    showToast("Настройки сохранены");
    render();
  });
}

void bootstrap();
