# Security Policy

## Supported Versions

| Version | Supported |
| ------- | --------- |
| 0.2.x   | Yes       |

## Reporting a Vulnerability

If you discover a security vulnerability in **Созвон (Sozvon)**, please report it privately via GitHub Security Advisories or by contacting the maintainer through [malinkin.pro](https://malinkin.pro).

Please do not open a public issue for undisclosed security vulnerabilities. You can expect an initial response within 72 hours.

## Security & Privacy Architecture

- **100% Local Audio & Transcription:** All microphone and system audio recordings (Windows WASAPI loopback) and speech-to-text transcripts (`whisper.cpp`) are stored strictly on the user's local machine (`%LOCALAPPDATA%\Sozvon`).
- **No Telemetry:** The application contains no analytics, tracking scripts, or hidden network requests.
- **Explicit Network Requests Only:** Network access is used solely when the user explicitly clicks to download the official `whisper.cpp` binary (from `ggml-org/whisper.cpp` on GitHub), downloads a Whisper model (from `ggerganov/whisper.cpp` on HuggingFace), or configures their own OpenAI-compatible API endpoint/key for meeting summaries.
- **Reproducible Builds:** Official Windows installers are built directly from this repository using GitHub Actions (`.github/workflows/release.yml`) with published SHA-256 checksums.
