# Блок скачивания «Созвона» для malinkin.pro

Ниже готовый текст и чистый HTML-блок (без JS и трекеров), который можно вставить на `malinkin.pro`.
После публикации репозитория на GitHub замените `https://github.com/sergeymalinkin/sozvon/releases/latest` на реальную ссылку релиза.

## Короткий текст для анонса (Telegram / сайт)

**Созвон** — бесплатное Windows-приложение для локальной записи и расшифровки встреч.

- **Без бота в звонке:** работает с Zoom, Telegram, Яндекс Телемост, Google Meet — просто пишет микрофон (`Я`) и системный звук (`Собеседник`) в две дорожки без виртуальных кабелей.
- **100% локально:** расшифровка идёт на вашем компьютере через `whisper.cpp`, аудио никуда не уходит.
- **Импорт готовых файлов:** закидываете `.mp3`, `.m4a`, `.wav`, `.mp4` — получаете расшифровку.
- **Протоколы без платных подписок:** кнопка «Скопировать с промптом» (с редактором своих шаблонов) для любого чата + поддержка своего API-ключа (DeepSeek / OpenRouter / OpenAI / локальная Ollama) для авто-итогов и чата по встречам.
- **Весит ~3.5 МБ**, работает в системном трее, старт/стоп по `Ctrl+Shift+R`.

## HTML-блок для сайта

```html
<section class="sozvon-card" style="max-width:680px;padding:24px 28px;border:1px solid #e4e7ec;border-radius:14px;background:#fff;font-family:system-ui,-apple-system,sans-serif;color:#15181e;">
  <div style="display:flex;align-items:center;gap:10px;margin-bottom:8px;">
    <span style="width:10px;height:10px;border-radius:50%;background:#e03131;display:inline-block;"></span>
    <strong style="font-size:20px;">Созвон</strong>
    <span style="font-size:12px;color:#646c7a;background:#f3f4f6;padding:2px 8px;border-radius:999px;">Windows 10/11 · Бесплатно · Open Source</span>
  </div>
  <p style="margin:0 0 16px;color:#4b5563;line-height:1.55;">
    Локальная запись и расшифровка созвонов без бота в звонке и без чужого облака.
    Пишет микрофон и системный звук в две дорожки, расшифровывает офлайн через Whisper,
    умеет импортировать готовые аудио/видео файлы и собирать бизнес-протоколы.
  </p>
  <div style="display:flex;flex-wrap:wrap;gap:10px;align-items:center;margin-bottom:14px;">
    <a href="https://github.com/sergeymalinkin/sozvon/releases/latest"
       style="display:inline-block;background:#15181e;color:#fff;text-decoration:none;font-weight:600;padding:10px 18px;border-radius:9px;">
      Скачать для Windows (.exe)
    </a>
    <a href="https://github.com/sergeymalinkin/sozvon"
       style="display:inline-block;border:1px solid #d1d5db;color:#15181e;text-decoration:none;font-weight:500;padding:9px 16px;border-radius:9px;">
      Исходный код на GitHub
    </a>
  </div>
  <p style="margin:0;font-size:12.5px;color:#646c7a;line-height:1.5;">
    <strong>Важно про Windows SmartScreen:</strong> приложение бесплатное и с открытым кодом, без платной цифровой подписи Microsoft.
    Если при первом запуске Windows покажет синее окно «Система Windows защитила ваш компьютер», нажмите
    <em>«Подробнее» → «Выполнить в любом случае»</em>. Проверить код и хэш сборки можно на GitHub.
  </p>
</section>
```
