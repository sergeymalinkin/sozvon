# Созвон

[English](README.md) · [Русский](README.ru.md)

[![GitHub Downloads](https://img.shields.io/github/downloads/sergeymalinkin/sozvon/total?label=%D0%A1%D0%BA%D0%B0%D1%87%D0%B8%D0%B2%D0%B0%D0%BD%D0%B8%D0%B9&color=e03131)](https://github.com/sergeymalinkin/sozvon/releases/latest)
[![GitHub Stars](https://img.shields.io/github/stars/sergeymalinkin/sozvon?label=%D0%97%D0%B2%D1%91%D0%B7%D0%B4&color=1f2937)](https://github.com/sergeymalinkin/sozvon)
[![License: MIT](https://img.shields.io/badge/License-MIT-green.svg)](LICENSE)
[![Platform: Windows 10/11](https://img.shields.io/badge/Platform-Windows%2010%2F11-0078D6)](https://github.com/sergeymalinkin/sozvon/releases/latest)

Локальное десктоп-приложение для записи, расшифровки и разбора встреч на Windows.
Работает без бота в звонке и без отправки аудио на чужие серверы.

Бесплатный open-source инструмент от [malinkin.pro](https://malinkin.pro/sozvon/).

![Окно программы Созвон](assets/sozvon-window.png)

## Возможности (v0.3.0)

- **Запись в 1 клик (Windows WASAPI Loopback + микрофон):** пишет одновременно ваш голос (`Я`) и системный звук (`Собеседник`) из Zoom, Telegram, Яндекс Телемоста, Google Meet и любого другого приложения — без виртуальных кабелей и без бота в комнате.
- **Фильтр акустического эха (`v0.2.1`):** если вы говорите через колонки без наушников, алгоритм на символьных триграммах (окно `±6 с`) убирает голос собеседника, попавший с колонок в микрофон.
- **Системный трей и горячая клавиша `Ctrl + Shift + R`:** начинайте и останавливайте запись, не сворачивая звонок; закрытие окна во время записи прячет программу в трей, не прерывая запись.
- **Импорт готовых аудио и видео файлов:** `.wav`, `.mp3`, `.m4a`, `.mp4`, `.ogg`, `.flac` декодируются встроенным движком `symphonia` без внешних программ (плюс fallback на `ffmpeg` для WebM/Opus/MKV).
- **100% локальная расшифровка (`whisper.cpp`):** при первом запуске приложение само скачивает `whisper-cli.exe` и выбранную модель (`Small` ~488 МБ, `Large v3 Turbo Q5` ~574 МБ или `Large v3 Turbo` ~1.62 ГБ).
- **Локальный MCP-сервер (`sozvon.exe --mcp`, `v0.3.0`):** встроенный stdio MCP (`list_meetings`, `search_meetings`, `get_meeting_transcript`, `get_meeting_summary`) для Claude Desktop, Cursor и Antigravity без открытия сетевых портов. Готовый JSON-конфиг копируется в 1 клик из Настроек.
- **Коннекторы (`v0.3.0`):** автоэкспорт в папку **Obsidian / Markdown** с YAML frontmatter, а также отправка итогов в 1 клик или автоматически в **Telegram**, **Webhook (`POST JSON`)** и **Notion**.
- **Свои промпты и итоги без API-ключа:** встроенный редактор шаблонов промптов, кнопка «Скопировать с промптом», переключатель таймкодов при копировании (`v0.2.1`) и экспорт в Markdown.
- **Итоги и чат со своим API-ключом (опционально):** любой OpenAI-совместимый провайдер (DeepSeek, OpenRouter, OpenAI, локальная Ollama) — генерация протокола в 1 клик и вопросы по встрече или по всему архиву.
- **Локальный архив:** все записи и расшифровки хранятся только на вашем диске (`%LOCALAPPDATA%\Sozvon`) с поиском по тексту.

![Схема маршрута звука в Созвоне](assets/sozvon-architecture.svg)

## Честные ограничения

- **Только Windows 10/11 (x64):** сборок под macOS и Linux нет.
- **Две дорожки (`Я` и `Собеседник`), а не разбивка на 10 имён:** все голоса из колонок/наушников пишутся на общую системную дорожку.
- **Без облачного шаринга ссылками:** архив живёт локально на одном ПК, передача коллегам — через копирование текста или Markdown.
- **Окно Windows SmartScreen:** пока не оформлена подпись кода, Windows при первом запуске может показать предупреждение («Подробнее» → «Выполнить в любом случае»). Сборки идут через GitHub Actions с открытыми хешами `SHA256SUMS.txt`.

## Разработка

```bash
npm install
npm run tauri dev
```

## Сборка установщика (Windows)

```bash
npm run tauri build
```

## Лицензия

[MIT](LICENSE) — свободно для личного и коммерческого использования.

## Privacy Policy

«Созвон» не собирает телеметрию, не использует трекеры и не отправляет аудиозаписи или расшифровки на внешние серверы. Сетевые запросы выполняются только по явному действию пользователя: скачивание официального `whisper.cpp` с GitHub, скачивание моделей Whisper с HuggingFace, отправка текста в LLM по собственному API-ключу пользователя или вызов настроенных пользователем коннекторов (Webhook, Telegram Bot API, Notion API).

Sozvon does not collect any telemetry, analytics, or user data. All audio recordings and transcripts stay 100% local on the user's machine. Network requests occur only on explicit user action (downloading `whisper.cpp` / Whisper models, sending text to a user-configured LLM API, or invoking user-configured Webhook/Telegram/Notion connectors).

## Code Signing Policy

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- **Committers & Reviewers:** Sergey Malinkin (`@sergeymalinkin`)
- **Approvers:** Sergey Malinkin (`@sergeymalinkin`)
- **Build & Release:** All official releases are built automatically from tagged commits in this repository via GitHub Actions (`.github/workflows/release.yml`).
