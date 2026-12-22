//! Minimal HTTP/1.1 server for the opt-in loopback test API.
//!
//! Only `std::net`, `std::thread` and `serde_json` are used. The parser accepts
//! `GET`/`POST` with `Connection: close`, enforces strict header/body limits,
//! rejects request-smuggling vectors and authenticates every `/v1/*` request
//! with a single `Authorization: Bearer <token>` header.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use super::session::ActionEffect;
use super::{ServerShared, API_VERSION};
use crate::i18n::{tr, Lang};
use crate::task_model::{classify_failure, FailureReason};

pub const MAX_HEADER_BYTES: usize = 16 * 1024;
pub const MAX_BODY_BYTES: usize = 1024 * 1024;
pub const MAX_CONNECTIONS: usize = 32;

const READ_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

// ---------------------------------------------------------------- messages

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

pub struct HttpResponse {
    pub status: u16,
    pub body: String,
    pub headers: Vec<(String, String)>,
    /// Optional callback executed after the response has been flushed to the socket.
    pub after_send: Option<Box<dyn FnOnce() + Send>>,
}

impl HttpResponse {
    pub fn json(status: u16, value: Value) -> Self {
        HttpResponse { status, body: value.to_string(), headers: Vec::new(), after_send: None }
    }

    pub fn error(status: u16, code: &str, message: &str) -> Self {
        HttpResponse::json(status, error_json(code, message, None))
    }

    pub fn api_error(err: &super::session::ApiError) -> Self {
        let mut map = Map::new();
        map.insert("code".into(), Value::String(err.code.clone()));
        map.insert("message".into(), Value::String(err.message.clone()));
        let reason = reason_for_api_error(&err.code, &err.message);
        map.insert("reason_key".into(), Value::String(reason.human_key().to_string()));
        map.insert("human".into(), Value::String(tr(Lang::En, reason.human_key()).to_string()));
        map.insert("suggestion".into(), Value::String(tr(Lang::En, reason.suggestion_key()).to_string()));
        map.insert("raw".into(), Value::String(err.message.clone()));
        for (k, v) in &err.extra {
            map.insert(k.clone(), v.clone());
        }
        let body = json!({"api_version": API_VERSION, "error": Value::Object(map)});
        HttpResponse { status: err.status, body: body.to_string(), headers: Vec::new(), after_send: None }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Replace every occurrence of the bearer token with `[REDACTED]`.
    pub fn redact(mut self, token: &str) -> Self {
        if !token.is_empty() {
            self.body = self.body.replace(token, "[REDACTED]");
        }
        self
    }
}

/// Every API error shares the same structured failure shape as worker
/// failures: a stable reason key plus human explanation, suggestion and the
/// untouched raw message.
fn reason_for_api_error(code: &str, message: &str) -> FailureReason {
    match code {
        "ffmpeg_unavailable" => FailureReason::FfmpegMissing,
        "invalid_argument" | "unknown_action" | "remux_blocked" | "no_files" | "no_tasks_checked" | "task_locked"
        | "task_editing" | "edit_active" | "not_editing" | "not_running" | "not_paused" | "batch_busy" => {
            FailureReason::InvalidCombination
        }
        "subtitle_probe_failed" | "subtitle_bitmap" | "subtitle_extract_failed" => FailureReason::SubtitleUnsupported,
        "ffmpeg_failed" => FailureReason::EncoderFailed,
        _ => classify_failure(&format!("{code}: {message}")),
    }
}

fn error_json(code: &str, message: &str, extra: Option<(&str, Value)>) -> Value {
    let mut err = Map::new();
    err.insert("code".into(), Value::String(code.to_string()));
    err.insert("message".into(), Value::String(message.to_string()));
    let reason = reason_for_api_error(code, message);
    err.insert("reason_key".into(), Value::String(reason.human_key().to_string()));
    err.insert("human".into(), Value::String(tr(Lang::En, reason.human_key()).to_string()));
    err.insert("suggestion".into(), Value::String(tr(Lang::En, reason.suggestion_key()).to_string()));
    err.insert("raw".into(), Value::String(message.to_string()));
    if let Some((k, v)) = extra {
        err.insert(k.to_string(), v);
    }
    json!({"api_version": API_VERSION, "error": Value::Object(err)})
}

// ---------------------------------------------------------------- auth

/// Constant-time-ish byte comparison for bearer tokens.
pub fn token_matches(expected: &str, provided: &str) -> bool {
    let a = expected.as_bytes();
    let b = provided.as_bytes();
    let mut diff = (a.len() ^ b.len()) as u8;
    let n = a.len().min(b.len());
    for i in 0..n {
        diff |= a[i] ^ b[i];
    }
    // Fold any remaining bytes of the longer side so length mismatch cannot
    // accidentally zero the accumulator.
    for &byte in a.iter().skip(n) {
        diff |= byte;
    }
    for &byte in b.iter().skip(n) {
        diff |= byte;
    }
    a.len() == b.len() && diff == 0
}

fn authorized(headers: &[(String, String)], token: &str) -> bool {
    let mut count = 0usize;
    let mut matched = false;
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("authorization") {
            count += 1;
            if let Some(rest) = value.strip_prefix("Bearer ") {
                matched = token_matches(token, rest);
            } else {
                matched = false;
            }
        }
    }
    count == 1 && matched
}

// ---------------------------------------------------------------- parsing

fn bad_request(msg: &str) -> HttpResponse {
    HttpResponse::error(400, "bad_request", msg)
}

fn read_request(stream: &mut TcpStream) -> Result<HttpRequest, HttpResponse> {
    let mut buf: Vec<u8> = Vec::with_capacity(2048);
    let mut tmp = [0u8; 2048];
    let header_end;
    loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > MAX_HEADER_BYTES {
            return Err(bad_request("request headers too large"));
        }
        match stream.read(&mut tmp) {
            Ok(0) => return Err(bad_request("incomplete request")),
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(_) => return Err(bad_request("could not read request")),
        }
    }
    if header_end > MAX_HEADER_BYTES {
        return Err(bad_request("request headers too large"));
    }
    let head = String::from_utf8_lossy(&buf[..header_end - 4]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("");
    if method.is_empty() || target.is_empty() || parts.next().is_some() || !version.starts_with("HTTP/1.") {
        return Err(bad_request("malformed request line"));
    }
    if method != "GET" && method != "POST" {
        return Err(HttpResponse::error(405, "method_not_allowed", "method not allowed").with_header("Allow", "GET, POST"));
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target.to_string(), String::new()),
    };
    if !path.starts_with('/') {
        return Err(bad_request("malformed request target"));
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((raw_name, raw_value)) = line.split_once(':') else {
            return Err(bad_request("malformed header"));
        };
        let name = raw_name.trim();
        if name.is_empty() || name.bytes().any(|b| b <= 32 || b >= 127 || b == b':') {
            return Err(bad_request("malformed header name"));
        }
        headers.push((name.to_ascii_lowercase(), raw_value.trim().to_string()));
    }
    if headers.iter().any(|(k, _)| k == "transfer-encoding") {
        return Err(bad_request("Transfer-Encoding is not supported"));
    }
    let mut content_length: Option<usize> = None;
    for (_, value) in headers.iter().filter(|(k, _)| k == "content-length") {
        if content_length.is_some() {
            return Err(bad_request("duplicate Content-Length"));
        }
        if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad_request("invalid Content-Length"));
        }
        let parsed: u64 = value.parse().map_err(|_| bad_request("invalid Content-Length"))?;
        if parsed > MAX_BODY_BYTES as u64 {
            return Err(HttpResponse::error(413, "payload_too_large", "request body too large"));
        }
        content_length = Some(parsed as usize);
    }
    if method == "POST" && content_length.is_none() {
        return Err(bad_request("Content-Length required for POST"));
    }
    let body_len = content_length.unwrap_or(0);
    let mut body: Vec<u8> = Vec::with_capacity(body_len);
    let leftover = &buf[header_end..];
    let take = leftover.len().min(body_len);
    body.extend_from_slice(&leftover[..take]);
    while body.len() < body_len {
        let want = (body_len - body.len()).min(tmp.len());
        match stream.read(&mut tmp[..want]) {
            Ok(0) => return Err(bad_request("incomplete request body")),
            Ok(n) => body.extend_from_slice(&tmp[..n]),
            Err(_) => return Err(bad_request("could not read request body")),
        }
    }
    Ok(HttpRequest {
        method: method.to_string(),
        path,
        query,
        headers,
        body,
    })
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Payload Too Large",
        415 => "Unsupported Media Type",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

fn write_response(stream: &mut TcpStream, response: &HttpResponse) {
    let mut head = format!("HTTP/1.1 {} {}\r\n", response.status, reason_phrase(response.status));
    head.push_str("Content-Type: application/json; charset=utf-8\r\n");
    head.push_str(&format!("Content-Length: {}\r\n", response.body.as_bytes().len()));
    head.push_str("Connection: close\r\n");
    for (name, value) in &response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(response.body.as_bytes());
    let _ = stream.flush();
    // Half-close the write side, then briefly drain unread request bytes so
    // closing the socket does not reset the connection before the client has
    // read the response (for example a rejected over-limit body).
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let mut drain = [0u8; 4096];
    loop {
        match stream.read(&mut drain) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

/// Serve one connection with an arbitrary handler. Handler panics are caught
/// and converted into a 500 JSON response so one bad request cannot kill the
/// connection thread or the server.
pub fn serve_connection_with<F>(mut stream: TcpStream, handler: F)
where
    F: FnOnce(&HttpRequest) -> HttpResponse,
{
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let mut response = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match read_request(&mut stream) {
        Ok(req) => handler(&req),
        Err(resp) => resp,
    })) {
        Ok(resp) => resp,
        Err(_) => HttpResponse::error(500, "internal", "internal server error"),
    };
    let after = response.after_send.take();
    write_response(&mut stream, &response);
    if let Some(callback) = after {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback));
    }
}

/// Immediately reject an over-capacity connection.
pub fn write_overloaded(mut stream: TcpStream) {
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let response = HttpResponse::error(503, "server_busy", "too many concurrent connections");
    write_response(&mut stream, &response);
}

// ---------------------------------------------------------------- routing

fn method_not_allowed(allow: &str) -> HttpResponse {
    HttpResponse::error(405, "method_not_allowed", "method not allowed for this route").with_header("Allow", allow)
}

pub fn dispatch(shared: &Arc<ServerShared>, request: &HttpRequest) -> HttpResponse {
    dispatch_inner(shared, request).redact(&shared.token)
}

fn dispatch_inner(shared: &Arc<ServerShared>, request: &HttpRequest) -> HttpResponse {
    if request.path == "/v1" || request.path.starts_with("/v1/") {
        if !authorized(&request.headers, &shared.token) {
            return HttpResponse::error(401, "unauthorized", "missing or invalid bearer token");
        }
    } else {
        return HttpResponse::error(404, "not_found", "route not found");
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/v1/health") => HttpResponse::json(
            200,
            json!({
                "api_version": API_VERSION,
                "ok": true,
                "app_version": crate::update::CURRENT_VERSION,
                "pid": std::process::id(),
                "test_mode": true,
            }),
        ),
        (_, "/v1/health") => method_not_allowed("GET"),
        ("GET", "/v1/state") => {
            let session = shared.lock_session();
            HttpResponse::json(200, session.snapshot())
        }
        (_, "/v1/state") => method_not_allowed("GET"),
        ("GET", "/v1/catalog") => {
            let session = shared.lock_session();
            HttpResponse::json(200, session.catalog())
        }
        (_, "/v1/catalog") => method_not_allowed("GET"),
        ("GET", "/v1/events") => handle_events(shared, &request.query),
        (_, "/v1/events") => method_not_allowed("GET"),
        ("POST", "/v1/action") => handle_action(shared, request),
        (_, "/v1/action") => method_not_allowed("POST"),
        _ => HttpResponse::error(404, "not_found", "route not found"),
    }
}

struct EventsParams {
    after: u64,
    timeout_ms: u32,
    limit: usize,
}

fn parse_events_query(query: &str) -> Result<EventsParams, super::session::ApiError> {
    use super::session::ApiError;
    let mut after: Option<u64> = None;
    let mut timeout: Option<u32> = None;
    let mut limit: Option<usize> = None;
    if !query.is_empty() {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let Some((key, value)) = pair.split_once('=') else {
                return Err(ApiError::invalid_argument("malformed query string"));
            };
            match key {
                "after" => {
                    if after.is_some() {
                        return Err(ApiError::invalid_argument("duplicate query parameter: after"));
                    }
                    let parsed = value.parse::<u64>().map_err(|_| ApiError::invalid_argument("after must be an unsigned integer"))?;
                    after = Some(parsed);
                }
                "timeout_ms" => {
                    if timeout.is_some() {
                        return Err(ApiError::invalid_argument("duplicate query parameter: timeout_ms"));
                    }
                    let parsed = value.parse::<u32>().map_err(|_| ApiError::invalid_argument("timeout_ms must be an unsigned integer"))?;
                    if parsed > 30_000 {
                        return Err(ApiError::invalid_argument("timeout_ms must be in 0..=30000"));
                    }
                    timeout = Some(parsed);
                }
                "limit" => {
                    if limit.is_some() {
                        return Err(ApiError::invalid_argument("duplicate query parameter: limit"));
                    }
                    let parsed = value.parse::<usize>().map_err(|_| ApiError::invalid_argument("limit must be an unsigned integer"))?;
                    if !(1..=500).contains(&parsed) {
                        return Err(ApiError::invalid_argument("limit must be in 1..=500"));
                    }
                    limit = Some(parsed);
                }
                _ => return Err(ApiError::invalid_argument("unknown query parameter")),
            }
        }
    }
    Ok(EventsParams { after: after.unwrap_or(0), timeout_ms: timeout.unwrap_or(0), limit: limit.unwrap_or(200) })
}

fn handle_events(shared: &Arc<ServerShared>, query: &str) -> HttpResponse {
    let params = match parse_events_query(query) {
        Ok(params) => params,
        Err(err) => return HttpResponse::api_error(&err),
    };
    let deadline = Instant::now() + Duration::from_millis(params.timeout_ms as u64);
    let mut guard = shared.lock_session();
    loop {
        let page = match guard.events_page(params.after, params.limit) {
            Ok(page) => page,
            Err(err) => return HttpResponse::api_error(&err),
        };
        if !page.events.is_empty() || params.timeout_ms == 0 {
            return HttpResponse::json(
                200,
                json!({
                    "api_version": API_VERSION,
                    "events": page.events,
                    "next_after": page.next_after,
                    "last_seq": page.last_seq,
                }),
            );
        }
        if shared.is_shutting_down() {
            return HttpResponse::error(503, "server_busy", "server is shutting down");
        }
        let now = Instant::now();
        if now >= deadline {
            return HttpResponse::json(
                200,
                json!({
                    "api_version": API_VERSION,
                    "events": [],
                    "next_after": page.next_after,
                    "last_seq": page.last_seq,
                }),
            );
        }
        let wait = deadline.saturating_duration_since(now);
        let (locked, _timeout) = shared.cv.wait_timeout(guard, wait).unwrap_or_else(|e| e.into_inner());
        guard = locked;
    }
}

fn handle_action(shared: &Arc<ServerShared>, request: &HttpRequest) -> HttpResponse {
    let content_type_ok = request
        .headers
        .iter()
        .find(|(k, _)| k == "content-type")
        .map(|(_, v)| v.trim().to_ascii_lowercase().starts_with("application/json"))
        .unwrap_or(false);
    if !content_type_ok {
        return HttpResponse::error(415, "unsupported_media_type", "Content-Type must be application/json");
    }
    let text = match std::str::from_utf8(&request.body) {
        Ok(text) => text,
        Err(_) => return HttpResponse::error(400, "invalid_json", "request body is not valid UTF-8 JSON"),
    };
    let value: Value = match serde_json::from_str(text) {
        Ok(value) => value,
        Err(_) => return HttpResponse::error(400, "invalid_json", "request body is not valid JSON"),
    };
    if !value.is_object() {
        return HttpResponse::error(400, "invalid_json", "request body must be a JSON object");
    }
    let mut guard = shared.lock_session();
    match guard.apply_json(value) {
        Ok((mut result, effect)) => {
            if let Some(rx) = guard.take_pump_receiver() {
                let handle = super::session::spawn_pump(Arc::clone(shared), rx);
                let mut slot = shared.pump.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(old) = slot.take() {
                    let _ = old.join();
                }
                *slot = Some(handle);
            }
            drop(guard);
            if let Some(map) = result.as_object_mut() {
                map.insert("api_version".into(), json!(API_VERSION));
                map.insert("ok".into(), json!(true));
                let mut response = HttpResponse::json(200, Value::Object(map.clone()));
                if matches!(effect, ActionEffect::Shutdown) {
                    let shared_after = Arc::clone(shared);
                    response.after_send = Some(Box::new(move || shared_after.begin_shutdown()));
                }
                response
            } else {
                HttpResponse::json(200, json!({"api_version": API_VERSION, "ok": true, "result": result}))
            }
        }
        Err(err) => {
            drop(guard);
            HttpResponse::api_error(&err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;

    fn read_response(stream: &mut TcpStream) -> (u16, String) {
        let mut raw = Vec::new();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let _ = stream.read_to_end(&mut raw);
        let split = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("response header");
        let head = String::from_utf8_lossy(&raw[..split]);
        let status = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|s| s.parse().ok()).unwrap_or(0);
        let body = String::from_utf8_lossy(&raw[split + 4..]).into_owned();
        (status, body)
    }

    fn send_simple_get(port: u16) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect test listener");
        stream
            .write_all(format!("GET /v1/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").as_bytes())
            .unwrap();
        read_response(&mut stream)
    }

    #[test]
    fn handler_panic_is_contained() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind local test listener");
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            // First connection: the handler panics.
            let (stream, _) = listener.accept().unwrap();
            serve_connection_with(stream, |_req: &HttpRequest| -> HttpResponse {
                panic!("intentional handler panic for test");
            });
            // Second connection: a normal handler must still be served.
            let (stream, _) = listener.accept().unwrap();
            serve_connection_with(stream, |_req: &HttpRequest| {
                HttpResponse::json(200, json!({"api_version": API_VERSION, "ok": true, "recovered": true}))
            });
        });
        let (status, body) = send_simple_get(port);
        assert_eq!(status, 500, "panicking handler must yield 500: {body}");
        let value: Value = serde_json::from_str(&body).expect("500 body is JSON");
        assert_eq!(value["error"]["code"], json!("internal"));
        assert!(!body.contains("intentional handler panic"), "panic payload must not leak: {body}");
        let (status, body) = send_simple_get(port);
        assert_eq!(status, 200, "next request after a panic must be served: {body}");
        let value: Value = serde_json::from_str(&body).expect("200 body is JSON");
        assert_eq!(value["ok"], json!(true));
        assert_eq!(value["recovered"], json!(true));
        server.join().expect("connection server thread");
    }
}
