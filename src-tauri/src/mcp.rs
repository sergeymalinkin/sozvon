use crate::storage::{format_transcript_with_options, list_meetings, load_meeting, Meeting};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};

const DEFAULT_PROTOCOL_VERSION: &str = "2024-11-05";

fn ok_response(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn err_response(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tool_text_result(text: String, is_error: bool) -> Value {
    json!({
        "content": [
            {
                "type": "text",
                "text": text
            }
        ],
        "isError": is_error
    })
}

fn meeting_meta_json(m: &Meeting) -> Value {
    json!({
        "id": m.id,
        "title": m.title,
        "created_at": m.created_at,
        "duration_sec": m.duration_sec,
        "status": m.status,
        "model_used": m.model_used,
        "has_summary": m.summary_md.as_deref().map(|s| !s.trim().is_empty()).unwrap_or(false),
        "segment_count": m.segments.len()
    })
}

fn tools_schema() -> Value {
    json!([
        {
            "name": "list_meetings",
            "description": "List locally recorded or imported meetings from Sozvon (%LOCALAPPDATA%\\Sozvon), newest first.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Optional case-insensitive filter across title, summary, and transcript text."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 100,
                        "description": "Maximum number of meetings to return (default 20)."
                    }
                }
            }
        },
        {
            "name": "search_meetings",
            "description": "Search across local Sozvon meeting titles, summaries, and transcripts and return matching snippets.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Search query text."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 50,
                        "description": "Maximum number of matching meetings to return (default 10)."
                    }
                },
                "required": ["query"]
            }
        },
        {
            "name": "get_meeting_transcript",
            "description": "Get the full local transcript and metadata for a specific meeting by ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "meeting_id": {
                        "type": "string",
                        "description": "UUID of the meeting from list_meetings or search_meetings."
                    },
                    "include_timestamps": {
                        "type": "boolean",
                        "description": "Include [MM:SS] timestamps before each segment (default true)."
                    }
                },
                "required": ["meeting_id"]
            }
        },
        {
            "name": "get_meeting_summary",
            "description": "Get the AI-generated summary/protocol (Markdown) and metadata for a specific meeting by ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "meeting_id": {
                        "type": "string",
                        "description": "UUID of the meeting."
                    }
                },
                "required": ["meeting_id"]
            }
        }
    ])
}

fn call_tool(name: &str, args: &Value) -> Value {
    match name {
        "list_meetings" => {
            let query = args.get("query").and_then(|v| v.as_str());
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(20)
                .clamp(1, 100) as usize;
            match list_meetings(query) {
                Ok(items) => {
                    let payload: Vec<Value> = items.iter().take(limit).map(meeting_meta_json).collect();
                    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "[]".into());
                    tool_text_result(text, false)
                }
                Err(e) => tool_text_result(format!("Failed to list meetings: {e}"), true),
            }
        }
        "search_meetings" => {
            let query = args
                .get("query")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .unwrap_or("");
            if query.is_empty() {
                return tool_text_result("Parameter 'query' must be a non-empty string.".into(), true);
            }
            let limit = args
                .get("limit")
                .and_then(|v| v.as_u64())
                .unwrap_or(10)
                .clamp(1, 50) as usize;
            let needle = query.to_lowercase();
            match list_meetings(Some(query)) {
                Ok(items) => {
                    let results: Vec<Value> = items
                        .iter()
                        .take(limit)
                        .map(|m| {
                            let snippets: Vec<String> = m
                                .segments
                                .iter()
                                .filter(|seg| seg.text.to_lowercase().contains(&needle))
                                .take(5)
                                .map(|seg| {
                                    let total_sec = seg.start_ms / 1000;
                                    format!(
                                        "[{:02}:{:02}] {}: {}",
                                        total_sec / 60,
                                        total_sec % 60,
                                        seg.speaker,
                                        seg.text.trim()
                                    )
                                })
                                .collect();
                            json!({
                                "meeting": meeting_meta_json(m),
                                "matching_snippets": snippets
                            })
                        })
                        .collect();
                    let text = serde_json::to_string_pretty(&results).unwrap_or_else(|_| "[]".into());
                    tool_text_result(text, false)
                }
                Err(e) => tool_text_result(format!("Search failed: {e}"), true),
            }
        }
        "get_meeting_transcript" => {
            let Some(id) = args.get("meeting_id").and_then(|v| v.as_str()).map(str::trim) else {
                return tool_text_result("Missing required parameter 'meeting_id'.".into(), true);
            };
            if id.is_empty() {
                return tool_text_result("Parameter 'meeting_id' cannot be empty.".into(), true);
            }
            let include_ts = args
                .get("include_timestamps")
                .and_then(|v| v.as_bool())
                .unwrap_or(true);
            match load_meeting(id) {
                Ok(m) => {
                    let tr = format_transcript_with_options(&m, include_ts);
                    let out = format!(
                        "# {}\nID: {}\nDate: {}\nDuration: {}s\nStatus: {}\n\n{}",
                        m.title,
                        m.id,
                        m.created_at,
                        m.duration_sec,
                        m.status,
                        if tr.trim().is_empty() {
                            "(Transcript is empty)"
                        } else {
                            tr.trim()
                        }
                    );
                    tool_text_result(out, false)
                }
                Err(e) => tool_text_result(format!("Meeting '{id}' not found: {e}"), true),
            }
        }
        "get_meeting_summary" => {
            let Some(id) = args.get("meeting_id").and_then(|v| v.as_str()).map(str::trim) else {
                return tool_text_result("Missing required parameter 'meeting_id'.".into(), true);
            };
            if id.is_empty() {
                return tool_text_result("Parameter 'meeting_id' cannot be empty.".into(), true);
            }
            match load_meeting(id) {
                Ok(m) => {
                    let summary = m
                        .summary_md
                        .as_deref()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("(No summary generated for this meeting yet)");
                    let out = format!(
                        "# {}\nID: {}\nDate: {}\n\n{}",
                        m.title, m.id, m.created_at, summary
                    );
                    tool_text_result(out, false)
                }
                Err(e) => tool_text_result(format!("Meeting '{id}' not found: {e}"), true),
            }
        }
        other => tool_text_result(format!("Unknown tool: {other}"), true),
    }
}

pub fn handle_jsonrpc_line(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let req: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(e) => {
            let resp = err_response(Value::Null, -32700, &format!("Parse error: {e}"));
            return serde_json::to_string(&resp).ok();
        }
    };

    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");

    // Notifications carry no id and expect no JSON-RPC reply.
    if id.is_none() || method.starts_with("notifications/") {
        return None;
    }
    let id = id.unwrap_or(Value::Null);

    let resp = match method {
        "initialize" => {
            let requested = req
                .get("params")
                .and_then(|p| p.get("protocolVersion"))
                .and_then(|v| v.as_str())
                .unwrap_or(DEFAULT_PROTOCOL_VERSION);
            let version = match requested {
                "2024-11-05" | "2025-03-26" | "2025-06-18" => requested,
                _ => DEFAULT_PROTOCOL_VERSION,
            };
            ok_response(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "sozvon-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )
        }
        "ping" => ok_response(id, json!({})),
        "tools/list" => ok_response(id, json!({ "tools": tools_schema() })),
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or(Value::Null);
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if name.is_empty() {
                err_response(id, -32602, "Missing tool name")
            } else {
                ok_response(id, call_tool(name, &args))
            }
        }
        _ => err_response(id, -32601, &format!("Method not found: {method}")),
    };

    serde_json::to_string(&resp).ok()
}

pub fn run_mcp_stdio() -> anyhow::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        if let Some(reply) = handle_jsonrpc_line(&line) {
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{save_meeting, TranscriptSegment};
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn mcp_initialize_list_and_read_meeting() {
        let _guard = ENV_LOCK.lock().unwrap();
        let tmp = std::env::temp_dir().join(format!("sozvon_mcp_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::env::set_var("SOZVON_DATA_DIR", &tmp);

        let meeting = Meeting {
            id: "11111111-2222-3333-4444-555555555555".into(),
            title: "Архитектура MCP".into(),
            created_at: "2026-12-22T09:00:00Z".into(),
            duration_sec: 120,
            status: "ready".into(),
            error_message: None,
            model_used: Some("small".into()),
            has_mic: true,
            has_sys: true,
            segments: vec![
                TranscriptSegment {
                    start_ms: 5_000,
                    end_ms: 9_000,
                    speaker: "Я".into(),
                    text: "Добавим локальный MCP сервер".into(),
                },
                TranscriptSegment {
                    start_ms: 12_000,
                    end_ms: 16_000,
                    speaker: "Собеседник".into(),
                    text: "Отлично, без облака и лишних портов".into(),
                },
            ],
            summary_md: Some("## Итоги\n- Решили делать stdio MCP.".into()),
        };
        save_meeting(&meeting).unwrap();

        let init_reply: Value = serde_json::from_str(
            &handle_jsonrpc_line(
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(init_reply["result"]["serverInfo"]["name"], "sozvon-mcp");
        assert_eq!(init_reply["result"]["protocolVersion"], "2025-03-26");

        assert!(handle_jsonrpc_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());

        let tools_reply: Value = serde_json::from_str(
            &handle_jsonrpc_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap(),
        )
        .unwrap();
        let tools = tools_reply["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 4);

        let search_reply: Value = serde_json::from_str(
            &handle_jsonrpc_line(
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search_meetings","arguments":{"query":"облака"}}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        let search_txt = search_reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(search_txt.contains("Архитектура MCP"));
        assert!(search_txt.contains("[00:12] Собеседник:"));

        let tr_reply: Value = serde_json::from_str(
            &handle_jsonrpc_line(
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"get_meeting_transcript","arguments":{"meeting_id":"11111111-2222-3333-4444-555555555555"}}}"#,
            )
            .unwrap(),
        )
        .unwrap();
        let tr_txt = tr_reply["result"]["content"][0]["text"].as_str().unwrap();
        assert!(tr_txt.contains("[00:05] Я: Добавим локальный MCP сервер"));

        std::env::remove_var("SOZVON_DATA_DIR");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
