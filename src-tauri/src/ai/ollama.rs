//! Ollama native API client (docs/AI_PROVIDERS.md): `/api/version`, `/api/tags`, `/api/show`, streaming
//! `/api/chat` (NDJSON). Everything runs in Rust; the webview never talks to Ollama directly.

use super::stream::{parse_chat_line, LineSplitter};
use super::types::*;
use super::ChatProvider;
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::HashMap, time::Duration};
use tokio_util::sync::CancellationToken;

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(4);
const LIST_TIMEOUT: Duration = Duration::from_secs(10);
const SHOW_TIMEOUT: Duration = Duration::from_secs(20);

pub struct OllamaProvider {
    client: reqwest::Client,
    base: String,
    /// Max silence while waiting for the first byte or the next chunk (model loading counts as silence).
    idle_timeout: Duration,
}

/// `localhost:11434/`, `http://host:11434/api` → `http://host:11434`. Empty → the default address.
pub fn normalize_base_url(input: &str) -> String {
    let mut s = input.trim().trim_end_matches('/').to_string();
    if s.is_empty() {
        return DEFAULT_BASE_URL.to_string();
    }
    if let Some(stripped) = s.strip_suffix("/api") {
        s = stripped.trim_end_matches('/').to_string();
    }
    if !s.contains("://") {
        s = format!("http://{s}");
    }
    s
}

/// Maps an Ollama error message (plus HTTP status, if any) to a category.
pub fn classify_error(status: Option<u16>, message: &str) -> AiError {
    let lower = message.to_lowercase();
    let kind = if lower.contains("context length")
        || lower.contains("context window")
        || lower.contains("too long")
        || (lower.contains("exceed") && lower.contains("context"))
    {
        ErrorKind::TooLong
    } else if status == Some(404) || (lower.contains("model") && lower.contains("not found")) {
        ErrorKind::ModelMissing
    } else {
        ErrorKind::Provider
    };
    let message = match (status, message.trim().is_empty()) {
        (Some(code), true) => format!("HTTP {code}"),
        _ => message.trim().to_string(),
    };
    AiError::new(kind, message)
}

fn map_reqwest(e: reqwest::Error) -> AiError {
    if e.is_connect() {
        AiError::new(ErrorKind::Unreachable, e.to_string())
    } else if e.is_timeout() {
        AiError::new(ErrorKind::Timeout, e.to_string())
    } else if e.is_builder() {
        AiError::new(ErrorKind::Unreachable, format!("invalid address: {e}"))
    } else if let Some(status) = e.status() {
        classify_error(Some(status.as_u16()), &e.to_string())
    } else {
        AiError::new(ErrorKind::Provider, e.to_string())
    }
}

fn cancelled() -> AiError {
    AiError::new(ErrorKind::Cancelled, "cancelled")
}

fn timed_out(after: Duration) -> AiError {
    AiError::new(ErrorKind::Timeout, format!("no response for {}s", after.as_secs()))
}

/// Non-2xx → error from the JSON body (`{"error": "..."}`), else the raw text.
async fn check_status(resp: reqwest::Response) -> Result<reqwest::Response, AiError> {
    let status = resp.status();
    if status.is_success() {
        return Ok(resp);
    }
    let text = resp.text().await.unwrap_or_default();
    let message = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.get("error").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| text.chars().take(300).collect());
    Err(classify_error(Some(status.as_u16()), &message))
}

#[derive(Deserialize)]
struct VersionResponse {
    version: String,
}

#[derive(Deserialize)]
struct TagsResponse {
    #[serde(default)]
    models: Vec<TagModel>,
}

#[derive(Deserialize)]
struct TagModel {
    name: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    details: TagDetails,
}

#[derive(Default, Deserialize)]
struct TagDetails {
    #[serde(default)]
    family: Option<String>,
    #[serde(default)]
    parameter_size: Option<String>,
    #[serde(default)]
    quantization_level: Option<String>,
}

#[derive(Deserialize)]
struct ShowResponse {
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    model_info: HashMap<String, Value>,
}

/// `<arch>.context_length` from `/api/show` → `model_info` (falls back to any `*.context_length`).
fn context_length(info: &HashMap<String, Value>) -> Option<u32> {
    let as_u32 = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    if let Some(arch) = info.get("general.architecture").and_then(Value::as_str) {
        if let Some(n) = info.get(&format!("{arch}.context_length")).and_then(as_u32) {
            return Some(n);
        }
    }
    info.iter().find(|(k, _)| k.ends_with(".context_length")).and_then(|(_, v)| as_u32(v))
}

pub fn chat_body(req: &ChatRequest) -> Value {
    json!({
        "model": req.model,
        "messages": req.messages,
        "stream": true,
        "think": req.options.think,
        "keep_alive": req.options.keep_alive,
        // Never let Ollama silently cut the system prompt: a too-long prompt fails with an error instead and
        // the chat service drops old history and retries (docs/AI_PROVIDERS.md).
        "truncate": false,
        "shift": false,
        "options": {
            "num_ctx": req.options.num_ctx,
            "temperature": req.options.temperature,
            "num_predict": req.options.num_predict,
        },
    })
}

impl OllamaProvider {
    pub fn new(base_url: &str, idle_timeout: Duration) -> Result<Self, AiError> {
        let client = reqwest::Client::builder()
            .no_proxy() // localhost must never go through a system/corporate proxy
            .connect_timeout(CONNECT_TIMEOUT)
            .tcp_nodelay(true)
            .pool_idle_timeout(Duration::from_secs(60))
            .build()
            .map_err(|e| AiError::new(ErrorKind::Provider, format!("http client: {e}")))?;
        Ok(Self { client, base: normalize_base_url(base_url), idle_timeout })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str, timeout: Duration) -> Result<T, AiError> {
        let resp = self.client.get(self.url(path)).timeout(timeout).send().await.map_err(map_reqwest)?;
        check_status(resp).await?.json::<T>().await.map_err(map_reqwest)
    }

    /// Handles one stream line. `Some(end)` = the reply is over (final object, or the caller asked to stop).
    fn handle_line(
        line: &str,
        received: &mut bool,
        on_piece: &mut (dyn FnMut(Piece) -> Flow + Send),
    ) -> Result<Option<StreamEnd>, AiError> {
        let parsed = match parse_chat_line(line) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("[aura] ollama: skipping {e}");
                return Ok(None);
            }
        };
        if let Some(message) = parsed.error {
            return Err(classify_error(None, &message));
        }
        for piece in parsed.pieces {
            *received = true;
            if on_piece(piece) == Flow::Stop {
                return Ok(Some(StreamEnd { reason: EndReason::SoftStop, usage: None }));
            }
        }
        Ok(parsed.done.map(|(reason, usage)| StreamEnd { reason, usage }))
    }
}

#[async_trait]
impl ChatProvider for OllamaProvider {
    async fn health(&self) -> Result<ProviderInfo, AiError> {
        let v: VersionResponse = self.get_json("/api/version", HEALTH_TIMEOUT).await?;
        Ok(ProviderInfo { version: v.version })
    }

    async fn list_models(&self) -> Result<Vec<ModelInfo>, AiError> {
        let tags: TagsResponse = self.get_json("/api/tags", LIST_TIMEOUT).await?;
        Ok(tags
            .models
            .into_iter()
            .map(|m| ModelInfo {
                name: m.name,
                size: m.size,
                family: m.details.family,
                parameter_size: m.details.parameter_size,
                quantization: m.details.quantization_level,
            })
            .collect())
    }

    async fn model_caps(&self, model: &str) -> Result<ModelCaps, AiError> {
        let resp = self
            .client
            .post(self.url("/api/show"))
            .timeout(SHOW_TIMEOUT)
            .json(&json!({ "model": model }))
            .send()
            .await
            .map_err(map_reqwest)?;
        let show: ShowResponse = check_status(resp).await?.json().await.map_err(map_reqwest)?;
        Ok(ModelCaps { context_length: context_length(&show.model_info), capabilities: show.capabilities })
    }

    async fn chat(
        &self,
        req: &ChatRequest,
        cancel: &CancellationToken,
        on_piece: &mut (dyn FnMut(Piece) -> Flow + Send),
    ) -> Result<StreamEnd, AiError> {
        let idle = self.idle_timeout;
        let send = self.client.post(self.url("/api/chat")).json(&chat_body(req)).send();
        let resp = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(cancelled()),
            r = tokio::time::timeout(idle, send) => r.map_err(|_| timed_out(idle))?.map_err(map_reqwest)?,
        };
        let mut resp = check_status(resp).await?;
        let mut lines = LineSplitter::default();
        let mut received = false;
        loop {
            // Dropping `resp` (any return below) closes the connection, which makes Ollama stop generating.
            let chunk = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(cancelled()),
                c = tokio::time::timeout(idle, resp.chunk()) => c.map_err(|_| timed_out(idle))?,
            };
            match chunk {
                Ok(Some(bytes)) => {
                    for line in lines.push(&bytes) {
                        if let Some(end) = Self::handle_line(&line, &mut received, on_piece)? {
                            return Ok(end);
                        }
                    }
                }
                Ok(None) => {
                    if let Some(line) = lines.finish() {
                        if let Some(end) = Self::handle_line(&line, &mut received, on_piece)? {
                            return Ok(end);
                        }
                    }
                    return Ok(StreamEnd { reason: EndReason::Incomplete, usage: None });
                }
                // The connection broke mid-reply: keep what we have ("حرفم نصفه موند").
                Err(_) if received => return Ok(StreamEnd { reason: EndReason::Incomplete, usage: None }),
                Err(e) => return Err(map_reqwest(e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn normalizes_base_urls() {
        assert_eq!(normalize_base_url(""), DEFAULT_BASE_URL);
        assert_eq!(normalize_base_url("  http://localhost:11434/  "), "http://localhost:11434");
        assert_eq!(normalize_base_url("http://192.168.1.5:11434/api/"), "http://192.168.1.5:11434");
        assert_eq!(normalize_base_url("localhost:11434"), "http://localhost:11434");
        assert_eq!(normalize_base_url("https://ollama.example.com"), "https://ollama.example.com");
    }

    #[test]
    fn classifies_ollama_errors() {
        assert_eq!(classify_error(Some(404), r#"model "gemma4:e2b" not found, try pulling it first"#).kind, ErrorKind::ModelMissing);
        assert_eq!(classify_error(None, "model 'x' not found").kind, ErrorKind::ModelMissing);
        assert_eq!(classify_error(Some(400), "the input length exceeds the context length").kind, ErrorKind::TooLong);
        assert_eq!(classify_error(Some(500), "input exceeds maximum context length and cannot be truncated further").kind, ErrorKind::TooLong);
        assert_eq!(classify_error(Some(500), "model runner has unexpectedly stopped").kind, ErrorKind::Provider);
        assert_eq!(classify_error(Some(502), "  ").message, "HTTP 502");
    }

    #[test]
    fn reads_context_length_for_the_architecture() {
        let info: HashMap<String, Value> = serde_json::from_value(json!({
            "general.architecture": "gemma3",
            "gemma3.context_length": 131072,
            "gemma3.embedding_length": 2560
        }))
        .unwrap();
        assert_eq!(context_length(&info), Some(131072));
        let info: HashMap<String, Value> = serde_json::from_value(json!({"llama.context_length": 8192})).unwrap();
        assert_eq!(context_length(&info), Some(8192));
        assert_eq!(context_length(&HashMap::new()), None);
    }

    #[test]
    fn chat_body_disables_silent_truncation() {
        let req = ChatRequest {
            model: "gemma4:e2b".into(),
            messages: vec![Message::new(Role::System, "s"), Message::new(Role::User, "سلام")],
            options: GenOptions { num_ctx: 8192, temperature: 0.8, num_predict: 200, keep_alive: "30m".into(), think: false },
        };
        let b = chat_body(&req);
        assert_eq!(b["stream"], json!(true));
        assert_eq!(b["truncate"], json!(false));
        assert_eq!(b["shift"], json!(false));
        assert_eq!(b["think"], json!(false));
        assert_eq!(b["keep_alive"], json!("30m"));
        assert_eq!(b["options"]["num_ctx"], json!(8192));
        assert_eq!(b["options"]["num_predict"], json!(200));
        assert_eq!(b["messages"][1], json!({"role":"user","content":"سلام"}));
    }

    // ── against a tiny fake HTTP server ──

    /// Serves one connection: records the request, writes `response` in `parts` (with small pauses so they
    /// arrive as separate chunks), then closes. `None` = accept and never answer.
    async fn serve_once(parts: Option<Vec<String>>) -> (String, Arc<Mutex<String>>) {
        serve_bytes(parts.map(|v| v.into_iter().map(String::into_bytes).collect())).await
    }

    async fn serve_bytes(parts: Option<Vec<Vec<u8>>>) -> (String, Arc<Mutex<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(String::new()));
        let seen2 = seen.clone();
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 4096];
            // read headers + body (Content-Length)
            loop {
                let n = sock.read(&mut tmp).await.unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
                let text = String::from_utf8_lossy(&buf).to_string();
                if let Some(h) = text.find("\r\n\r\n") {
                    let len = text[..h]
                        .lines()
                        .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                        .unwrap_or(0);
                    if buf.len() >= h + 4 + len {
                        break;
                    }
                }
            }
            *seen2.lock().unwrap() = String::from_utf8_lossy(&buf).to_string();
            let Some(parts) = parts else {
                tokio::time::sleep(Duration::from_secs(30)).await;
                return;
            };
            for p in parts {
                if sock.write_all(&p).await.is_err() {
                    return;
                }
                let _ = sock.flush().await;
                tokio::time::sleep(Duration::from_millis(15)).await;
            }
        });
        (base, seen)
    }

    fn ndjson_head() -> String {
        "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nConnection: close\r\n\r\n".to_string()
    }

    fn chunk(text: &str) -> String {
        format!("{}\n", json!({"model":"m","message":{"role":"assistant","content":text},"done":false}))
    }

    fn request() -> ChatRequest {
        ChatRequest {
            model: "m".into(),
            messages: vec![Message::new(Role::User, "hi")],
            options: GenOptions { num_ctx: 4096, temperature: 0.8, num_predict: 200, keep_alive: "30m".into(), think: false },
        }
    }

    async fn collect(base: &str, stop_after: Option<usize>) -> (Result<StreamEnd, AiError>, Vec<Piece>) {
        let p = OllamaProvider::new(base, Duration::from_secs(5)).unwrap();
        let mut got = Vec::new();
        let r = p
            .chat(&request(), &CancellationToken::new(), &mut |piece| {
                got.push(piece);
                if stop_after.is_some_and(|n| got.len() >= n) {
                    Flow::Stop
                } else {
                    Flow::Continue
                }
            })
            .await;
        (r, got)
    }

    #[tokio::test]
    async fn streams_pieces_split_across_packets() {
        let line_a = chunk("سلام").into_bytes();
        // Split in the middle of the 2-byte "س" so the packet boundary cuts a UTF-8 sequence.
        let cut = line_a.windows(2).position(|w| w == "س".as_bytes()).unwrap() + 1;
        let (a1, a2) = line_a.split_at(cut);
        let (base, seen) = serve_bytes(Some(vec![
            ndjson_head().into_bytes(),
            a1.to_vec(),
            a2.to_vec(),
            format!("{}\n", json!({"message":{"role":"assistant","content":"","thinking":"hmm"},"done":false})).into_bytes(),
            chunk(" دنیا").into_bytes(),
            format!("{}\n", json!({"message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":12,"eval_count":3})).into_bytes(),
        ]))
        .await;
        let (r, got) = collect(&base, None).await;
        assert_eq!(r.unwrap(), StreamEnd { reason: EndReason::Stop, usage: Some(Usage { prompt: 12, completion: 3 }) });
        assert_eq!(got, vec![Piece::Content("سلام".into()), Piece::Thinking, Piece::Content(" دنیا".into())]);
        let req = seen.lock().unwrap().clone();
        assert!(req.starts_with("POST /api/chat "), "{req}");
        assert!(req.contains("\"truncate\":false"));
    }

    #[tokio::test]
    async fn soft_stop_closes_the_stream() {
        let (base, _) = serve_once(Some(vec![ndjson_head(), chunk("A."), chunk(" B."), chunk(" C.")])).await;
        let (r, got) = collect(&base, Some(2)).await;
        assert_eq!(r.unwrap().reason, EndReason::SoftStop);
        assert_eq!(got.len(), 2);
    }

    #[tokio::test]
    async fn stream_without_done_is_incomplete() {
        let (base, _) = serve_once(Some(vec![ndjson_head(), chunk("half a")])).await;
        let (r, got) = collect(&base, None).await;
        assert_eq!(r.unwrap().reason, EndReason::Incomplete);
        assert_eq!(got, vec![Piece::Content("half a".into())]);
    }

    #[tokio::test]
    async fn missing_model_is_404() {
        let body = r#"{"error":"model \"gemma4:e2b\" not found, try pulling it first"}"#;
        let (base, _) = serve_once(Some(vec![format!(
            "HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )]))
        .await;
        let (r, _) = collect(&base, None).await;
        assert_eq!(r.unwrap_err().kind, ErrorKind::ModelMissing);
    }

    #[tokio::test]
    async fn streamed_error_line_fails_the_reply() {
        let (base, _) = serve_once(Some(vec![ndjson_head(), chunk("x"), "{\"error\":\"model runner has unexpectedly stopped\"}\n".into()])).await;
        let (r, _) = collect(&base, None).await;
        let e = r.unwrap_err();
        assert_eq!(e.kind, ErrorKind::Provider);
        assert!(e.message.contains("unexpectedly stopped"));
    }

    #[tokio::test]
    async fn refused_connection_is_unreachable() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let p = OllamaProvider::new(&base, Duration::from_secs(5)).unwrap();
        assert_eq!(p.health().await.unwrap_err().kind, ErrorKind::Unreachable);
    }

    #[tokio::test]
    async fn cancel_while_waiting_for_the_model() {
        let (base, _) = serve_once(None).await;
        let p = OllamaProvider::new(&base, Duration::from_secs(20)).unwrap();
        let token = CancellationToken::new();
        let t2 = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(100)).await;
            t2.cancel();
        });
        let r = p.chat(&request(), &token, &mut |_| Flow::Continue).await;
        assert_eq!(r.unwrap_err().kind, ErrorKind::Cancelled);
    }

    #[tokio::test]
    async fn silence_times_out() {
        let (base, _) = serve_once(None).await;
        let p = OllamaProvider::new(&base, Duration::from_millis(300)).unwrap();
        let r = p.chat(&request(), &CancellationToken::new(), &mut |_| Flow::Continue).await;
        assert_eq!(r.unwrap_err().kind, ErrorKind::Timeout);
    }

    #[tokio::test]
    async fn version_tags_and_show() {
        let json_resp = |body: String| {
            vec![format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )]
        };
        let (base, _) = serve_once(Some(json_resp(json!({"version":"0.40.19"}).to_string()))).await;
        let p = OllamaProvider::new(&base, Duration::from_secs(5)).unwrap();
        assert_eq!(p.health().await.unwrap().version, "0.40.19");

        let tags = json!({"models":[{"name":"gemma4:e2b","model":"gemma4:e2b","size":7_200_000_000u64,
            "details":{"family":"gemma4","parameter_size":"5.1B","quantization_level":"Q4_K_M"}}]});
        let (base, _) = serve_once(Some(json_resp(tags.to_string()))).await;
        let p = OllamaProvider::new(&base, Duration::from_secs(5)).unwrap();
        let models = p.list_models().await.unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "gemma4:e2b");
        assert_eq!(models[0].parameter_size.as_deref(), Some("5.1B"));

        let show = json!({"capabilities":["completion","vision","tools","thinking"],
            "model_info":{"general.architecture":"gemma4","gemma4.context_length":131072}});
        let (base, seen) = serve_once(Some(json_resp(show.to_string()))).await;
        let p = OllamaProvider::new(&base, Duration::from_secs(5)).unwrap();
        let caps = p.model_caps("gemma4:e2b").await.unwrap();
        assert!(caps.capabilities.iter().any(|c| c == "tools"));
        assert_eq!(caps.context_length, Some(131072));
        assert!(seen.lock().unwrap().contains("\"model\":\"gemma4:e2b\""));
    }
}
