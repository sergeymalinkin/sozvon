# Sozvon (Созвон)

[English](README.md) · [Русский](README.ru.md)

[![GitHub Downloads](https://img.shields.io/github/downloads/sergeymalinkin/sozvon/total?label=Downloads&color=e03131)](https://github.com/sergeymalinkin/sozvon/releases/latest)
[![GitHub Stars](https://img.shields.io/github/stars/sergeymalinkin/sozvon?label=Stars&color=1f2937)](https://github.com/sergeymalinkin/sozvon)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)
[![Platform: Windows 10/11](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D6)](https://github.com/sergeymalinkin/sozvon/releases/latest)

**Bot-free, 100% local AI meeting recorder and `whisper.cpp` transcriber for Windows.**

Sozvon captures your microphone and system audio on two separate tracks via Windows WASAPI Loopback, transcribes everything offline on your machine, and keeps your archive on disk — without sending a bot into your call or uploading audio to third-party servers. Built with **Tauri 2 + Rust** (`~3.8 MB` installer, MIT license).

> Product page & comparison: [malinkin.pro/sozvon](https://malinkin.pro/sozvon/) · [Download latest `.exe`](https://github.com/sergeymalinkin/sozvon/releases/latest)

![Sozvon desktop UI](assets/sozvon-window.png)

*(The current desktop UI is in Russian; Whisper transcription supports `ru`, `en`, and `auto` language detection. English UI localization PRs are welcome!)*

## Why Sozvon (`v0.3.0`)

- **No bot in the call:** Captures audio directly from your Windows audio subsystem (`cpal` + WASAPI Loopback). Nothing joins your Zoom, Google Meet, Microsoft Teams, Telegram, or browser call.
- **No virtual audio cables:** Simultaneously records your microphone (`Me`) and speakers/headphones output (`Speaker`) into separate 16 kHz mono WAV tracks.
- **Acoustic echo deduplication (`v0.2.1`):** Taking a call without headphones? A built-in character-trigram filter (`±6s` sliding window) automatically drops speaker bleed picked up by your mic.
- **100% offline transcription (`whisper.cpp`):** On first setup, downloads the official `whisper-cli.exe` binary and your chosen GGUF model (`Small` ~488 MB, `Large v3 Turbo Q5` ~574 MB, or `Large v3 Turbo` ~1.62 GB).
- **Zero-dependency media import (`symphonia` + `ffmpeg` fallback):** Drag and drop `.wav`, `.mp3`, `.m4a`, `.mp4`, `.ogg`, or `.flac` files for built-in Rust decoding and resampling (falls back to `ffmpeg` in `PATH` for `.webm`/`.opus`/`.mkv`).
- **Local MCP server (`sozvon.exe --mcp`, `v0.3.0`):** Built-in stdio JSON-RPC MCP server (`list_meetings`, `search_meetings`, `get_meeting_transcript`, `get_meeting_summary`) so Claude Desktop, Cursor, or Antigravity can query your local archive with zero open ports. Copy the ready JSON snippet directly from Settings.
- **Connectors (`v0.3.0`):** Auto-export clean Markdown notes with YAML frontmatter to an **Obsidian** vault or local folder, or send minutes in 1 click (or automatically) to **Telegram**, **Webhook (`POST JSON`)**, or **Notion**.
- **Summaries without paid subscriptions:** Customize prompt templates, copy transcripts with a prompt in one click (with an optional timestamp toggle), or export to Markdown.
- **Bring Your Own Key (BYOK) or local Ollama:** Optionally configure any OpenAI-compatible endpoint (OpenAI, OpenRouter, DeepSeek, or local Ollama) for one-click meeting minutes and Q&A across a meeting or your entire archive.
- **Global hotkey & tray mode:** Toggle recording anytime with `Ctrl + Shift + R`. Closing the window during an active call minimizes Sozvon to the system tray without interrupting capture.
- **Local-only storage & zero telemetry:** Recordings and JSON transcripts stay in `%LOCALAPPDATA%\Sozvon` with instant full-text search.

## MCP Server for AI Agents

Point Claude Desktop, Cursor, or any stdio MCP client to your installed `sozvon.exe` (or click **Copy MCP Config** in **Settings**):

```json
{
  "mcpServers": {
    "sozvon": {
      "command": "C:\\path\\to\\sozvon.exe",
      "args": ["--mcp"]
    }
  }
}
```

The MCP server reads `%LOCALAPPDATA%\Sozvon` locally over `stdin`/`stdout` and never opens a port or connects to external servers.

## Honest Scope & Limitations

- **Windows 10/11 (x64) only:** macOS and Linux are not supported in `0.2.x`.
- **Two speaker tracks (`Me` / `Speaker`), not N-speaker diarization:** All remote participants on a call share the system audio track.
- **No cloud workspace or web share links:** Your archive lives strictly on one machine; share notes by copying Markdown.
- **Windows SmartScreen:** While code signing is pending, Windows may show a SmartScreen warning on first launch (*More info → Run anyway*). All releases are built transparently via GitHub Actions with published `SHA256SUMS.txt`.

## Download

Download the latest Windows installer (`_x64-setup.exe`) and verify checksums on [GitHub Releases](https://github.com/sergeymalinkin/sozvon/releases/latest).

## Build from Source

Prerequisites: [Node.js 22+](https://nodejs.org/) and [Rust stable](https://rustup.rs/) with MSVC Build Tools on Windows.

```bash
npm install
npm run tauri dev
```

Build the NSIS Windows installer:

```bash
npm run tauri build
```

## Contributing

Issues and pull requests are welcome — especially around English UI i18n, local speaker diarization, and hardware acceleration tuning for `whisper.cpp`.

If you find Sozvon useful, consider starring the repository — it helps others discover a lightweight, privacy-first alternative.

## License

[MIT](LICENSE) — free for personal and commercial use.

## Privacy Policy

Sozvon does not collect any telemetry, analytics, or user data. All audio recordings and transcripts stay 100% local on the user's machine (`%LOCALAPPDATA%\Sozvon`). Network requests occur only on explicit user action: downloading the official `whisper.cpp` binary from GitHub, downloading Whisper models from HuggingFace, sending transcript text to a user-configured OpenAI-compatible LLM endpoint, or triggering user-configured connectors (Webhook, Telegram Bot API, Notion API).

«Созвон» не собирает телеметрию, не использует трекеры и не отправляет аудиозаписи или расшифровки на внешние серверы. Сетевые запросы выполняются только по явному действию пользователя: скачивание официального `whisper.cpp` с GitHub, скачивание моделей Whisper с HuggingFace, отправка текста в LLM по собственному API-ключу пользователя или вызов настроенных пользователем коннекторов (Webhook, Telegram Bot API, Notion API).

## Code Signing Policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- **Committers & Reviewers:** Sergey Malinkin (`@sergeymalinkin`)
- **Approvers:** Sergey Malinkin (`@sergeymalinkin`)
- **Build & Release:** All official releases are built automatically from tagged commits in this repository via GitHub Actions (`.github/workflows/release.yml`).
