#![cfg(feature = "test-hooks")]
//! Loopback HTTP integration tests for the opt-in `test-hooks` server.
//! All tests use per-test temporary directories, ephemeral loopback ports and
//! explicit tokens; no user configuration or real output folder is touched.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use anque_video_converter::test_hooks::{
    RunningServer, ServerError, StartupConfig, StartupError,
};
use serde_json::{json, Value};

static SEQ: AtomicU32 = AtomicU32::new(0);

fn plain_canonical(path: &Path) -> PathBuf {
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let text = canon.to_string_lossy().into_owned();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        PathBuf::from(text)
    }
}

// ---------------------------------------------------------------- test fixture

struct Fixture {
    root: PathBuf,
    config: PathBuf,
    output_root: PathBuf,
    ready: PathBuf,
    token: String,
    map: HashMap<String, String>,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let n = SEQ.fetch_add(1, Ordering::SeqCst);
        let raw = std::env::temp_dir().join(format!("anque-test-hooks-{}-{}-{}", std::process::id(), tag, n));
        let _ = std::fs::remove_dir_all(&raw);
        std::fs::create_dir_all(raw.join("output")).unwrap();
        // Use the resolved long/canonical spelling so path comparisons match
        // what the server canonicalizes internally (temp_dir may use 8.3 names).
        let root = plain_canonical(&raw);
        let config = root.join("config.json");
        let output_root = root.join("output");
        let ready = root.join("ready.json");
        let token = format!("tok_{}_{}_{}_0123456789abcdef0123456789abcdef", tag, std::process::id(), n);
        let mut map = HashMap::new();
        map.insert("ANQUE_TEST_TOKEN".to_string(), token.clone());
        map.insert("ANQUE_CONFIG".to_string(), config.to_string_lossy().into_owned());
        map.insert("ANQUE_TEST_OUTPUT_DIR".to_string(), output_root.to_string_lossy().into_owned());
        map.insert("ANQUE_TEST_READY_FILE".to_string(), ready.to_string_lossy().into_owned());
        Fixture { root, config, output_root, ready, token, map }
    }

    fn startup(&self) -> StartupConfig {
        StartupConfig::from_lookup(|k| self.map.get(k).cloned()).expect("startup config")
    }

    fn spawn(&self) -> RunningServer {
        anque_video_converter::test_hooks::spawn(self.startup()).expect("spawn test server")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

struct ServerGuard {
    server: Option<RunningServer>,
    port: u16,
}

impl ServerGuard {
    fn new(server: RunningServer) -> Self {
        let port = server.port;
        ServerGuard { server: Some(server), port }
    }
    fn port(&self) -> u16 {
        self.port
    }
    fn shutdown(mut self) -> i32 {
        let server = self.server.take().unwrap();
        server.shutdown();
        server.join()
    }
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.shutdown();
            let _ = server.join();
        }
    }
}

fn startup_from(map: &HashMap<String, String>) -> Result<StartupConfig, StartupError> {
    StartupConfig::from_lookup(|k| map.get(k).cloned())
}

fn base_map(f: &Fixture) -> HashMap<String, String> {
    f.map.clone()
}

// ---------------------------------------------------------------- HTTP helper

struct TestResp {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl TestResp {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("response is not JSON ({e}): {:?}", self.body))
    }
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

fn parse_response(raw: &[u8]) -> TestResp {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or_else(|| panic!("no HTTP header terminator in {:?}", String::from_utf8_lossy(raw)));
    let head = String::from_utf8_lossy(&raw[..split]);
    let body = String::from_utf8_lossy(&raw[split + 4..]).into_owned();
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status = status_line.split_whitespace().nth(1).and_then(|s| s.parse().ok()).unwrap_or(0);
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    TestResp { status, headers, body }
}

fn raw_http(port: u16, request: &[u8]) -> TestResp {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).expect("connect test server");
    stream.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.write_all(request).expect("write request");
    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    parse_response(&buf)
}

fn http_request(port: u16, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> TestResp {
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() || method == "POST" {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("Connection: close\r\n\r\n");
    let mut bytes = req.into_bytes();
    bytes.extend_from_slice(body);
    raw_http(port, &bytes)
}

fn get_with_token(port: u16, token: &str, path: &str) -> TestResp {
    let auth = format!("Bearer {token}");
    http_request(port, "GET", path, &[("Authorization", &auth)], &[])
}

fn get_no_auth(port: u16, path: &str) -> TestResp {
    http_request(port, "GET", path, &[], &[])
}

fn post_action(port: u16, token: &str, action: Value) -> TestResp {
    let auth = format!("Bearer {token}");
    let body = action.to_string();
    http_request(
        port,
        "POST",
        "/v1/action",
        &[("Authorization", &auth), ("Content-Type", "application/json")],
        body.as_bytes(),
    )
}

fn error_code(resp: &TestResp) -> String {
    resp.json()
        .get("error")
        .and_then(|e| e.get("code"))
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| panic!("no error.code in {} {}", resp.status, resp.body))
        .to_string()
}

fn same_path(a: &Path, b: &Path) -> bool {
    let ca = std::fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let cb = std::fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    ca.to_string_lossy().to_lowercase() == cb.to_string_lossy().to_lowercase()
}

fn state_of(port: u16, token: &str) -> Value {
    let resp = get_with_token(port, token, "/v1/state");
    assert_eq!(resp.status, 200, "state failed: {}", resp.body);
    resp.json()
}

fn ok_json(resp: &TestResp) -> Value {
    assert_eq!(resp.status, 200, "expected 200 but got {}: {}", resp.status, resp.body);
    let body = resp.json();
    assert_eq!(body["api_version"], json!(1));
    assert_eq!(body["ok"], json!(true));
    body
}

fn saved_config(fixture: &Fixture) -> Value {
    let text = std::fs::read_to_string(&fixture.config).expect("isolated config file written");
    serde_json::from_str(&text).expect("config is JSON")
}

// ---------------------------------------------------------------- Task 2 tests

#[test]
fn startup_rejects_missing_or_malformed_token() {
    let f = Fixture::new("tokenval");
    let mut map = base_map(&f);
    map.remove("ANQUE_TEST_TOKEN");
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::MissingToken);
    assert_eq!(StartupError::MissingToken.exit_code(), 2);

    let f = Fixture::new("tokenval2");
    let mut map = base_map(&f);
    map.insert("ANQUE_TEST_TOKEN".into(), "short".into());
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::MalformedToken);

    let f = Fixture::new("tokenval3");
    let mut map = base_map(&f);
    map.insert("ANQUE_TEST_TOKEN".into(), format!("a{}", "b".repeat(128)));
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::MalformedToken);

    let f = Fixture::new("tokenval4");
    let mut map = base_map(&f);
    map.insert("ANQUE_TEST_TOKEN".into(), format!("{} {}", "a".repeat(31), "b"));
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::MalformedToken);

    let f = Fixture::new("tokenval5");
    let mut map = base_map(&f);
    map.insert("ANQUE_TEST_TOKEN".into(), format!("{}é", "a".repeat(31)));
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::MalformedToken);

    // Exactly 32 valid characters is accepted.
    let f = Fixture::new("tokenval6");
    let mut map = base_map(&f);
    map.insert("ANQUE_TEST_TOKEN".into(), "a".repeat(32));
    assert!(startup_from(&map).is_ok());
}

#[test]
fn startup_requires_isolated_config_and_output_root_and_ready_file() {
    let f = Fixture::new("req1");
    let mut map = base_map(&f);
    map.remove("ANQUE_CONFIG");
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::MissingConfig);

    let f = Fixture::new("req2");
    let mut map = base_map(&f);
    map.remove("ANQUE_TEST_OUTPUT_DIR");
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::MissingOutputRoot);

    let f = Fixture::new("req3");
    let mut map = base_map(&f);
    map.remove("ANQUE_TEST_READY_FILE");
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::MissingReadyFile);

    let f = Fixture::new("req4");
    let mut map = base_map(&f);
    map.insert("ANQUE_TEST_PORT".into(), "70000".into());
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::InvalidPort);

    let f = Fixture::new("req5");
    let mut map = base_map(&f);
    map.insert("ANQUE_TEST_PORT".into(), "abc".into());
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::InvalidPort);

    let f = Fixture::new("req6");
    let mut map = base_map(&f);
    map.insert("ANQUE_TEST_FFMPEG".into(), "C:\\definitely-no-such-ffmpeg\\ffmpeg.exe".into());
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::InvalidFfmpeg);
    assert_eq!(StartupError::InvalidFfmpeg.exit_code(), 2);

    // Relative output root is rejected before anything is created.
    let f = Fixture::new("req7");
    let mut map = base_map(&f);
    map.insert("ANQUE_TEST_OUTPUT_DIR".into(), "relative\\out".into());
    assert_eq!(startup_from(&map).unwrap_err(), StartupError::InvalidOutputRoot);
}

#[test]
fn test_mode_does_not_require_or_read_libmpv_settings() {
    let fixture = Fixture::new("nolibmpv");
    // No ANQUE_LIBMPV_PATH at all: starts and answers health.
    let guard = ServerGuard::new(fixture.spawn());
    let resp = get_with_token(guard.port(), &fixture.token, "/v1/health");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.json()["ok"], json!(true));
    assert_eq!(guard.shutdown(), 0);

    // An explicitly bogus ANQUE_LIBMPV_PATH value changes nothing.
    let mut fixture = Fixture::new("nolibmpv2");
    fixture.map.insert("ANQUE_LIBMPV_PATH".into(), "C:\\no\\such\\libmpv-2.dll".into());
    let guard = ServerGuard::new(fixture.spawn());
    let resp = get_with_token(guard.port(), &fixture.token, "/v1/health");
    assert_eq!(resp.status, 200);
    assert_eq!(resp.json()["app_version"], json!(env!("CARGO_PKG_VERSION")));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn ready_file_contains_port_pid_api_version_but_no_token_and_is_removed_on_shutdown() {
    let fixture = Fixture::new("ready");
    let server = fixture.spawn();
    let port = server.port;
    assert_ne!(port, 0);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !fixture.ready.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let text = std::fs::read_to_string(&fixture.ready).expect("ready file written");
    assert!(!text.contains(&fixture.token), "ready file must not contain the token");
    let ready: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(ready["api_version"], json!(1));
    assert_eq!(ready["app_version"], json!(env!("CARGO_PKG_VERSION")));
    assert_eq!(ready["pid"], json!(std::process::id()));
    assert_eq!(ready["port"], json!(port));
    assert!(ready["started_at_unix"].as_u64().unwrap() > 0);

    let health = get_with_token(port, &fixture.token, "/v1/health");
    assert_eq!(health.status, 200);
    assert_eq!(health.header("content-type"), Some("application/json; charset=utf-8"));
    let body = health.json();
    assert_eq!(body["api_version"], json!(1));
    assert_eq!(body["ok"], json!(true));
    assert_eq!(body["app_version"], json!(env!("CARGO_PKG_VERSION")));
    assert_eq!(body["pid"], json!(std::process::id()));
    assert_eq!(body["test_mode"], json!(true));
    assert!(!health.body.contains(&fixture.token));

    let guard = ServerGuard::new(server);
    assert_eq!(guard.shutdown(), 0);
    assert!(!fixture.ready.exists(), "shutdown must remove the ready file");
}

#[test]
fn second_server_refuses_to_clobber_existing_ready_file() {
    let fixture = Fixture::new("clobber");
    std::fs::write(&fixture.ready, b"keep-me").unwrap();
    let err = anque_video_converter::test_hooks::spawn(fixture.startup()).err().expect("second spawn must fail");
    assert!(
        matches!(err, ServerError::Startup(StartupError::ReadyFileExists)),
        "unexpected error: {err:?}"
    );
    assert_eq!(std::fs::read(&fixture.ready).unwrap(), b"keep-me");
    assert_eq!(err.exit_code(), 2);
}

#[test]
fn unauthorized_requests_are_rejected_without_state_change() {
    let fixture = Fixture::new("auth");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let token = fixture.token.clone();
    let prefix = &token[..token.len() / 2];
    let wrong = format!("x{}", &token[1..]);

    let cases: Vec<(&str, Vec<(String, String)>)> = vec![
        ("/v1/health", vec![]),
        ("/v1/health", vec![("Authorization".into(), "Bearer ".into())]),
        ("/v1/health", vec![("Authorization".into(), format!("Bearer {prefix}"))]),
        ("/v1/health", vec![("Authorization".into(), format!("Bearer {wrong}"))]),
        ("/v1/health", vec![("Authorization".into(), format!("Basic {token}"))]),
        ("/v1/health", vec![("Authorization".into(), format!("Bearer {token}x"))]),
        ("/v1/health", vec![("Authorization".into(), format!("Bearer {token}")), ("authorization".into(), format!("Bearer {token}"))]),
        ("/v1/state", vec![]),
        ("/v1/state", vec![("Authorization".into(), format!("Bearer {wrong}"))]),
        ("/v1/events", vec![("Authorization".into(), format!("Bearer {wrong}"))]),
    ];
    for (path, headers) in cases {
        let refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let resp = http_request(port, "GET", path, &refs, &[]);
        assert_eq!(resp.status, 401, "path {path} headers {headers:?}: {}", resp.body);
        assert_eq!(error_code(&resp), "unauthorized");
        assert!(!resp.body.contains(&token), "error response leaked the token");
    }
    // Unauthorized POST /v1/action is also rejected without running anything.
    let body = json!({"action":"set_quality","quality":"high"}).to_string();
    let resp = http_request(
        port,
        "POST",
        "/v1/action",
        &[("Authorization", &format!("Bearer {wrong}")), ("Content-Type", "application/json")],
        body.as_bytes(),
    );
    assert_eq!(resp.status, 401);
    assert_eq!(error_code(&resp), "unauthorized");

    let ok = get_with_token(port, &token, "/v1/health");
    assert_eq!(ok.status, 200);
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn request_limits_and_method_routing_are_stable() {
    let fixture = Fixture::new("limits");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let token = fixture.token.clone();
    let auth = format!("Bearer {token}");

    let not_found = get_with_token(port, &token, "/v1/nope");
    assert_eq!(not_found.status, 404);
    assert_eq!(error_code(&not_found), "not_found");
    assert_eq!(not_found.json()["api_version"], json!(1));

    let wrong_method = http_request(port, "POST", "/v1/health", &[("Authorization", &auth), ("Content-Type", "application/json")], b"{}");
    assert_eq!(wrong_method.status, 405);
    assert_eq!(error_code(&wrong_method), "method_not_allowed");
    assert_eq!(wrong_method.header("allow"), Some("GET"));

    let get_action = http_request(port, "GET", "/v1/action", &[("Authorization", &auth)], &[]);
    assert_eq!(get_action.status, 405);
    assert_eq!(get_action.header("allow"), Some("POST"));

    let chunked = format!(
        "POST /v1/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n"
    );
    let r = raw_http(port, chunked.as_bytes());
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "bad_request");

    let dup_len = format!(
        "POST /v1/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nContent-Length: 2\r\n\r\n{{}}"
    );
    let r = raw_http(port, dup_len.as_bytes());
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "bad_request");

    let bad_len = format!(
        "POST /v1/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: nope\r\n\r\n{{}}"
    );
    let r = raw_http(port, bad_len.as_bytes());
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "bad_request");

    // 28 KiB header block exceeds the 16 KiB header budget.
    let mut huge_header = format!("GET /v1/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nX-Pad: ");
    huge_header.push_str(&"a".repeat(28 * 1024));
    huge_header.push_str("\r\n\r\n");
    let r = raw_http(port, huge_header.as_bytes());
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "bad_request");

    // Body over 1 MiB is rejected with 413.
    let big_body = format!("{{\"action\":\"set_quality\",\"quality\":\"{}\"}}", "x".repeat(1024 * 1024 + 16));
    let r = http_request(port, "POST", "/v1/action", &[("Authorization", &auth), ("Content-Type", "application/json")], big_body.as_bytes());
    assert_eq!(r.status, 413);
    assert_eq!(error_code(&r), "payload_too_large");

    // Non-JSON content type on POST /v1/action is 415.
    let r = http_request(port, "POST", "/v1/action", &[("Authorization", &auth), ("Content-Type", "text/plain")], b"{}");
    assert_eq!(r.status, 415);
    assert_eq!(error_code(&r), "unsupported_media_type");

    // Invalid JSON and non-object JSON both return invalid_json.
    let r = http_request(port, "POST", "/v1/action", &[("Authorization", &auth), ("Content-Type", "application/json")], b"{not json");
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_json");
    let r = http_request(port, "POST", "/v1/action", &[("Authorization", &auth), ("Content-Type", "application/json; charset=utf-8")], b"[1,2]");
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_json");

    assert_eq!(guard.shutdown(), 0);
}

// ---------------------------------------------------------------- Task 3 tests

#[test]
fn state_defaults_include_p0_fields_and_persist_inside_isolated_config() {
    let fixture = Fixture::new("defaults");
    let port = {
        let guard = ServerGuard::new(fixture.spawn());
        let port = guard.port();
        let real = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("anque_video_converter.json"));
        let before = real.as_ref().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok());

        let state = state_of(port, &fixture.token);
        let settings = &state["settings"];
        assert_eq!(state["api_version"], json!(1));
        assert_eq!(settings["template"], json!("h264-mp4"));
        assert_eq!(settings["video_codec"], json!("h264"));
        assert_eq!(settings["backend"], Value::Null);
        assert_eq!(settings["quality"], json!("medium"));
        assert_eq!(settings["prores_profile"], json!("422_hq"));
        assert_eq!(settings["resolution"], json!("source"));
        assert_eq!(settings["file_name_mode"], json!("original"));
        assert_eq!(settings["concurrency"], json!(1));
        assert_eq!(settings["output_content"], json!("full_video"));
        assert_eq!(settings["audio_format"], json!("mp3"));
        assert_eq!(settings["remux_only"], json!(false));
        assert_eq!(settings["loudness"], json!(false));
        assert_eq!(settings["copy_video_stream"], json!(true), "Separate's fast picture path defaults on");
        assert_eq!(settings["language"], json!("en"));
        assert_eq!(settings["theme"], json!("dark"));
        assert!(same_path(Path::new(settings["output_dir"].as_str().unwrap()), &fixture.output_root));
        assert_eq!(state["queue"], json!([]));
        assert_eq!(state["completed"], json!([]));
        assert_eq!(state["batch"], Value::Null);
        assert_eq!(state["last_batch"], Value::Null);

        ok_json(&post_action(port, &fixture.token, json!({"action":"select_template","template":"hevc-mp4"})));
        ok_json(&post_action(port, &fixture.token, json!({"action":"set_quality","quality":"high"})));
        ok_json(&post_action(port, &fixture.token, json!({"action":"set_resolution","resolution":"1080p"})));
        ok_json(&post_action(port, &fixture.token, json!({"action":"set_language","language":"zh"})));
        let state = state_of(port, &fixture.token);
        assert_eq!(state["settings"]["template"], json!("hevc-mp4"));
        assert_eq!(state["settings"]["video_codec"], json!("hevc"));
        assert_eq!(state["settings"]["quality"], json!("high"));
        assert_eq!(state["settings"]["resolution"], json!("1080p"));
        assert_eq!(state["settings"]["language"], json!("zh"));

        let saved = saved_config(&fixture);
        for recipe in [
            "output_template", "encoder", "quality", "resolution", "file_name_mode", "prores_profile",
            "output_content", "audio_format", "remux_only", "loudness", "copy_video_stream",
        ] {
            assert_eq!(saved.get(recipe), None, "{recipe} is session-only and must not be written");
        }
        assert_eq!(saved["language"], json!("zh"));
        assert_eq!(saved["theme"], json!("dark"));
        assert_eq!(saved["concurrency"], json!(1));

        let after = real.as_ref().and_then(|p| std::fs::metadata(p).ok()).and_then(|m| m.modified().ok());
        assert_eq!(before, after, "real %APPDATA% config must not be touched");
        guard.shutdown()
    };
    assert_eq!(port, 0);

    // A new process with the same config keeps the preferences but starts
    // from a brand-new default task draft.
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["language"], json!("zh"));
    assert_eq!(state["settings"]["template"], json!("h264-mp4"));
    assert_eq!(state["settings"]["video_codec"], json!("h264"));
    assert_eq!(state["settings"]["quality"], json!("medium"));
    assert_eq!(state["settings"]["prores_profile"], json!("422_hq"));
    assert_eq!(state["settings"]["resolution"], json!("source"));
    assert_eq!(state["settings"]["file_name_mode"], json!("original"));
    assert_eq!(state["settings"]["output_content"], json!("full_video"));
    assert_eq!(state["settings"]["audio_format"], json!("mp3"));
    assert_eq!(state["settings"]["remux_only"], json!(false));
    assert_eq!(state["settings"]["loudness"], json!(false));
    assert_eq!(state["settings"]["copy_video_stream"], json!(true));
    assert_eq!(state["queue"], json!([]));
    assert_eq!(state["tasks"], json!([]));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn select_template_and_log_clearing_update_state() {
    let fixture = Fixture::new("template_logs");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["backend"], Value::Null);

    ok_json(&post_action(port, &fixture.token, json!({"action":"select_template","template":"hevc-mp4"})));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["template"], json!("hevc-mp4"));
    assert_eq!(state["settings"]["video_codec"], json!("hevc"));
    assert_eq!(state["settings"]["backend"], Value::Null);

    ok_json(&post_action(port, &fixture.token, json!({"action":"select_template","template":"h264-mkv"})));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["template"], json!("h264-mkv"));
    assert_eq!(state["settings"]["video_codec"], json!("h264"));
    assert_eq!(state["settings"]["backend"], Value::Null);

    // Initial log event exists.
    let events = get_with_token(port, &fixture.token, "/v1/events?after=0&timeout_ms=0");
    assert_eq!(events.status, 200, "{}", events.body);
    let body = events.json();
    let last_seq = body["last_seq"].as_u64().unwrap();
    assert!(last_seq >= 1);
    let has_log = body["events"].as_array().unwrap().iter().any(|e| e["type"] == json!("log"));
    assert!(has_log, "expected at least one log event: {}", events.body);

    let cleared = ok_json(&post_action(port, &fixture.token, json!({"action":"clear_log"})));
    assert!(cleared.get("cleared").is_some());

    let after_clear = get_with_token(port, &fixture.token, "/v1/events?after=0&timeout_ms=0");
    assert_eq!(after_clear.status, 200, "{}", after_clear.body);
    let body = after_clear.json();
    assert_eq!(body["last_seq"].as_u64().unwrap(), last_seq, "cursor must not go backwards");
    let logs = body["events"].as_array().unwrap().iter().filter(|e| e["type"] == json!("log")).count();
    assert_eq!(logs, 0, "log event buffer must be cleared: {}", after_clear.body);

    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn p0_batch_settings_change_session_draft_and_stay_out_of_config() {
    let fixture = Fixture::new("p0settings");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"audio_only"})));
    assert_eq!(r["output_content"], json!("audio_only"));
    assert_eq!(r["remux_only"], json!(false));
    assert_eq!(state_of(port, &fixture.token)["settings"]["output_content"], json!("audio_only"));
    assert_eq!(saved_config(&fixture).get("output_content"), None);

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_audio_format","format":"flac"})));
    assert_eq!(r["audio_format"], json!("flac"));
    assert_eq!(state_of(port, &fixture.token)["settings"]["audio_format"], json!("flac"));
    assert_eq!(saved_config(&fixture).get("audio_format"), None);

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_loudness","enabled":true})));
    assert_eq!(r["loudness"], json!(true));
    assert_eq!(state_of(port, &fixture.token)["settings"]["loudness"], json!(true));
    assert_eq!(saved_config(&fixture).get("loudness"), None);

    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"full_video"})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_remux_only","enabled":true})));
    assert_eq!(r["remux_only"], json!(true));
    assert_eq!(r["output_content"], json!("full_video"));
    assert_eq!(r["loudness"], json!(false));
    let settings = &state_of(port, &fixture.token)["settings"];
    assert_eq!(settings["remux_only"], json!(true));
    assert_eq!(settings["loudness"], json!(false));
    assert_eq!(settings["output_content"], json!("full_video"));
    let saved = saved_config(&fixture);
    for recipe in ["remux_only", "loudness", "output_content", "audio_format", "quality", "resolution", "output_template"] {
        assert_eq!(saved.get(recipe), None, "{recipe} must not be written to config");
    }

    let blocked = post_action(port, &fixture.token, json!({"action":"set_loudness","enabled":true}));
    assert_eq!(blocked.status, 409);
    assert_eq!(error_code(&blocked), "loudness_blocked");
    assert_eq!(state_of(port, &fixture.token)["settings"]["loudness"], json!(false));

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"separate"})));
    assert_eq!(r["output_content"], json!("separate"));
    assert_eq!(r["remux_only"], json!(false));
    assert_eq!(state_of(port, &fixture.token)["settings"]["remux_only"], json!(false));

    // Separate's stream-copy switch is a session recipe choice: default on,
    // toggleable, reported truthfully, and never written to the config file.
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_copy_video_stream","enabled":false})));
    assert_eq!(r["copy_video_stream"], json!(false));
    assert_eq!(r["video_stream_copied"], json!(false));
    assert_eq!(r["video_encoding_active"], json!(true));
    assert_eq!(state_of(port, &fixture.token)["settings"]["copy_video_stream"], json!(false));
    assert_eq!(saved_config(&fixture).get("copy_video_stream"), None);
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_copy_video_stream","enabled":true})));
    assert_eq!(r["copy_video_stream"], json!(true));
    assert_eq!(r["video_stream_copied"], json!(true));
    assert_eq!(r["video_encoding_active"], json!(false));
    assert_eq!(r["audio_format"], Value::Null, "the switch does not alter audio choices");
    assert_eq!(state_of(port, &fixture.token)["settings"]["audio_format"], json!("flac"), "audio format set above is preserved");

    // Invalid values, missing and extra fields are 400 invalid_argument.
    for bad in [
        json!({"action":"set_output_content","content":"bogus"}),
        json!({"action":"set_output_content"}),
        json!({"action":"set_output_content","content":"full_video","extra":1}),
        json!({"action":"set_audio_format","format":"ogg"}),
        json!({"action":"set_audio_format"}),
        json!({"action":"set_loudness","enabled":"yes"}),
        json!({"action":"set_loudness"}),
        json!({"action":"set_remux_only","enabled":1}),
        json!({"action":"set_copy_video_stream","enabled":"yes"}),
        json!({"action":"set_copy_video_stream"}),
        json!({"action":"set_copy_video_stream","enabled":true,"extra":1}),
        json!({"action":"set_quality","quality":"ultra"}),
        json!({"action":"set_prores_profile","profile":"4444_xq","extra":true}),
        json!({"action":"set_resolution","resolution":"4k"}),
        json!({"action":"set_language","language":"fr"}),
        json!({"action":"set_theme","theme":"blue"}),
        json!({"action":"set_file_name_mode","mode":"weird"}),
        json!({"action":"select_template","template":"vvc-mp4"}),
    ] {
        let r = post_action(port, &fixture.token, bad.clone());
        assert_eq!(r.status, 400, "expected 400 for {bad}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "invalid_argument", "for {bad}: {}", r.body);
    }
    assert_eq!(guard.shutdown(), 0);

    // Legacy recipe keys in an old config are ignored: the next launch opens
    // a fresh default draft instead of restoring or half-normalising them.
    std::fs::write(
        &fixture.config,
        r#"{"output_content":"audio_only","remux_only":true,"loudness":true,"quality":"high"}"#,
    )
    .unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let settings = &state_of(guard.port(), &fixture.token)["settings"];
    assert_eq!(settings["output_content"], json!("full_video"));
    assert_eq!(settings["audio_format"], json!("mp3"));
    assert_eq!(settings["remux_only"], json!(false));
    assert_eq!(settings["loudness"], json!(false));
    assert_eq!(settings["quality"], json!("medium"));
    assert_eq!(settings["copy_video_stream"], json!(true), "legacy configs open with the new fast-path default");
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn separate_stream_copy_choice_is_frozen_per_task_and_snapshot_edits_stay_isolated() {
    let fixture = Fixture::new("copy_recipe");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let a = task_api_fixture_source(&fixture, "copy-on.mp4");
    let b = task_api_fixture_source(&fixture, "copy-off.mp4");
    let out = fixture.output_root.join("copy-out");

    // Default draft -> Separate starts on the fast path with MP3 audio.
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"separate"})));
    let settings = &state_of(port, &fixture.token)["settings"];
    assert_eq!(settings["copy_video_stream"], json!(true));
    assert_eq!(settings["audio_format"], json!("mp3"));

    // Freeze one task with the default fast path and one with encoding
    // restored. The disabled snapshot keeps its chosen quality/resolution.
    let on = ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue", "paths": [a],
        "params": {"output_content":"separate","backend":"h264_cpu","quality":"low","resolution":"720p","output_dir":out.to_string_lossy()}
    })));
    assert_eq!(on["task"]["kind"], json!("separate"));
    assert_eq!(on["task"]["params"]["copy_video_stream"], json!(true));
    assert_eq!(on["task"]["params"]["video_stream_copied"], json!(true));
    assert_eq!(on["task"]["params"]["video_encoding_active"], json!(false));
    assert_eq!(on["task"]["params"]["audio_format"], json!("mp3"));
    let off = ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue", "paths": [b],
        "params": {"output_content":"separate","copy_video_stream":false,"backend":"h264_cpu","quality":"high","output_dir":out.to_string_lossy()}
    })));
    assert_eq!(off["task"]["params"]["copy_video_stream"], json!(false));
    assert_eq!(off["task"]["params"]["video_stream_copied"], json!(false));
    assert_eq!(off["task"]["params"]["video_encoding_active"], json!(true));

    // Editing the fast snapshot: toggling off in the working copy exposes
    // the encoder options, and updating persists only to that task.
    ok_json(&post_action(port, &fixture.token, json!({"action":"tasks.begin_edit","id":1})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_copy_video_stream","enabled":false})));
    assert_eq!(r["video_encoding_active"], json!(true));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_quality","quality":"high"})));
    let updated = ok_json(&post_action(port, &fixture.token, json!({"action":"tasks.update_snapshot"})));
    assert_eq!(updated["task"]["params"]["copy_video_stream"], json!(false));
    assert_eq!(updated["task"]["params"]["quality"], json!("high"));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["copy_video_stream"], json!(true), "snapshot edit never leaks into the draft");
    assert_eq!(state["settings"]["quality"], json!("medium"));
    assert_eq!(state["tasks"][1]["params"]["quality"], json!("high"), "the other snapshot is untouched");

    // Cancel restores the edited task and the draft exactly.
    ok_json(&post_action(port, &fixture.token, json!({"action":"tasks.begin_edit","id":1})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_copy_video_stream","enabled":true})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"tasks.cancel_edit"})));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["tasks"][0]["params"]["copy_video_stream"], json!(false));
    assert_eq!(state["settings"]["copy_video_stream"], json!(true));

    // A task snapshot with a trim range cannot be handed to the stream-copy
    // fast path; the preflight names the incompatibility without output.
    let r = post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue", "paths": [a],
        "params": {"output_content":"separate","copy_video_stream":true,"backend":"h264_cpu","output_dir":out.to_string_lossy()},
        "extras": [{"trim":{"start_frame":0,"end_frame":11,"fps":24.0}}]
    }));
    assert_eq!(r.status, 400, "{}", r.body);
    assert_eq!(error_code(&r), "invalid_argument");
    let prepared = ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue", "paths": [a],
        "params": {"output_content":"separate","copy_video_stream":false,"backend":"h264_cpu","output_dir":out.to_string_lossy()},
        "extras": [{"trim":{"start_frame":0,"end_frame":11,"fps":24.0}}]
    })));
    assert_eq!(prepared["task"]["params"]["copy_video_stream"], json!(false));
    assert_eq!(prepared["task"]["inputs"][0]["extras"]["trim"]["frames"], json!(12));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn set_output_dir_rejects_escape_and_prefix_sibling() {
    let fixture = Fixture::new("outdir");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let root_str = fixture.output_root.to_string_lossy().into_owned();
    let initial = state_of(port, &fixture.token)["settings"]["output_dir"].as_str().unwrap().to_string();

    let root_name = fixture.output_root.file_name().unwrap().to_string_lossy().into_owned();
    let sibling = format!("{}-evil", root_str);
    let relative_sibling = format!("{}\\..\\{}-evil", root_name, root_name);
    for bad in [
        "..\\outside".to_string(),
        "C:\\Temp\\anque-evil-outside".to_string(),
        sibling.clone(),
        relative_sibling,
    ] {
        let r = post_action(port, &fixture.token, json!({"action":"set_output_dir","path":bad}));
        assert_eq!(r.status, 400, "expected 400 for {bad}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "invalid_argument");
        let now = state_of(port, &fixture.token)["settings"]["output_dir"].as_str().unwrap().to_string();
        assert_eq!(now, initial, "output_dir must not change after rejected path {bad}");
    }
    assert!(!Path::new(&sibling).exists(), "prefix sibling must not be created");
    assert!(!Path::new("C:\\Temp\\anque-evil-outside").exists());

    let nested = fixture.output_root.join("nested").join("out");
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":nested.to_string_lossy()})));
    let returned = r["output_dir"].as_str().unwrap();
    assert_eq!(returned, state_of(port, &fixture.token)["settings"]["output_dir"].as_str().unwrap());
    assert!(same_path(Path::new(returned), &nested));
    assert!(nested.is_dir(), "nested output dir must be created");
    assert!(same_path(Path::new(saved_config(&fixture)["output_dir"].as_str().unwrap()), &nested));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn original_filename_mode_is_forced_when_source_shares_output_directory() {
    let fixture = Fixture::new("filename");
    let source = fixture.output_root.join("shared.mp4");
    std::fs::write(&source, b"fake video").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":fixture.output_root.to_string_lossy()})));
    assert!(same_path(Path::new(r["output_dir"].as_str().unwrap()), &fixture.output_root));
    let added = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    assert_eq!(added["added"].as_array().unwrap().len(), 1);

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_file_name_mode","mode":"original"})));
    assert_eq!(r["forced"], json!(true));
    assert_eq!(r["file_name_mode"], json!("random_suffix"));
    assert_eq!(state_of(port, &fixture.token)["settings"]["file_name_mode"], json!("random_suffix"));
    assert_eq!(saved_config(&fixture).get("file_name_mode"), None, "filename mode is a session recipe, not a saved preference");

    let out2 = fixture.output_root.join("out2");
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out2.to_string_lossy()})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_file_name_mode","mode":"original"})));
    assert_eq!(r["forced"], json!(false));
    assert_eq!(r["file_name_mode"], json!("original"));
    assert_eq!(state_of(port, &fixture.token)["settings"]["file_name_mode"], json!("original"));
    assert_eq!(saved_config(&fixture).get("file_name_mode"), None);
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn add_files_validates_dedupes_and_auto_attaches_external_subtitles() {
    let fixture = Fixture::new("addfiles");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("a.mp4");
    let b = src_dir.join("b.MKV");
    let txt = src_dir.join("notes.txt");
    std::fs::write(&a, b"fake-a").unwrap();
    std::fs::write(&b, b"fake-b").unwrap();
    std::fs::write(&txt, b"text").unwrap();
    let zh = src_dir.join("a.zh.srt");
    let en = src_dir.join("a.en.ass");
    std::fs::write(&zh, b"1\n00:00:00,000 --> 00:00:01,000\nhi\n").unwrap();
    std::fs::write(&en, b"[Script Info]\n").unwrap();
    let missing = src_dir.join("missing.mp4");
    let upper_a = src_dir.join("A.MP4");

    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let paths = json!([
        a.to_string_lossy(), missing.to_string_lossy(), txt.to_string_lossy(),
        a.to_string_lossy(), upper_a.to_string_lossy(),
    ]);
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":paths})));
    let added = r["added"].as_array().unwrap();
    assert_eq!(added.len(), 1, "{}", r);
    assert_eq!(added[0]["id"], json!(1));
    assert_eq!(Path::new(added[0]["path"].as_str().unwrap()), a.as_path());
    let subs: Vec<String> = added[0]["subtitles"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(subs.len(), 2, "{subs:?}");
    assert!(subs[0].to_lowercase().ends_with("a.zh.srt"));
    assert!(subs[1].to_lowercase().ends_with("a.en.ass"));
    let skipped = r["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 4, "{skipped:?}");
    let reason_for = |needle: &str| -> String {
        skipped
            .iter()
            .find(|s| s["path"].as_str().unwrap().to_lowercase().ends_with(needle))
            .unwrap_or_else(|| panic!("no skipped entry for {needle}: {skipped:?}"))["reason"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(reason_for("missing.mp4"), "not_a_file");
    assert_eq!(reason_for("notes.txt"), "unsupported_extension");
    assert_eq!(skipped.iter().filter(|s| s["reason"] == json!("duplicate_pending")).count(), 2);

    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"].as_array().unwrap().len(), 1);
    assert_eq!(state["queue"][0]["id"], json!(1));
    assert_eq!(state["queue"][0]["extras"]["subtitles"], json!(subs));
    assert_eq!(state["queue"][0]["extras"]["trim"], Value::Null);
    assert_eq!(state["queue"][0]["extras"]["removed_subtitles"], json!([]));

    // Add a second file: ids keep increasing.
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[b.to_string_lossy()]})));
    assert_eq!(r["added"][0]["id"], json!(2));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"][1]["id"], json!(2));

    // Planned extension follows P0 content/audio format.
    let planned0 = state["queue"][0]["planned"].as_str().unwrap().to_string();
    assert!(planned0.to_lowercase().ends_with(".mp4"), "{planned0}");
    assert_eq!(state["queue"][0]["planned_sidecar"], Value::Null);
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"audio_only"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_audio_format","format":"flac"})));
    let state = state_of(port, &fixture.token);
    assert!(state["queue"][0]["planned"].as_str().unwrap().to_lowercase().ends_with(".flac"));
    assert_eq!(state["queue"][0]["planned_sidecar"], Value::Null);
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"separate"})));
    let state = state_of(port, &fixture.token);
    assert!(state["queue"][0]["planned"].as_str().unwrap().to_lowercase().ends_with(".mp4"));
    let side = state["queue"][0]["planned_sidecar"].as_str().unwrap().to_string();
    assert!(side.to_lowercase().ends_with("_audio.flac"), "{side}");
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"video_only"})));
    let state = state_of(port, &fixture.token);
    assert!(state["queue"][0]["planned"].as_str().unwrap().to_lowercase().ends_with(".mp4"));
    assert_eq!(state["queue"][0]["planned_sidecar"], Value::Null);

    // Argument validation.
    let empty = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[]})));
    assert_eq!(empty["added"], json!([]));
    let too_many: Vec<String> = (0..513).map(|i| format!("x{i}.mp4")).collect();
    for bad in [
        json!({"action":"add_files"}),
        json!({"action":"add_files","paths":"not-an-array"}),
        json!({"action":"add_files","paths":[1,2]}),
        json!({"action":"add_files","paths":too_many}),
    ] {
        let r = post_action(port, &fixture.token, bad.clone());
        assert_eq!(r.status, 400, "expected 400 for {bad}: {}", r.body);
        assert_eq!(error_code(&r), "invalid_argument");
    }
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn queue_actions_and_error_codes_are_stable() {
    let fixture = Fixture::new("queue");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("a.mp4");
    let b = src_dir.join("b.mkv");
    std::fs::write(&a, b"a").unwrap();
    std::fs::write(&b, b"b").unwrap();
    std::fs::write(src_dir.join("a.zh.srt"), b"sub").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();

    // Unknown action vs invalid argument.
    let r = post_action(port, &fixture.token, json!({"action":"do_something_else"}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "unknown_action");
    let r = post_action(port, &fixture.token, json!({"action":"set_theme"}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");
    let r = post_action(port, &fixture.token, json!({}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");

    for bad in [json!(0), json!(17), json!("3"), json!(-1), json!(1.5)] {
        let r = post_action(port, &fixture.token, json!({"action":"set_concurrency","value":bad}));
        assert_eq!(r.status, 400, "concurrency {bad}: {}", r.body);
        assert_eq!(error_code(&r), "invalid_argument");
    }
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_concurrency","value":4})));
    assert_eq!(r["concurrency"], json!(4));
    assert_eq!(state_of(port, &fixture.token)["settings"]["concurrency"], json!(4));

    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy(), b.to_string_lossy()]})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"remove_pending","ids":[1,999]})));
    assert_eq!(r["removed"], json!(1));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"].as_array().unwrap().len(), 1);
    assert_eq!(state["queue"][0]["id"], json!(2));
    // Re-adding a removed video discovers its subtitle again and has no old extras.
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));
    assert_eq!(r["added"][0]["subtitles"].as_array().unwrap().len(), 1);
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"clear_queue"})));
    assert_eq!(r["cleared"], json!(2));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"], json!([]));
    assert_eq!(state["completed"], json!([]));

    let r = post_action(port, &fixture.token, json!({"action":"requeue_failed","id":999}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");
    let r = post_action(port, &fixture.token, json!({"action":"requeue_failed"}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"clear_completed"})));
    assert_eq!(r["cleared"], json!(0));
    let r = post_action(port, &fixture.token, json!({"action":"remove_pending","ids":"bad"}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");
    assert_eq!(guard.shutdown(), 0);
}

// ---------------------------------------------------------------- Task 5 tests

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn fixture_with_dummy_ffmpeg(tag: &str) -> Fixture {
    let mut f = Fixture::new(tag);
    let dummy = f.root.join("dummy-ffmpeg.exe");
    std::fs::write(&dummy, b"").unwrap();
    f.map.insert("ANQUE_TEST_FFMPEG".into(), dummy.to_string_lossy().into_owned());
    f
}

fn ffmpeg_path() -> String {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor").join("ffmpeg").join("ffmpeg.exe");
    if vendor.is_file() {
        return vendor.to_string_lossy().into_owned();
    }
    if let Ok(env_path) = std::env::var("ANQUE_TEST_FFMPEG") {
        if Path::new(&env_path).is_file() {
            return env_path;
        }
    }
    let fallback = Path::new("C:\\Program Files\\ffmpeg\\bin\\ffmpeg.exe");
    if fallback.is_file() {
        return fallback.to_string_lossy().into_owned();
    }
    panic!("no ffmpeg executable found (vendor/ffmpeg/ffmpeg.exe, ANQUE_TEST_FFMPEG, or C:\\Program Files\\ffmpeg\\bin\\ffmpeg.exe)");
}

fn fixture_with_ffmpeg(tag: &str) -> Fixture {
    let mut f = Fixture::new(tag);
    f.map.insert("ANQUE_TEST_FFMPEG".into(), ffmpeg_path());
    f
}

fn run_ff(ff: &str, args: &[&str]) {
    let out = std::process::Command::new(ff).args(args).output().expect("run ffmpeg");
    assert!(out.status.success(), "ffmpeg {:?} failed:\n{}", args, String::from_utf8_lossy(&out.stderr));
}

#[test]
fn trim_actions_validate_and_store_per_item() {
    let fixture = Fixture::new("trim");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("a.mp4");
    let b = src_dir.join("b.mp4");
    std::fs::write(&a, b"a").unwrap();
    std::fs::write(&b, b"b").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy(), b.to_string_lossy()]})));

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":37,"end_frame":143,"fps":25.0})));
    assert_eq!(r["id"], json!(1));
    assert_eq!(r["start_frame"], json!(37));
    assert_eq!(r["end_frame"], json!(143));
    assert_eq!(r["frames"], json!(107));
    assert!(approx(r["start_sec"].as_f64().unwrap(), 1.48));
    assert!(approx(r["end_sec"].as_f64().unwrap(), 5.76));
    let state = state_of(port, &fixture.token);
    let trim = &state["queue"][0]["extras"]["trim"];
    assert_eq!(trim["start_frame"], json!(37));
    assert_eq!(trim["end_frame"], json!(143));
    assert_eq!(trim["frames"], json!(107));
    assert!(approx(trim["start_sec"].as_f64().unwrap(), 1.48));
    assert!(approx(trim["end_sec"].as_f64().unwrap(), 5.76));
    assert_eq!(state["queue"][1]["extras"]["trim"], Value::Null, "extras are per item");

    // Default fps is 25.
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":24})));
    assert_eq!(r["frames"], json!(25));
    assert!(approx(r["start_sec"].as_f64().unwrap(), 0.0));
    assert!(approx(r["end_sec"].as_f64().unwrap(), 1.0));
    let expected = anque_video_converter::p0::FrameRange::new(0, 24).unwrap();
    let state = state_of(port, &fixture.token);
    assert!(approx(state["queue"][0]["extras"]["trim"]["end_sec"].as_f64().unwrap(), expected.end_sec));

    // Invalid arguments leave the stored trim untouched.
    for bad in [
        json!({"action":"set_trim","id":1,"start_frame":143,"end_frame":37,"fps":25.0}),
        json!({"action":"set_trim","id":1,"start_frame":-1,"end_frame":10}),
        json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10,"fps":0}),
        json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10,"fps":241.0}),
        json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10,"fps":-5.0}),
        json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10,"fps":"25"}),
        json!({"action":"set_trim","id":1,"start_frame":0}),
        json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10,"extra":true}),
        json!({"action":"set_trim","id":1,"start_frame":1.5,"end_frame":10}),
        json!({"action":"set_trim","id":999,"start_frame":0,"end_frame":10}),
        json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":1000000}),
        json!({"action":"set_trim","id":"1","start_frame":0,"end_frame":10}),
    ] {
        let r = post_action(port, &fixture.token, bad.clone());
        assert_eq!(r.status, 400, "expected 400 for {bad}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "invalid_argument", "for {bad}: {}", r.body);
    }
    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"][0]["extras"]["trim"]["frames"], json!(25), "invalid set_trim must not change extras");

    // clear_trim.
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"clear_trim","id":1})));
    assert_eq!(r["trim"], json!(false));
    assert_eq!(state_of(port, &fixture.token)["queue"][0]["extras"]["trim"], Value::Null);
    let r = post_action(port, &fixture.token, json!({"action":"clear_trim","id":999}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");

    // Remux interactions.
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_remux_only","enabled":true})));
    let r = post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10}));
    assert_eq!(r.status, 409);
    assert_eq!(error_code(&r), "remux_blocked");
    assert_eq!(state_of(port, &fixture.token)["queue"][0]["extras"]["trim"], Value::Null);
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_remux_only","enabled":false})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10})));
    let r = post_action(port, &fixture.token, json!({"action":"set_remux_only","enabled":true}));
    assert_eq!(r.status, 409);
    assert_eq!(error_code(&r), "remux_blocked");
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["remux_only"], json!(false));
    assert_eq!(state["queue"][0]["extras"]["trim"]["frames"], json!(11));

    // Extras are memory-only and never written into the config file.
    let saved = saved_config(&fixture);
    assert!(saved.get("extras").is_none());
    assert!(saved.get("trim").is_none());
    assert!(saved.get("subtitles").is_none());
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn subtitles_actions_replace_paths_validate_and_dedupe() {
    let mut fixture = fixture_with_dummy_ffmpeg("subs");
    let src_dir = fixture.root.join("src");
    let subs_dir = fixture.root.join("subs");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&subs_dir).unwrap();
    let a = src_dir.join("a.mp4");
    std::fs::write(&a, b"a").unwrap();
    let s1 = subs_dir.join("s1.SRT");
    let s2 = subs_dir.join("s2.ass");
    let s3 = subs_dir.join("s3.ssa");
    let s4 = subs_dir.join("s4.vtt");
    let bad_txt = subs_dir.join("bad.txt");
    let bad_sup = subs_dir.join("bad.sup");
    for p in [&s1, &s2, &s3, &s4, &bad_txt, &bad_sup] {
        std::fs::write(p, b"subtitle").unwrap();
    }
    let missing = subs_dir.join("missing.srt");
    // Ensure a clean startup config path.
    let _ = &mut fixture.map;
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));

    for bad in [
        json!({"action":"set_subtitles","id":1,"paths":[missing.to_string_lossy()]}),
        json!({"action":"set_subtitles","id":1,"paths":[bad_txt.to_string_lossy()]}),
        json!({"action":"set_subtitles","id":1,"paths":[bad_sup.to_string_lossy()]}),
        json!({"action":"set_subtitles","id":1,"paths":[123]}),
        json!({"action":"set_subtitles","id":1}),
        json!({"action":"set_subtitles","id":1,"paths":"x.srt"}),
        json!({"action":"set_subtitles","id":999,"paths":[]}),
        json!({"action":"set_subtitles","id":1,"paths":(0..33).map(|i| format!("x{i}.srt")).collect::<Vec<_>>()}),
    ] {
        let r = post_action(port, &fixture.token, bad.clone());
        assert_eq!(r.status, 400, "expected 400 for {bad}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "invalid_argument", "for {bad}: {}", r.body);
    }
    assert_eq!(state_of(port, &fixture.token)["queue"][0]["extras"]["subtitles"], json!([]));

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_subtitles","id":1,"paths":[s1.to_string_lossy(), s2.to_string_lossy()]})));
    assert_eq!(r["subtitles"].as_array().unwrap().len(), 2);
    assert_eq!(state_of(port, &fixture.token)["queue"][0]["extras"]["subtitles"], r["subtitles"]);

    // Case-insensitive de-duplication keeps the first spelling.
    let upper_s1 = s1.to_string_lossy().to_uppercase();
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_subtitles","id":1,"paths":[s1.to_string_lossy(), upper_s1, s1.to_string_lossy()]})));
    let dedup = r["subtitles"].as_array().unwrap();
    assert_eq!(dedup.len(), 1);
    assert_eq!(dedup[0], json!(s1.to_string_lossy()));

    // All accepted text extensions (case-insensitive).
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_subtitles","id":1,"paths":[s1.to_string_lossy(), s2.to_string_lossy(), s3.to_string_lossy(), s4.to_string_lossy()]})));
    assert_eq!(r["subtitles"].as_array().unwrap().len(), 4);
    assert_eq!(state_of(port, &fixture.token)["queue"][0]["extras"]["subtitles"].as_array().unwrap().len(), 4);

    // Empty array clears.
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_subtitles","id":1,"paths":[]})));
    assert_eq!(r["subtitles"], json!([]));
    assert_eq!(state_of(port, &fixture.token)["queue"][0]["extras"]["subtitles"], json!([]));

    // Container compatibility precheck happens before ffmpeg checks:
    // Mp4 allows ASS (falls through to ffmpeg_unavailable with the dummy binary),
    // MOV rejects ASS with subtitle_incompatible.
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_subtitles","id":1,"paths":[s2.to_string_lossy()]})));
    let r = post_action(port, &fixture.token, json!({"action":"start"}));
    assert_eq!(r.status, 503, "{} {}", r.status, r.body);
    assert_eq!(error_code(&r), "ffmpeg_unavailable");
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_template","template":"prores-mov"})));
    let r = post_action(port, &fixture.token, json!({"action":"start"}));
    assert_eq!(r.status, 409, "{} {}", r.status, r.body);
    assert_eq!(error_code(&r), "subtitle_incompatible");
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn removed_subtitles_are_normalized_per_item() {
    let fixture = Fixture::new("removed_subs");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("a.mp4");
    std::fs::write(&a, b"a").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_removed_subtitles","id":1,"ordinals":[2,0,2]})));
    assert_eq!(r["removed_subtitles"], json!([0, 2]));
    assert_eq!(state_of(port, &fixture.token)["queue"][0]["extras"]["removed_subtitles"], json!([0, 2]));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_removed_subtitles","id":1,"ordinals":[]})));
    assert_eq!(r["removed_subtitles"], json!([]));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_removed_subtitles","id":1,"ordinals":[1]})));

    let too_many: Vec<i64> = (0..65).collect();
    for bad in [
        json!({"action":"set_removed_subtitles","id":1,"ordinals":[-1]}),
        json!({"action":"set_removed_subtitles","id":1,"ordinals":[1.5]}),
        json!({"action":"set_removed_subtitles","id":1,"ordinals":["1"]}),
        json!({"action":"set_removed_subtitles","id":1,"ordinals":[256]}),
        json!({"action":"set_removed_subtitles","id":1,"ordinals":too_many}),
        json!({"action":"set_removed_subtitles","id":1}),
        json!({"action":"set_removed_subtitles","id":1,"ordinals":[0],"extra":1}),
        json!({"action":"set_removed_subtitles","id":999,"ordinals":[0]}),
    ] {
        let r = post_action(port, &fixture.token, bad.clone());
        assert_eq!(r.status, 400, "expected 400 for {bad}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "invalid_argument", "for {bad}: {}", r.body);
    }
    assert_eq!(state_of(port, &fixture.token)["queue"][0]["extras"]["removed_subtitles"], json!([1]));

    // remove_pending clears extras; re-adding gives a fresh id with default extras.
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"remove_pending","ids":[1]})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));
    let new_id = r["added"][0]["id"].as_u64().unwrap();
    assert_eq!(new_id, 2);
    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"][0]["id"], json!(2));
    assert_eq!(state["queue"][0]["extras"]["trim"], Value::Null);
    assert_eq!(state["queue"][0]["extras"]["removed_subtitles"], json!([]));

    // clear_queue also clears extras.
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_removed_subtitles","id":2,"ordinals":[3]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":2,"start_frame":0,"end_frame":5})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"clear_queue"})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));
    assert_eq!(r["added"][0]["id"], json!(3));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"][0]["extras"]["trim"], Value::Null);
    assert_eq!(state["queue"][0]["extras"]["removed_subtitles"], json!([]));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn extras_lifecycle_follows_queue_and_completed() {
    let fixture = Fixture::new("extras_lifecycle");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("movie.mp4");
    std::fs::write(&a, b"a").unwrap();
    let srt = src_dir.join("movie.zh.srt");
    std::fs::write(&srt, b"1\n00:00:00,000 --> 00:00:01,000\nhello\n").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));
    assert_eq!(r["added"][0]["id"], json!(1));
    assert_eq!(r["added"][0]["subtitles"].as_array().unwrap().len(), 1);
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":2,"end_frame":8})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"remove_pending","ids":[1]})));

    // Re-add rediscovers the external subtitle and has no stale trim.
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));
    assert_eq!(r["added"][0]["id"], json!(2));
    assert_eq!(r["added"][0]["subtitles"].as_array().unwrap().len(), 1);
    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"][0]["id"], json!(2));
    assert_eq!(state["queue"][0]["extras"]["trim"], Value::Null);
    assert_eq!(state["queue"][0]["extras"]["subtitles"], r["added"][0]["subtitles"]);

    ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":2,"start_frame":0,"end_frame":3})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"clear_queue"})));
    assert_eq!(r["cleared"], json!(1));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));
    assert_eq!(r["added"][0]["id"], json!(3));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"][0]["extras"]["trim"], Value::Null);
    assert_eq!(state["queue"][0]["extras"]["subtitles"].as_array().unwrap().len(), 1);

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"clear_completed"})));
    assert_eq!(r["cleared"], json!(0));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn dummy_ffmpeg_yields_ffmpeg_unavailable_for_probe_and_list() {
    let fixture = fixture_with_dummy_ffmpeg("dummyff");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("a.mp4");
    std::fs::write(&a, b"not really a video").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));

    let files_before = list_files_recursive(&fixture.output_root);
    for body in [
        json!({"action":"probe_clip","id":1}),
        json!({"action":"list_embedded_subtitles","id":1}),
        json!({"action":"extract_subtitle","id":1,"ordinal":0}),
    ] {
        let r = post_action(port, &fixture.token, body.clone());
        assert_eq!(r.status, 503, "expected 503 for {body}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "ffmpeg_unavailable", "for {body}: {}", r.body);
    }
    assert_eq!(list_files_recursive(&fixture.output_root), files_before, "no extraction file may be created");

    for bad in [
        json!({"action":"probe_clip","id":999}),
        json!({"action":"list_embedded_subtitles","id":999}),
        json!({"action":"probe_clip"}),
        json!({"action":"probe_clip","id":1,"extra":1}),
        json!({"action":"extract_subtitle","id":1,"ordinal":-1}),
        json!({"action":"extract_subtitle","id":1,"ordinal":"0"}),
        json!({"action":"extract_subtitle","id":999,"ordinal":0}),
    ] {
        let r = post_action(port, &fixture.token, bad.clone());
        assert_eq!(r.status, 400, "expected 400 for {bad}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "invalid_argument", "for {bad}: {}", r.body);
    }
    assert_eq!(guard.shutdown(), 0);
}

fn list_files_recursive(dir: &Path) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<String>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    out.push(path.to_string_lossy().into_owned());
                }
            }
        }
    }
    walk(dir, &mut out);
    out.sort();
    out
}

// ---------------------------------------------------------------- Task 5 ignored e2e

#[test]
#[ignore]
fn real_probe_clip_reads_generated_source_metadata() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_probe");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("clip.mp4");
    run_ff(
        &ff,
        &[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-t", "2", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "128k", "-shortest", source.to_str().unwrap(),
        ],
    );
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"probe_clip","id":1})));
    eprintln!("probe_clip: {r}");
    assert_eq!(r["id"], json!(1));
    assert!((r["fps"].as_f64().unwrap() - 25.0).abs() < 0.1);
    assert_eq!(r["width"], json!(160));
    assert_eq!(r["height"], json!(90));
    assert!((r["duration_sec"].as_f64().unwrap() - 2.0).abs() < 0.3);
    let total = r["total_frames"].as_u64().unwrap();
    assert!((49..=51).contains(&total), "total_frames {total}");
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":5,"end_frame":29,"fps":25.0})));
    assert_eq!(r["frames"], json!(25));
    assert!(approx(r["start_sec"].as_f64().unwrap(), 0.2));
    assert!(approx(r["end_sec"].as_f64().unwrap(), 1.2));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn real_list_and_extract_embedded_subtitle_never_overwrites() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_subs");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let srt = src_dir.join("sub.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nHello subtitle\n").unwrap();
    let source = src_dir.join("clip.mkv");
    run_ff(
        &ff,
        &[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-i", srt.to_str().unwrap(),
            "-t", "2", "-map", "0:v", "-map", "1:a", "-map", "2:s",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "128k", "-c:s", "subrip",
            "-metadata:s:s:0", "language=chi", source.to_str().unwrap(),
        ],
    );
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let out_dir = fixture.output_root.join("out");
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));

    let listed = ok_json(&post_action(port, &fixture.token, json!({"action":"list_embedded_subtitles","id":1})));
    let streams = listed["streams"].as_array().unwrap();
    assert_eq!(streams.len(), 1, "{listed}");
    assert_eq!(streams[0]["ordinal"], json!(0));
    assert_eq!(streams[0]["codec"], json!("subrip"));
    assert_eq!(streams[0]["language"], json!("chi"));
    assert_eq!(streams[0]["is_text"], json!(true));

    let first = ok_json(&post_action(port, &fixture.token, json!({"action":"extract_subtitle","id":1,"ordinal":0})));
    let first_path = PathBuf::from(first["path"].as_str().unwrap());
    assert_eq!(first_path.file_name().unwrap().to_string_lossy(), "clip.chi.sub1.srt");
    assert!(same_path(first_path.parent().unwrap(), &out_dir));
    assert!(first["bytes"].as_u64().unwrap() > 0);
    let first_bytes = std::fs::read(&first_path).unwrap();
    assert!(!first_bytes.is_empty());

    let second = ok_json(&post_action(port, &fixture.token, json!({"action":"extract_subtitle","id":1,"ordinal":0})));
    let second_path = PathBuf::from(second["path"].as_str().unwrap());
    assert_eq!(second_path.file_name().unwrap().to_string_lossy(), "clip.chi.sub1 (2).srt");
    assert!(second["bytes"].as_u64().unwrap() > 0);
    assert_eq!(std::fs::read(&first_path).unwrap(), first_bytes, "first extraction must stay intact");
    assert!(second_path.is_file());

    let files_before = list_files_recursive(&out_dir);
    let r = post_action(port, &fixture.token, json!({"action":"extract_subtitle","id":1,"ordinal":1}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");
    assert_eq!(list_files_recursive(&out_dir), files_before);
    assert_eq!(guard.shutdown(), 0);
}

// ---------------------------------------------------------------- Task 6 helpers

fn make_av_clip(ff: &str, path: &Path, seconds: f64, size: &str, fps: u32, audio: bool) {
    let mut args: Vec<String> = vec![
        "-hide_banner".into(), "-loglevel".into(), "error".into(), "-y".into(),
        "-f".into(), "lavfi".into(), "-i".into(), format!("testsrc2=s={size}:r={fps}"),
    ];
    if audio {
        args.extend(["-f".into(), "lavfi".into(), "-i".into(), "sine=frequency=440:sample_rate=48000".into()]);
    }
    args.extend([
        "-t".into(), format!("{seconds}"), "-c:v".into(), "libx264".into(), "-preset".into(), "ultrafast".into(),
        "-pix_fmt".into(), "yuv420p".into(), "-g".into(), fps.to_string(),
    ]);
    if audio {
        args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "128k".into(), "-shortest".into()]);
    } else {
        args.push("-an".into());
    }
    args.push(path.to_string_lossy().into_owned());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_ff(ff, &refs);
}

fn wait_batch_events(port: u16, token: &str, after: &mut u64, batch_id: u64, timeout: Duration) -> Vec<Value> {
    let deadline = Instant::now() + timeout;
    let mut out: Vec<Value> = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let brief: Vec<&Value> = out.iter().filter(|e| e["type"] != json!("log") && e["type"] != json!("file_progress")).collect();
            panic!("timed out waiting for batch {batch_id}; events so far: {brief:?}");
        }
        let timeout_ms = remaining.as_millis().min(2000).max(1);
        let path = format!("/v1/events?after={}&timeout_ms={}&limit=500", *after, timeout_ms);
        let resp = get_with_token(port, token, &path);
        assert_eq!(resp.status, 200, "events failed: {} {}", resp.status, resp.body);
        let body = resp.json();
        let events = body["events"].as_array().unwrap().clone();
        for ev in events {
            let seq = ev["seq"].as_u64().unwrap();
            assert!(seq > *after, "seq {seq} must be greater than cursor {}", *after);
            *after = seq;
            let done = ev["type"] == json!("batch_finished") && ev["batch_id"] == json!(batch_id);
            out.push(ev);
            if done {
                return out;
            }
        }
    }
}

fn events_for<'a>(events: &'a [Value], kind: &str, batch_id: u64) -> Vec<&'a Value> {
    events
        .iter()
        .filter(|e| e["type"] == json!(kind) && e["batch_id"] == json!(batch_id))
        .collect()
}

fn banner(ff: &str, path: &Path) -> String {
    let out = std::process::Command::new(ff).args(["-hide_banner", "-i"]).arg(path).output().expect("run ffmpeg -i");
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn assert_work_cleaned(output_dir: &Path) {
    let base = output_dir.join(".anque-video-converter");
    if base.exists() {
        let work = base.join("work");
        if work.exists() {
            let left: Vec<_> = std::fs::read_dir(&work).unwrap().flatten().collect();
            assert!(left.is_empty(), "work directory left behind: {left:?}");
        }
    }
}

// ---------------------------------------------------------------- Task 6 non-ignore tests

#[test]
fn events_timeout_returns_empty_200_with_cursor() {
    let fixture = Fixture::new("events_timeout");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    // The session logs one startup line (Task 3); clearing logs leaves an empty
    // ring while the cursor stays at 1.
    ok_json(&post_action(port, &fixture.token, json!({"action":"clear_log"})));
    let before = get_with_token(port, &fixture.token, "/v1/events?after=0&timeout_ms=0");
    assert_eq!(before.status, 200);
    let last_seq = before.json()["last_seq"].as_u64().unwrap();
    assert_eq!(last_seq, 1);
    assert_eq!(before.json()["events"], json!([]));
    assert_eq!(before.json()["next_after"], json!(0));

    let started = Instant::now();
    let resp = get_with_token(port, &fixture.token, &format!("/v1/events?after={last_seq}&timeout_ms=150"));
    let elapsed = started.elapsed();
    assert_eq!(resp.status, 200, "{}", resp.body);
    assert!(elapsed >= Duration::from_millis(120), "timeout returned too early: {elapsed:?}");
    assert!(elapsed < Duration::from_secs(3), "timeout returned too late: {elapsed:?}");
    let body = resp.json();
    assert_eq!(body["events"], json!([]));
    assert_eq!(body["next_after"], json!(last_seq));
    assert_eq!(body["last_seq"], json!(last_seq));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn invalid_events_parameters_are_rejected() {
    let fixture = Fixture::new("events_invalid");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    for query in [
        "timeout_ms=30001",
        "limit=0",
        "limit=501",
        "after=abc",
        "timeout_ms=-1",
        "limit=x",
        "after=0&after=1",
        "timeout_ms=1&timeout_ms=2",
        "unknown=1",
        "after",
    ] {
        let r = get_with_token(port, &fixture.token, &format!("/v1/events?{query}"));
        assert_eq!(r.status, 400, "query {query}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "invalid_argument", "query {query}");
    }
    let ok = get_with_token(port, &fixture.token, "/v1/events?after=0&timeout_ms=0&limit=500");
    assert_eq!(ok.status, 200, "{}", ok.body);
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn unknown_or_wrong_codec_backend_is_rejected() {
    let fixture = Fixture::new("backend_invalid");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let r = post_action(port, &fixture.token, json!({"action":"select_backend","backend":"no_such"}));
    assert_eq!(r.status, 400, "{}", r.body);
    assert_eq!(error_code(&r), "invalid_argument");
    let r = post_action(port, &fixture.token, json!({"action":"select_backend","backend":"hevc_cpu"}));
    assert_eq!(r.status, 400, "{}", r.body);
    assert_eq!(error_code(&r), "invalid_argument");
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["backend"], Value::Null);
    let r = post_action(port, &fixture.token, json!({"action":"start"}));
    assert_eq!(r.status, 409, "{}", r.body);
    assert_eq!(error_code(&r), "no_files");
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn start_prechecks_p0_conflicts_before_spawning() {
    // Empty queue, then valid queue with an unusable ffmpeg binary.
    let fixture = fixture_with_dummy_ffmpeg("prechecks1");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("a.mp4");
    std::fs::write(&a, b"fake").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let r = post_action(port, &fixture.token, json!({"action":"start"}));
    assert_eq!(r.status, 409);
    assert_eq!(error_code(&r), "no_files");
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));
    let r = post_action(port, &fixture.token, json!({"action":"start"}));
    assert_eq!(r.status, 503, "{} {}", r.status, r.body);
    assert_eq!(error_code(&r), "ffmpeg_unavailable");
    assert_eq!(guard.shutdown(), 0);

    // A legacy remux+loudness config is ignored on launch: the new draft is
    // the clean default (full video, remux off, loudness off).
    let fixture = Fixture::new("prechecks2");
    std::fs::write(
        &fixture.config,
        r#"{"output_content":"full_video","remux_only":true,"loudness":true}"#,
    )
    .unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let settings = &state_of(guard.port(), &fixture.token)["settings"];
    assert_eq!(settings["remux_only"], json!(false));
    assert_eq!(settings["loudness"], json!(false));
    assert_eq!(settings["output_content"], json!("full_video"));
    assert_eq!(guard.shutdown(), 0);

    // ASS in MOV is rejected before ffmpeg availability is checked.
    let mut fixture = fixture_with_dummy_ffmpeg("prechecks3");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("a.mp4");
    let ass = src_dir.join("s.ass");
    std::fs::write(&a, b"fake").unwrap();
    std::fs::write(&ass, b"[Script Info]\n").unwrap();
    let _ = &mut fixture.map;
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[a.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_subtitles","id":1,"paths":[ass.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_template","template":"prores-mov"})));
    let r = post_action(port, &fixture.token, json!({"action":"start"}));
    assert_eq!(r.status, 409, "{} {}", r.status, r.body);
    assert_eq!(error_code(&r), "subtitle_incompatible");
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_template","template":"h264-mp4"})));
    let r = post_action(port, &fixture.token, json!({"action":"start"}));
    assert_eq!(r.status, 503, "{} {}", r.status, r.body);
    assert_eq!(error_code(&r), "ffmpeg_unavailable");
    assert_eq!(guard.shutdown(), 0);
}

// ---------------------------------------------------------------- Task 6 ignored e2e

#[test]
#[ignore]
fn real_batch_completes_and_emits_ordered_events() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_batch");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("source.mp4");
    make_av_clip(&ff, &source, 1.0, "160x90", 24, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    let selected = post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"}));
    if selected.status == 409 {
        eprintln!("h264_cpu unavailable on this machine; skipping: {}", selected.body);
        return;
    }
    let selected = ok_json(&selected);
    assert_eq!(selected["backend"], json!("h264_cpu"));
    assert_eq!(state_of(port, &fixture.token)["settings"]["backend"], json!("h264_cpu"));

    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    assert_eq!(started["template"], json!("h264-mp4"));
    assert_eq!(started["backend"], json!("h264_cpu"));
    assert_eq!(started["output_content"], json!("full_video"));
    assert_eq!(started["audio_format"], json!("mp3"));
    assert_eq!(started["remux_only"], json!(false));
    assert_eq!(started["loudness"], json!(false));
    let finals = started["finals"].as_array().unwrap();
    assert_eq!(finals.len(), 1);
    assert!(finals[0].as_str().unwrap().to_lowercase().ends_with(".mp4"));
    assert_eq!(started["sidecars"], json!([null]));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["batch"]["batch_id"], json!(1));
    assert_eq!(state["batch"]["total"], json!(1));
    assert_eq!(state["batch"]["output_content"], json!("full_video"));
    assert_eq!(state["batch"]["audio_format"], json!("mp3"));
    assert_eq!(state["batch"]["items"][0]["id"], json!(1));
    assert_eq!(state["last_batch"], Value::Null);

    let mut after = 0u64;
    let events = wait_batch_events(port, &fixture.token, &mut after, 1, Duration::from_secs(120));
    let serialized = serde_json::to_string(&events).unwrap();
    assert!(!serialized.contains(&fixture.token), "events must not contain the token");
    // Strictly increasing seq across the whole stream.
    let mut prev = 0u64;
    for ev in &events {
        let seq = ev["seq"].as_u64().unwrap();
        assert!(seq > prev, "events not strictly ordered: {prev} -> {seq}");
        prev = seq;
    }
    let started_ev = events_for(&events, "batch_started", 1);
    assert_eq!(started_ev.len(), 1);
    let bs = started_ev[0];
    assert_eq!(bs["template"], json!("h264-mp4"));
    assert_eq!(bs["backend"], json!("h264_cpu"));
    assert_eq!(bs["output_content"], json!("full_video"));
    assert_eq!(bs["audio_format"], json!("mp3"));
    assert_eq!(bs["remux_only"], json!(false));
    assert_eq!(bs["loudness"], json!(false));
    assert_eq!(bs["finals"].as_array().unwrap().len(), 1);
    assert_eq!(bs["sidecars"], json!([null]));

    let started_files = events_for(&events, "file_started", 1);
    assert_eq!(started_files.len(), 1);
    assert_eq!(started_files[0]["file_id"], json!(1));
    assert_eq!(started_files[0]["slot"], json!(0));
    let progress = events_for(&events, "file_progress", 1);
    assert!(!progress.is_empty(), "expected at least one file_progress event");
    let mut last_pct = 0.0f64;
    for ev in &progress {
        assert_eq!(ev["file_id"], json!(1));
        if let Some(pct) = ev["pct"].as_f64() {
            assert!((0.0..=1.0).contains(&pct), "pct out of range: {pct}");
            assert!(pct + 1e-9 >= last_pct, "progress must be monotonic: {last_pct} -> {pct}");
            last_pct = pct;
        }
        assert!(ev.get("position").is_some());
    }
    assert_eq!(events_for(&events, "file_finalizing", 1).len(), 1);
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("done"));
    assert_eq!(finished[0]["file_id"], json!(1));
    assert_eq!(finished[0]["sidecar_path"], Value::Null);
    let final_path = PathBuf::from(finished[0]["final_path"].as_str().unwrap());
    assert!(final_path.is_file());
    assert!(std::fs::metadata(&final_path).unwrap().len() > 0);
    assert!(same_path(final_path.parent().unwrap(), &out_dir));
    let batch_finished = events_for(&events, "batch_finished", 1);
    assert_eq!(batch_finished.len(), 1);
    let bf = batch_finished[0];
    assert_eq!(bf["stopped"], json!(false));
    assert_eq!(bf["done"], json!(1));
    assert_eq!(bf["failed"], json!(0));
    assert_eq!(bf["total"], json!(1));
    assert_eq!(bf["output_content"], json!("full_video"));
    assert_eq!(bf["audio_format"], json!("mp3"));
    assert_eq!(bf["remux_only"], json!(false));
    assert_eq!(bf["loudness"], json!(false));

    let state = state_of(port, &fixture.token);
    assert_eq!(state["batch"], Value::Null);
    assert_eq!(state["last_batch"]["batch_id"], json!(1));
    assert_eq!(state["last_batch"]["stopped"], json!(false));
    assert_eq!(state["last_batch"]["done"], json!(1));
    assert_eq!(state["last_batch"]["failed"], json!(0));
    assert_eq!(state["last_batch"]["total"], json!(1));
    assert_eq!(state["last_batch"]["output_content"], json!("full_video"));
    assert_eq!(state["queue"], json!([]));
    let completed = state["completed"].as_array().unwrap();
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0]["id"], json!(1));
    assert_eq!(completed[0]["status"], json!("done"));
    assert_eq!(completed[0]["final_path"], json!(final_path.to_string_lossy()));
    assert_eq!(completed[0]["sidecar_path"], Value::Null);
    assert_eq!(completed[0]["detail"], Value::Null);

    // Decode check.
    let decoded = std::process::Command::new(&ff).args(["-v", "error", "-i"]).arg(&final_path).args(["-f", "null", "-"]).output().unwrap();
    assert!(decoded.status.success(), "decode failed: {}", String::from_utf8_lossy(&decoded.stderr));
    assert_work_cleaned(&out_dir);

    // A completed (non-failed) item cannot be requeued.
    let r = post_action(port, &fixture.token, json!({"action":"requeue_failed","id":1}));
    assert_eq!(r.status, 409, "{}", r.body);
    assert_eq!(error_code(&r), "not_failed");
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn real_audio_only_exports_formats_without_video_encoder() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_audio");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("music.mp4");
    make_av_clip(&ff, &source, 1.5, "160x90", 24, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let formats = [
        ("m4a", ".m4a", "Audio: aac"),
        ("mp3", ".mp3", "Audio: mp3"),
        ("flac", ".flac", "Audio: flac"),
        ("wav", ".wav", "Audio: pcm_s16le"),
        ("opus", ".opus", "Audio: opus"),
    ];
    let mut after = 0u64;
    let mut batch_id = 0u64;
    for (key, ext, marker) in formats {
        batch_id += 1;
        let out_dir = fixture.output_root.join(format!("out-{key}"));
        ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"audio_only"})));
        ok_json(&post_action(port, &fixture.token, json!({"action":"set_audio_format","format":key})));
        ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
        ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
        let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
        assert_eq!(started["batch_id"], json!(batch_id), "format {key}");
        assert_eq!(started["output_content"], json!("audio_only"));
        assert_eq!(started["audio_format"], json!(key));
        assert_eq!(started["remux_only"], json!(false));
        assert_eq!(started["loudness"], json!(false));
        assert_eq!(
            started["backend"],
            json!(anque_video_converter::formats::first_backend_for(anque_video_converter::formats::VideoCodec::H264).key),
            "placeholder backend key"
        );
        assert_eq!(state_of(port, &fixture.token)["settings"]["backend"], Value::Null, "no encoder selected");
        let events = wait_batch_events(port, &fixture.token, &mut after, batch_id, Duration::from_secs(120));
        let bs = events_for(&events, "batch_started", batch_id)[0];
        assert_eq!(bs["output_content"], json!("audio_only"));
        assert_eq!(bs["audio_format"], json!(key));
        let finished = events_for(&events, "file_finished", batch_id);
        assert_eq!(finished.len(), 1);
        assert_eq!(finished[0]["outcome"], json!("done"), "format {key}: {:?}", finished[0]);
        let final_path = PathBuf::from(finished[0]["final_path"].as_str().unwrap());
        assert!(final_path.is_file(), "missing final for {key}");
        assert!(final_path.to_string_lossy().to_lowercase().ends_with(ext), "{:?}", final_path);
        assert!(std::fs::metadata(&final_path).unwrap().len() > 0);
        assert_eq!(finished[0]["sidecar_path"], Value::Null);
        let state = state_of(port, &fixture.token);
        assert_eq!(state["completed"][0]["status"], json!("done"));
        assert_eq!(state["completed"][0]["sidecar_path"], Value::Null);
        let info = banner(&ff, &final_path);
        assert!(info.contains("Audio:"), "no audio stream in {key}: {info}");
        assert!(info.contains(marker), "missing marker {marker} for {key}: {info}");
        assert!(!info.contains("Video:"), "audio-only output has video for {key}: {info}");
        let samples = anque_video_converter::ffmpeg::count_audio_samples(&ff, &final_path.to_string_lossy()).unwrap();
        assert!(samples > 48000, "samples {samples} for {key}");
        assert_work_cleaned(&out_dir);
    }
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["output_content"], json!("audio_only"));
    assert_eq!(state["settings"]["audio_format"], json!("opus"));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn real_video_only_and_separate_publish_deliverables() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_contents");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("clip.mp4");
    make_av_clip(&ff, &source, 1.5, "160x90", 24, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"})));
    let mut after = 0u64;

    // video_only
    let out_video = fixture.output_root.join("out-video");
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"video_only"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_video.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    assert_eq!(started["output_content"], json!("video_only"));
    let events = wait_batch_events(port, &fixture.token, &mut after, 1, Duration::from_secs(120));
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("done"), "{:?}", finished[0]);
    let video_final = PathBuf::from(finished[0]["final_path"].as_str().unwrap());
    assert!(video_final.is_file());
    let info = banner(&ff, &video_final);
    assert!(info.contains("Video:"), "{info}");
    assert!(!info.contains("Audio:"), "video_only must not carry audio: {info}");
    let state = state_of(port, &fixture.token);
    assert_eq!(state["completed"][0]["sidecar_path"], Value::Null);
    assert_work_cleaned(&out_video);

    // separate + flac
    let out_sep = fixture.output_root.join("out-sep");
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"separate"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_audio_format","format":"flac"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_sep.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(2));
    assert_eq!(started["output_content"], json!("separate"));
    assert_eq!(started["copy_video_stream"], json!(true), "Separate uses the fast path by default through the agent API too");
    assert_eq!(started["audio_format"], json!("flac"));
    let sidecar_planned = started["sidecars"][0].as_str().unwrap().to_string();
    assert!(sidecar_planned.to_lowercase().ends_with("_audio.flac"), "{sidecar_planned}");
    let events = wait_batch_events(port, &fixture.token, &mut after, 2, Duration::from_secs(120));
    let finished = events_for(&events, "file_finished", 2);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("done"), "{:?}", finished[0]);
    let final_path = PathBuf::from(finished[0]["final_path"].as_str().unwrap());
    assert!(final_path.is_file());
    let state = state_of(port, &fixture.token);
    let completed = &state["completed"][0];
    assert_eq!(completed["status"], json!("done"));
    let expected_sidecar = anque_video_converter::p0::sidecar_audio_path(final_path.to_string_lossy().as_ref(), anque_video_converter::p0::AudioFormat::Flac);
    let sidecar_path = PathBuf::from(completed["sidecar_path"].as_str().expect("sidecar_path reported"));
    assert_eq!(completed["sidecar_path"], json!(expected_sidecar));
    assert_eq!(sidecar_path, PathBuf::from(&expected_sidecar));
    assert!(sidecar_path.is_file(), "sidecar missing: {sidecar_path:?}");
    assert!(std::fs::metadata(&sidecar_path).unwrap().len() > 0);
    let video_info = banner(&ff, &final_path);
    assert!(video_info.contains("Video:"), "{video_info}");
    assert!(video_info.contains("Audio:"), "{video_info}");
    let sidecar_info = banner(&ff, &sidecar_path);
    assert!(sidecar_info.contains("Audio: flac"), "{sidecar_info}");
    assert!(!sidecar_info.contains("Video:"), "{sidecar_info}");
    let samples = anque_video_converter::ffmpeg::count_audio_samples(&ff, &sidecar_path.to_string_lossy()).unwrap();
    assert!(samples > 48000);
    assert_work_cleaned(&out_sep);

    // full_video + remux rejects loudness.
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"full_video"})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_remux_only","enabled":true})));
    assert_eq!(r["remux_only"], json!(true));
    let r = post_action(port, &fixture.token, json!({"action":"set_loudness","enabled":true}));
    assert_eq!(r.status, 409);
    assert_eq!(error_code(&r), "loudness_blocked");
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn real_trim_and_loudness_apply_to_output() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_trim");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("long.mp4");
    make_av_clip(&ff, &source, 12.0, "160x90", 25, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    let trim = ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":37,"end_frame":137,"fps":25.0})));
    assert_eq!(trim["frames"], json!(101));
    assert!(approx(trim["start_sec"].as_f64().unwrap(), 1.48));
    assert!(approx(trim["end_sec"].as_f64().unwrap(), 5.52));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_loudness","enabled":true})));
    assert_eq!(state_of(port, &fixture.token)["settings"]["loudness"], json!(true));
    assert_eq!(saved_config(&fixture).get("loudness"), None);
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"})));
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    assert_eq!(started["loudness"], json!(true));
    let mut after = 0u64;
    let events = wait_batch_events(port, &fixture.token, &mut after, 1, Duration::from_secs(180));
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("done"), "{:?}", finished[0]);
    let final_path = PathBuf::from(finished[0]["final_path"].as_str().unwrap());
    assert!(final_path.is_file());
    let frames = anque_video_converter::ffmpeg::count_video_frames(&ff, &final_path.to_string_lossy()).unwrap();
    assert_eq!(frames, 101, "trim must keep frames 37..=137 inclusive");
    let samples = anque_video_converter::ffmpeg::count_audio_samples(&ff, &final_path.to_string_lossy()).unwrap();
    let expected_samples = (101.0 / 25.0 * 48000.0) as u64;
    assert!(
        samples.abs_diff(expected_samples) <= 4096,
        "audio samples {samples} vs expected ~{expected_samples}"
    );
    assert_eq!(state_of(port, &fixture.token)["settings"]["loudness"], json!(true));
    assert_eq!(saved_config(&fixture).get("loudness"), None);

    // Clear trim for a fresh pending item and switch loudness off.
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":2,"start_frame":0,"end_frame":5})));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"clear_trim","id":2})));
    assert_eq!(r["trim"], json!(false));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_loudness","enabled":false})));
    assert_eq!(r["loudness"], json!(false));
    assert_eq!(state_of(port, &fixture.token)["settings"]["loudness"], json!(false));
    assert_eq!(saved_config(&fixture)["loudness"], json!(false));
    assert_work_cleaned(&out_dir);
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn real_remux_preserves_streams_and_removes_marked_subtitles() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_remux");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let chi = src_dir.join("chi.srt");
    let kor = src_dir.join("kor.srt");
    std::fs::write(&chi, "1\n00:00:00,000 --> 00:00:01,000\nChinese line\n").unwrap();
    std::fs::write(&kor, "1\n00:00:00,000 --> 00:00:01,000\nKorean line\n").unwrap();
    let source = src_dir.join("multi.mkv");
    run_ff(
        &ff,
        &[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-f", "lavfi", "-i", "sine=frequency=660:sample_rate=48000",
            "-i", chi.to_str().unwrap(),
            "-i", kor.to_str().unwrap(),
            "-t", "2",
            "-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:s", "-map", "4:s",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "128k", "-c:s", "subrip",
            "-metadata:s:s:0", "language=chi", "-metadata:s:s:1", "language=kor",
            source.to_str().unwrap(),
        ],
    );
    let source_bytes = std::fs::read(&source).unwrap();
    let source_len = source_bytes.len() as u64;
    let source_mtime = std::fs::metadata(&source).unwrap().modified().unwrap();
    let source_frames = anque_video_converter::ffmpeg::count_video_frames(&ff, &source.to_string_lossy()).unwrap();
    let source_audio0 = anque_video_converter::ffmpeg::count_audio_samples_stream(&ff, &source.to_string_lossy(), 0).unwrap();
    let source_audio1 = anque_video_converter::ffmpeg::count_audio_samples_stream(&ff, &source.to_string_lossy(), 1).unwrap();

    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_template","template":"h264-mkv"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_removed_subtitles","id":1,"ordinals":[0]})));
    let remux = ok_json(&post_action(port, &fixture.token, json!({"action":"set_remux_only","enabled":true})));
    assert_eq!(remux["remux_only"], json!(true));
    assert_eq!(remux["loudness"], json!(false));
    // No encoder selection: remux does not need a video encoder.
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    assert_eq!(started["remux_only"], json!(true));
    assert_eq!(started["template"], json!("h264-mkv"));
    assert!(started["finals"][0].as_str().unwrap().to_lowercase().ends_with(".mkv"));
    let mut after = 0u64;
    let events = wait_batch_events(port, &fixture.token, &mut after, 1, Duration::from_secs(120));
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("done"), "{:?}", finished[0]);
    let final_path = PathBuf::from(finished[0]["final_path"].as_str().unwrap());
    assert!(final_path.is_file());
    let info = banner(&ff, &final_path);
    let subtitle_lines: Vec<&str> = info.lines().filter(|l| l.contains("Stream #") && l.contains(": Subtitle:")).collect();
    assert_eq!(subtitle_lines.len(), 1, "expected one remaining subtitle: {info}");
    assert!(subtitle_lines[0].contains("(kor)"), "expected kor to remain: {}", subtitle_lines[0]);
    let audio_lines: Vec<&str> = info.lines().filter(|l| l.contains("Stream #") && l.contains(": Audio:")).collect();
    assert_eq!(audio_lines.len(), 2, "{info}");
    let streams = anque_video_converter::subtitles::list_embedded(&ff, &final_path.to_string_lossy()).unwrap();
    assert_eq!(streams.len(), 1);
    assert_eq!(streams[0].language.as_deref(), Some("kor"));
    assert_eq!(
        anque_video_converter::ffmpeg::count_video_frames(&ff, &final_path.to_string_lossy()).unwrap(),
        source_frames
    );
    assert_eq!(
        anque_video_converter::ffmpeg::count_audio_samples_stream(&ff, &final_path.to_string_lossy(), 0).unwrap(),
        source_audio0
    );
    assert_eq!(
        anque_video_converter::ffmpeg::count_audio_samples_stream(&ff, &final_path.to_string_lossy(), 1).unwrap(),
        source_audio1
    );
    assert_eq!(std::fs::metadata(&source).unwrap().len(), source_len);
    assert_eq!(std::fs::read(&source).unwrap(), source_bytes);
    assert_eq!(std::fs::metadata(&source).unwrap().modified().unwrap(), source_mtime);
    assert_work_cleaned(&out_dir);

    // New source + trim blocks enabling remux again.
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_remux_only","enabled":false})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":2,"start_frame":0,"end_frame":10})));
    let r = post_action(port, &fixture.token, json!({"action":"set_remux_only","enabled":true}));
    assert_eq!(r.status, 409, "{}", r.body);
    assert_eq!(error_code(&r), "remux_blocked");
    assert_eq!(state_of(port, &fixture.token)["settings"]["remux_only"], json!(false));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn real_soft_subtitles_embed_and_extract_inside_root() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_soft_subs");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("clip.mp4");
    make_av_clip(&ff, &source, 1.5, "160x90", 24, true);
    let srt = src_dir.join("clip.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nEmbedded hello\n").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    // rename so auto-discovery does not pre-attach it (we set it explicitly)
    let named_srt = src_dir.join("explicit.srt");
    std::fs::rename(&srt, &named_srt).unwrap();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_subtitles","id":1,"paths":[named_srt.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    let mut after = 0u64;
    let events = wait_batch_events(port, &fixture.token, &mut after, 1, Duration::from_secs(120));
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("done"), "{:?}", finished[0]);
    let final_path = PathBuf::from(finished[0]["final_path"].as_str().unwrap());
    let streams = anque_video_converter::subtitles::list_embedded(&ff, &final_path.to_string_lossy()).unwrap();
    assert_eq!(streams.len(), 1, "expected one embedded subtitle");
    assert_eq!(streams[0].codec, "mov_text", "{}", banner(&ff, &final_path));
    assert!(streams[0].is_text);

    // Second file: MKV with embedded subrip; list and extract inside root.
    let emb_srt = src_dir.join("emb_sub.srt");
    std::fs::write(&emb_srt, "1\n00:00:00,000 --> 00:00:01,000\nExtract me\n").unwrap();
    let emb = src_dir.join("emb.mkv");
    run_ff(
        &ff,
        &[
            "-hide_banner", "-loglevel", "error", "-y",
            "-f", "lavfi", "-i", "testsrc2=s=160x90:r=25",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-i", emb_srt.to_str().unwrap(),
            "-t", "2", "-map", "0:v", "-map", "1:a", "-map", "2:s",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "128k", "-c:s", "subrip",
            "-metadata:s:s:0", "language=chi", emb.to_str().unwrap(),
        ],
    );
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[emb.to_string_lossy()]})));
    let listed = ok_json(&post_action(port, &fixture.token, json!({"action":"list_embedded_subtitles","id":2})));
    assert_eq!(listed["streams"].as_array().unwrap().len(), 1);
    assert_eq!(listed["streams"][0]["codec"], json!("subrip"));
    let extracted = ok_json(&post_action(port, &fixture.token, json!({"action":"extract_subtitle","id":2,"ordinal":0})));
    let extracted_path = PathBuf::from(extracted["path"].as_str().unwrap());
    assert!(extracted["bytes"].as_u64().unwrap() > 0);
    assert!(extracted_path.is_file());
    assert!(same_path(extracted_path.parent().unwrap(), &out_dir), "extract must write inside output_dir");

    // ASS with ProRes MOV is rejected before encoding starts.
    let ass = src_dir.join("explicit.ass");
    std::fs::write(&ass, "[Script Info]\nTitle: test\n").unwrap();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_subtitles","id":2,"paths":[ass.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_template","template":"prores-mov"})));
    let r = post_action(port, &fixture.token, json!({"action":"start"}));
    assert_eq!(r.status, 409, "{} {}", r.status, r.body);
    assert_eq!(error_code(&r), "subtitle_incompatible");
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn running_batch_rejects_mutations() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_busy");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("long.mp4");
    make_av_clip(&ff, &source, 40.0, "320x180", 24, true);
    let extra = src_dir.join("extra.mp4");
    std::fs::write(&extra, b"fake").unwrap();
    let srt = src_dir.join("sub.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nhi\n").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"})));
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    let paused = ok_json(&post_action(port, &fixture.token, json!({"action":"pause"})));
    assert_eq!(paused["state"], json!("paused"));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["batch"]["state"], json!("paused"));
    assert_eq!(state["batch"]["output_content"], json!("full_video"));
    assert_eq!(state["batch"]["audio_format"], json!("mp3"));

    let mutations = [
        json!({"action":"add_files","paths":[extra.to_string_lossy()]}),
        json!({"action":"remove_pending","ids":[1]}),
        json!({"action":"clear_queue"}),
        json!({"action":"requeue_failed","id":1}),
        json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10}),
        json!({"action":"clear_trim","id":1}),
        json!({"action":"set_subtitles","id":1,"paths":[srt.to_string_lossy()]}),
        json!({"action":"set_removed_subtitles","id":1,"ordinals":[0]}),
        json!({"action":"probe_clip","id":1}),
        json!({"action":"list_embedded_subtitles","id":1}),
        json!({"action":"extract_subtitle","id":1,"ordinal":0}),
        json!({"action":"start"}),
    ];
    for body in mutations {
        let r = post_action(port, &fixture.token, body.clone());
        assert_eq!(r.status, 409, "expected 409 for {body}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "batch_busy", "for {body}: {}", r.body);
    }
    // Batch-level settings are accepted but only affect the next batch.
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"audio_only"})));
    assert_eq!(r["output_content"], json!("audio_only"));
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"set_audio_format","format":"flac"})));
    assert_eq!(r["audio_format"], json!("flac"));
    ok_json(&post_action(port, &fixture.token, json!({"action":"clear_log"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_theme","theme":"light"})));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["output_content"], json!("audio_only"));
    assert_eq!(state["settings"]["audio_format"], json!("flac"));
    assert_eq!(state["batch"]["output_content"], json!("full_video"), "batch latched value must not change");
    assert_eq!(state["batch"]["audio_format"], json!("mp3"), "batch latched value must not change");

    let resumed = ok_json(&post_action(port, &fixture.token, json!({"action":"resume"})));
    assert_eq!(resumed["state"], json!("running"));
    let mut after = 0u64;
    let events = wait_batch_events(port, &fixture.token, &mut after, 1, Duration::from_secs(180));
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("done"), "{:?}", finished[0]);
    let state = state_of(port, &fixture.token);
    assert_eq!(state["batch"], Value::Null);
    assert_eq!(state["last_batch"]["output_content"], json!("full_video"));
    assert_eq!(state["last_batch"]["audio_format"], json!("mp3"));
    assert_eq!(state["settings"]["output_content"], json!("audio_only"));
    assert_eq!(state["settings"]["audio_format"], json!("flac"));
    let final_path = PathBuf::from(finished[0]["final_path"].as_str().unwrap());
    assert!(final_path.is_file());
    assert_work_cleaned(&out_dir);
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn failed_p0_batch_returns_failed_events_not_silent_success() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_failed");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("silent.mp4");
    make_av_clip(&ff, &source, 1.0, "160x90", 24, false);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"audio_only"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":10})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_removed_subtitles","id":1,"ordinals":[2]})));
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    let mut after = 0u64;
    let events = wait_batch_events(port, &fixture.token, &mut after, 1, Duration::from_secs(120));
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("failed"), "{:?}", finished[0]);
    assert!(finished[0].get("kind").and_then(|v| v.as_str()).is_some());
    assert!(finished[0].get("detail").and_then(|v| v.as_str()).map(|s| !s.is_empty()).unwrap_or(false));
    assert!(finished[0].get("final_path").is_none());
    let state = state_of(port, &fixture.token);
    assert_eq!(state["completed"][0]["id"], json!(1));
    assert_eq!(state["completed"][0]["status"], json!("failed"));
    assert_eq!(state["completed"][0]["final_path"], Value::Null);
    assert!(state["completed"][0]["detail"].as_str().map(|s| !s.is_empty()).unwrap_or(false));
    assert_eq!(state["last_batch"]["done"], json!(0));
    assert_eq!(state["last_batch"]["failed"], json!(1));
    assert!(list_files_recursive(&out_dir).is_empty(), "no deliverable may be published");

    // already_pending when the same path is queued before requeue_failed.
    let added = ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    assert_eq!(added["added"][0]["id"], json!(2));
    let r = post_action(port, &fixture.token, json!({"action":"requeue_failed","id":1}));
    assert_eq!(r.status, 409, "{}", r.body);
    assert_eq!(error_code(&r), "already_pending");
    ok_json(&post_action(port, &fixture.token, json!({"action":"remove_pending","ids":[2]})));

    // requeue_failed restores the same id at the end of the queue, extras intact.
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"requeue_failed","id":1})));
    assert_eq!(r["id"], json!(1));
    assert_eq!(r["from_id"], json!(1));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["completed"], json!([]));
    assert_eq!(state["queue"][0]["id"], json!(1));
    assert_eq!(state["queue"][0]["extras"]["trim"]["frames"], json!(11));
    assert_eq!(state["queue"][0]["extras"]["removed_subtitles"], json!([2]));

    // A second failure (separate with a silent source) also reports failed.
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"separate"})));
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(2));
    let events = wait_batch_events(port, &fixture.token, &mut after, 2, Duration::from_secs(120));
    let finished = events_for(&events, "file_finished", 2);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("failed"), "{:?}", finished[0]);
    let state = state_of(port, &fixture.token);
    assert_eq!(state["completed"][0]["status"], json!("failed"));
    assert_eq!(state["last_batch"]["failed"], json!(1));
    assert!(list_files_recursive(&out_dir).is_empty());
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"requeue_failed","id":1})));
    assert_eq!(r["id"], json!(1));
    assert_eq!(state_of(port, &fixture.token)["queue"][0]["extras"]["trim"]["frames"], json!(11));
    assert_work_cleaned(&out_dir);
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn real_select_backend_and_redetect_encoders() {
    let fixture = fixture_with_ffmpeg("real_backends");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"})));
    assert_eq!(r["backend"], json!("h264_cpu"));
    assert_eq!(r["available"], json!(true));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["backend"], json!("h264_cpu"));
    assert_eq!(state["availability"]["h264_cpu"], json!(true));

    let r = ok_json(&post_action(port, &fixture.token, json!({"action":"redetect_encoders"})));
    assert_eq!(r["backend"], json!("h264_cpu"));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["availability"]["h264_cpu"], json!(true));
    assert_eq!(state["settings"]["backend"], json!("h264_cpu"));

    // Cross-codec selection is rejected; switching codec family clears backend.
    let r = post_action(port, &fixture.token, json!({"action":"select_backend","backend":"hevc_cpu"}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_template","template":"hevc-mp4"})));
    assert_eq!(state_of(port, &fixture.token)["settings"]["backend"], Value::Null);
    let r = post_action(port, &fixture.token, json!({"action":"select_backend","backend":"hevc_cpu"}));
    if r.status == 200 {
        assert_eq!(r.json()["backend"], json!("hevc_cpu"));
    } else {
        eprintln!("hevc_cpu unavailable on this machine: {}", r.body);
    }
    assert_eq!(guard.shutdown(), 0);
}

// ---------------------------------------------------------------- Task 7 helpers

fn poll_until<F: FnMut(&Value) -> bool>(port: u16, token: &str, timeout: Duration, mut predicate: F) -> Value {
    let deadline = Instant::now() + timeout;
    loop {
        let state = state_of(port, token);
        if predicate(&state) {
            return state;
        }
        if Instant::now() > deadline {
            panic!("condition not met in time; last state: {state}");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn drain_events(port: u16, token: &str, after: &mut u64) -> Vec<Value> {
    let path = format!("/v1/events?after={}&timeout_ms=0&limit=500", *after);
    let resp = get_with_token(port, token, &path);
    assert_eq!(resp.status, 200, "events failed: {} {}", resp.status, resp.body);
    let body = resp.json();
    let events = body["events"].as_array().unwrap().clone();
    for ev in &events {
        *after = ev["seq"].as_u64().unwrap();
    }
    events
}

#[cfg(windows)]
fn ffmpeg_children_of_current_process() -> Vec<u32> {
    let filter = format!("ParentProcessId={} AND Name='ffmpeg.exe'", std::process::id());
    let script = format!("Get-CimInstance Win32_Process -Filter \"{filter}\" | Select-Object -ExpandProperty ProcessId");
    let out = std::process::Command::new("pwsh")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .expect("run pwsh for child process check");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.trim().parse::<u32>().ok())
        .collect()
}

#[cfg(not(windows))]
fn ffmpeg_children_of_current_process() -> Vec<u32> {
    Vec::new()
}

fn assert_no_ffmpeg_children() {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let children = ffmpeg_children_of_current_process();
        if children.is_empty() {
            return;
        }
        if Instant::now() > deadline {
            panic!("residual ffmpeg child processes: {children:?}");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn server_unreachable(port: u16) -> bool {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_err()
}

// ---------------------------------------------------------------- Task 7 non-ignore tests

#[test]
fn pause_resume_stop_require_active_batch_with_stable_codes() {
    let fixture = Fixture::new("transport_idle");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    for (action, code) in [
        ("pause", "not_running"),
        ("resume", "not_paused"),
        ("stop", "no_active_batch"),
    ] {
        let r = post_action(port, &fixture.token, json!({"action": action}));
        assert_eq!(r.status, 409, "action {action}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), code, "action {action}");
    }
    assert_eq!(guard.shutdown(), 0);
    assert!(!fixture.ready.exists(), "ready file must be removed after shutdown");
    let deadline = Instant::now() + Duration::from_secs(2);
    while !server_unreachable(port) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(server_unreachable(port), "server must stop accepting after shutdown");

    // Shutdown via the HTTP action returns 200 first, then removes the ready file.
    let fixture = Fixture::new("transport_shutdown");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let resp = post_action(port, &fixture.token, json!({"action":"shutdown"}));
    assert_eq!(resp.status, 200, "{}", resp.body);
    let body = resp.json();
    assert_eq!(body["ok"], json!(true));
    assert_eq!(body["shutting_down"], json!(true));
    assert_eq!(body["api_version"], json!(1));
    let deadline = Instant::now() + Duration::from_secs(5);
    while fixture.ready.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!fixture.ready.exists());
    assert_eq!(guard.shutdown(), 0);
    let deadline = Instant::now() + Duration::from_secs(2);
    while !server_unreachable(port) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(server_unreachable(port));
    // A rejected extra field on shutdown is invalid_argument, not shutdown.
    let fixture = Fixture::new("transport_shutdown_bad");
    let guard = ServerGuard::new(fixture.spawn());
    let r = post_action(guard.port(), &fixture.token, json!({"action":"shutdown","extra":1}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn events_waiters_wake_or_get_503_on_shutdown() {
    let fixture = Fixture::new("events_shutdown");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let token = fixture.token.clone();
    // Empty the event ring so the long-poll really waits; cursor = current last_seq.
    ok_json(&post_action(port, &token, json!({"action":"clear_log"})));
    let cursor = get_with_token(port, &token, "/v1/events?after=0&timeout_ms=0").json()["last_seq"].as_u64().unwrap();
    let waiter_token = token.clone();
    let waiter = std::thread::spawn(move || {
        let started = Instant::now();
        let resp = get_with_token(port, &waiter_token, &format!("/v1/events?after={cursor}&timeout_ms=30000"));
        (resp.status, resp.body, started.elapsed())
    });
    std::thread::sleep(Duration::from_millis(150));
    let shutdown = post_action(port, &token, json!({"action":"shutdown"}));
    assert_eq!(shutdown.status, 200, "{}", shutdown.body);
    let (status, body, elapsed) = waiter.join().expect("waiter thread");
    assert!(elapsed < Duration::from_secs(2), "long-poll did not wake promptly: {elapsed:?}");
    assert_eq!(status, 503, "expected 503 for waiter on shutdown, got {status}: {body}");
    assert_eq!(error_code_from_body(&body), "server_busy");
    assert_eq!(guard.shutdown(), 0);
}

fn error_code_from_body(body: &str) -> String {
    let value: Value = serde_json::from_str(body).unwrap_or_else(|e| panic!("not JSON ({e}): {body}"));
    value["error"]["code"].as_str().unwrap_or("").to_string()
}

// ---------------------------------------------------------------- Task 7 ignored e2e

#[test]
#[ignore]
fn real_batch_pause_resume_keeps_same_encoder_and_finishes() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_pause");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("long.mp4");
    make_av_clip(&ff, &source, 15.0, "320x180", 30, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    let sel = post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"}));
    if sel.status == 409 {
        eprintln!("h264_cpu unavailable; skipping pause test: {}", sel.body);
        return;
    }
    ok_json(&sel);
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    // Wait until encoding is really producing progress.
    poll_until(port, &fixture.token, Duration::from_secs(30), |state| {
        state["batch"]["state"] == json!("running")
            && state["batch"]["items"][0]["pct"].as_f64().map(|p| p > 0.0).unwrap_or(false)
    });
    let paused = ok_json(&post_action(port, &fixture.token, json!({"action":"pause"})));
    assert_eq!(paused["state"], json!("paused"));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["batch"]["state"], json!("paused"));
    let frozen_pct = state["batch"]["items"][0]["pct"].clone();
    let cursor = get_with_token(port, &fixture.token, "/v1/events?after=0&timeout_ms=0").json()["last_seq"].as_u64().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let state_after = state_of(port, &fixture.token);
    assert_eq!(state_after["batch"]["state"], json!("paused"));
    assert_eq!(state_after["batch"]["items"][0]["pct"], frozen_pct, "pct must stay frozen while paused");
    let during_pause = get_with_token(port, &fixture.token, &format!("/v1/events?after={cursor}&timeout_ms=0"));
    assert_eq!(during_pause.status, 200);
    let pause_events = during_pause.json()["events"].as_array().unwrap().clone();
    let progress_during_pause = pause_events.iter().filter(|e| e["type"] == json!("file_progress")).count();
    assert_eq!(progress_during_pause, 0, "no progress events while paused: {pause_events:?}");

    let resumed = ok_json(&post_action(port, &fixture.token, json!({"action":"resume"})));
    assert_eq!(resumed["state"], json!("running"));
    let mut after = cursor;
    let events = wait_batch_events(port, &fixture.token, &mut after, 1, Duration::from_secs(180));
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("done"), "{:?}", finished[0]);
    let batch_finished = events_for(&events, "batch_finished", 1);
    assert_eq!(batch_finished[0]["stopped"], json!(false));
    let final_path = PathBuf::from(finished[0]["final_path"].as_str().unwrap());
    assert!(final_path.is_file());
    let decoded = std::process::Command::new(&ff).args(["-v", "error", "-i"]).arg(&final_path).args(["-f", "null", "-"]).output().unwrap();
    assert!(decoded.status.success(), "decode failed after pause/resume: {}", String::from_utf8_lossy(&decoded.stderr));
    assert_work_cleaned(&out_dir);
    assert_no_ffmpeg_children();
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn real_batch_stop_while_running_cleans_work_dir_and_restores_pending() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_stop");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("long.mp4");
    make_av_clip(&ff, &source, 30.0, "320x180", 30, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_trim","id":1,"start_frame":0,"end_frame":199,"fps":30.0})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_removed_subtitles","id":1,"ordinals":[1]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"})));
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    // Wait until a file actually started in the worker.
    let mut cursor = 0u64;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let events = drain_events(port, &fixture.token, &mut cursor);
        if events.iter().any(|e| e["type"] == json!("file_started") && e["batch_id"] == json!(1)) {
            break;
        }
        if Instant::now() > deadline {
            panic!("file_started never arrived");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let stop = ok_json(&post_action(port, &fixture.token, json!({"action":"stop"})));
    assert_eq!(stop["stopping"], json!(true));
    let events = wait_batch_events(port, &fixture.token, &mut cursor, 1, Duration::from_secs(60));
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("canceled"), "{:?}", finished[0]);
    let batch_finished = events_for(&events, "batch_finished", 1);
    assert_eq!(batch_finished.len(), 1);
    assert_eq!(batch_finished[0]["stopped"], json!(true));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["batch"], Value::Null);
    assert_eq!(state["completed"], json!([]));
    assert_eq!(state["queue"].as_array().unwrap().len(), 1);
    assert_eq!(state["queue"][0]["id"], json!(1));
    assert_eq!(state["queue"][0]["extras"]["trim"]["frames"], json!(200));
    assert_eq!(state["queue"][0]["extras"]["removed_subtitles"], json!([1]));
    let finals: Vec<String> = list_files_recursive(&out_dir).into_iter().filter(|p| p.to_lowercase().ends_with(".mp4")).collect();
    assert!(finals.is_empty(), "no deliverable may be published on stop: {finals:?}");
    assert_work_cleaned(&out_dir);
    assert_no_ffmpeg_children();
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn shutdown_with_active_batch_stops_children_and_removes_ready_file() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_shutdown");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("long.mp4");
    make_av_clip(&ff, &source, 30.0, "320x180", 30, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"})));
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    let mut cursor = 0u64;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let events = drain_events(port, &fixture.token, &mut cursor);
        if events.iter().any(|e| e["type"] == json!("file_started") && e["batch_id"] == json!(1)) {
            break;
        }
        if Instant::now() > deadline {
            panic!("file_started never arrived");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let resp = post_action(port, &fixture.token, json!({"action":"shutdown"}));
    assert_eq!(resp.status, 200, "{}", resp.body);
    let started_join = Instant::now();
    let code = guard.shutdown();
    let elapsed = started_join.elapsed();
    assert_eq!(code, 0);
    assert!(elapsed < Duration::from_secs(5), "shutdown took too long: {elapsed:?}");
    assert!(!fixture.ready.exists(), "ready file must be removed on shutdown");
    let finals: Vec<String> = list_files_recursive(&out_dir).into_iter().filter(|p| p.to_lowercase().ends_with(".mp4")).collect();
    assert!(finals.is_empty(), "no deliverable may be published: {finals:?}");
    assert_work_cleaned(&out_dir);
    assert_no_ffmpeg_children();
}

#[test]
#[ignore]
fn real_stop_during_p0_audio_export_helper_cleans_up() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_stop_audio");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("long_audio.mp4");
    // 30 minutes of 48 kHz audio: FLAC encoding takes several seconds even for
    // a pure sine, so stop reliably arrives while the P0 audio helper runs.
    make_av_clip(&ff, &source, 1800.0, "16x16", 1, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"audio_only"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_audio_format","format":"flac"})));
    let started = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(started["batch_id"], json!(1));
    // The audio-only helper is a tracked FFmpeg child that emits progress.
    if let Err(err) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        poll_until(port, &fixture.token, Duration::from_secs(30), |state| {
            state["batch"]["items"][0]["state"] == json!("running")
                && state["batch"]["items"][0]["pct"].as_f64().map(|p| p > 0.0).unwrap_or(false)
        });
    })) {
        std::panic::resume_unwind(err);
    }
    let stop = ok_json(&post_action(port, &fixture.token, json!({"action":"stop"})));
    assert_eq!(stop["stopping"], json!(true));
    let mut cursor = 0u64;
    let events = wait_batch_events(port, &fixture.token, &mut cursor, 1, Duration::from_secs(60));
    let finished = events_for(&events, "file_finished", 1);
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0]["outcome"], json!("canceled"), "{:?}", finished[0]);
    let batch_finished = events_for(&events, "batch_finished", 1);
    assert_eq!(batch_finished[0]["stopped"], json!(true));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["batch"], Value::Null);
    assert_eq!(state["queue"].as_array().unwrap().len(), 1);
    assert_eq!(state["queue"][0]["id"], json!(1));
    let files = list_files_recursive(&out_dir);
    let flac: Vec<&String> = files.iter().filter(|p| p.to_lowercase().ends_with(".flac")).collect();
    assert!(flac.is_empty(), "no flac deliverable may be published: {flac:?}");
    assert_work_cleaned(&out_dir);
    assert_no_ffmpeg_children();
    assert_eq!(guard.shutdown(), 0);
}

// ---------------------------------------------------------------- Task 8 tests

#[test]
fn token_is_never_echoed_in_ready_file_responses_logs_or_errors() {
    use anque_video_converter::test_hooks::session::redact_token;
    assert_eq!(redact_token("x SECRET y", "SECRET"), "x [REDACTED] y");
    assert_eq!(redact_token("nothing to hide", "SECRET"), "nothing to hide");
    assert_eq!(redact_token("abc", ""), "abc");

    let fixture = fixture_with_dummy_ffmpeg("tokleak");
    let token = fixture.token.clone();
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join(format!("clip_{token}.mp4"));
    std::fs::write(&source, b"fake").unwrap();
    let zh = src_dir.join(format!("clip_{token}.zh.srt"));
    std::fs::write(&zh, "1\n00:00:00,000 --> 00:00:01,000\nhi\n").unwrap();
    let notes = src_dir.join(format!("notes_{token}.txt"));
    std::fs::write(&notes, b"text").unwrap();
    let missing = src_dir.join(format!("gone_{token}.srt"));
    let out_dir = fixture.output_root.join(format!("out_{token}"));

    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();

    let ready = std::fs::read_to_string(&fixture.ready).expect("ready file readable");
    assert!(!ready.contains(&token), "ready file leaked the token: {ready}");
    let r = get_with_token(port, &token, "/v1/health");
    assert_eq!(r.status, 200);
    assert!(!r.body.contains(&token), "health leaked the token: {}", r.body);

    let mut bodies: Vec<String> = Vec::new();
    let r = post_action(port, &token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()}));
    assert_eq!(r.status, 200, "{}", r.body);
    bodies.push(r.body.clone());
    assert!(r.body.contains("[REDACTED]"), "expected redacted output folder: {}", r.body);

    let r = post_action(port, &token, json!({"action":"add_files","paths":[source.to_string_lossy(), notes.to_string_lossy()]}));
    assert_eq!(r.status, 200, "{}", r.body);
    bodies.push(r.body.clone());
    let added = r.json();
    assert_eq!(added["added"].as_array().unwrap().len(), 1, "{added}");
    assert_eq!(added["added"][0]["id"], json!(1));
    let subs = added["added"][0]["subtitles"].as_array().unwrap();
    assert_eq!(subs.len(), 1, "expected auto-discovered subtitle: {added}");
    let sub_text = subs[0].as_str().unwrap();
    assert!(sub_text.ends_with(".zh.srt"), "{sub_text}");
    assert!(sub_text.contains("[REDACTED]"), "{sub_text}");
    assert_eq!(added["skipped"].as_array().unwrap().len(), 1);

    // Error paths with token-bearing inputs must not echo the token.
    for (body, status, code) in [
        (json!({"action":"set_subtitles","id":1,"paths":[notes.to_string_lossy()]}), 400, "invalid_argument"),
        (json!({"action":"set_subtitles","id":1,"paths":[missing.to_string_lossy()]}), 400, "invalid_argument"),
        (json!({"action":"set_trim","id":1,"start_frame":10,"end_frame":5}), 400, "invalid_argument"),
        (json!({"action":"set_trim","id":99,"start_frame":0,"end_frame":5}), 400, "invalid_argument"),
        (json!({"action":"extract_subtitle","id":1,"ordinal":0}), 503, "ffmpeg_unavailable"),
        (json!({"action":"start"}), 503, "ffmpeg_unavailable"),
    ] {
        let r = post_action(port, &token, body.clone());
        assert_eq!(r.status, status, "for {body}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), code, "for {body}: {}", r.body);
        bodies.push(r.body.clone());
    }
    for body in &bodies {
        assert!(!body.contains(&token), "response leaked the token: {body}");
    }

    let state = get_with_token(port, &token, "/v1/state");
    assert_eq!(state.status, 200);
    assert!(!state.body.contains(&token), "state leaked the token: {}", state.body);
    let state_json = state.json();
    let out_shown = state_json["settings"]["output_dir"].as_str().unwrap();
    assert!(out_shown.contains("[REDACTED]"), "{out_shown}");
    let q_path = state_json["queue"][0]["path"].as_str().unwrap();
    assert!(q_path.contains("[REDACTED]") && q_path.ends_with(".mp4"), "{q_path}");
    let q_sub = state_json["queue"][0]["extras"]["subtitles"][0].as_str().unwrap();
    assert!(q_sub.contains("[REDACTED]") && q_sub.ends_with(".zh.srt"), "{q_sub}");

    let events = get_with_token(port, &token, "/v1/events?after=0&timeout_ms=0&limit=500");
    assert_eq!(events.status, 200);
    assert!(!events.body.contains(&token), "events leaked the token: {}", events.body);
    let events_json = events.json();
    let logs: Vec<&str> = events_json["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["type"] == json!("log"))
        .filter_map(|e| e["text"].as_str())
        .collect();
    assert!(!logs.is_empty(), "expected log events");
    assert!(logs.iter().any(|t| t.contains("[REDACTED]")), "expected a redacted log line: {logs:?}");
    assert!(logs.iter().all(|t| !t.contains(&token)), "log leaked the token: {logs:?}");
    let serialized = serde_json::to_string(&events_json).unwrap();
    assert!(!serialized.contains(&token));

    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn p0_actions_reject_smuggled_or_oversized_requests_without_side_effects() {
    let fixture = Fixture::new("smuggle");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("clip.mp4");
    std::fs::write(&source, b"fake video").unwrap();
    let srt = src_dir.join("clip.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nhi\n").unwrap();
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let token = fixture.token.clone();
    let auth = format!("Bearer {token}");
    ok_json(&post_action(port, &token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    ok_json(&post_action(port, &token, json!({"action":"set_subtitles","id":1,"paths":[srt.to_string_lossy()]})));
    let before = state_of(port, &token);
    assert_eq!(before["queue"].as_array().unwrap().len(), 1);
    assert_eq!(before["queue"][0]["extras"]["subtitles"].as_array().unwrap().len(), 1);
    assert!(list_files_recursive(&fixture.output_root).is_empty(), "test starts with an empty output root");

    let action_payload = json!({"action":"set_output_content","content":"audio_only"}).to_string();
    let extract_payload = json!({"action":"extract_subtitle","id":1,"ordinal":0}).to_string();

    // 1) Transfer-Encoding: chunked is rejected outright.
    let chunked = format!(
        "POST /v1/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n",
        action_payload.len(),
        action_payload
    );
    let r = raw_http(port, chunked.as_bytes());
    assert_eq!(r.status, 400, "chunked: {}", r.body);
    assert_eq!(error_code(&r), "bad_request");

    // 2) Duplicate Content-Length is rejected.
    let dup_len = format!(
        "POST /v1/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nContent-Length: {}\r\n\r\n{}",
        action_payload.len(),
        action_payload.len(),
        action_payload
    );
    let r = raw_http(port, dup_len.as_bytes());
    assert_eq!(r.status, 400, "duplicate content-length: {}", r.body);
    assert_eq!(error_code(&r), "bad_request");

    // 3) A body without Content-Length is rejected.
    let no_len = format!(
        "POST /v1/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n{extract_payload}"
    );
    let r = raw_http(port, no_len.as_bytes());
    assert_eq!(r.status, 400, "missing content-length: {}", r.body);
    assert_eq!(error_code(&r), "bad_request");

    // 4) A 28 KiB header block exceeds the 16 KiB header budget.
    let mut huge_header = format!("POST /v1/action HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nX-Pad: ", action_payload.len());
    huge_header.push_str(&"a".repeat(28 * 1024));
    huge_header.push_str("\r\n\r\n");
    huge_header.push_str(&action_payload);
    let r = raw_http(port, huge_header.as_bytes());
    assert_eq!(r.status, 400, "28 KiB header: {}", r.body);
    assert_eq!(error_code(&r), "bad_request");

    // 5) A 1.2 MiB body with extraction/subtitle payloads is rejected with 413.
    let pad_len = 1200 * 1024usize;
    let mut big = String::from("{\"action\":\"set_subtitles\",\"id\":1,\"paths\":[\"");
    big.push_str(&"a".repeat(pad_len));
    big.push_str("\"],\"note\":\"");
    big.push_str(&extract_payload.replace('"', "'"));
    big.push_str("\"}");
    assert!(big.len() > 1024 * 1024);
    let r = http_request(port, "POST", "/v1/action", &[("Authorization", &auth), ("Content-Type", "application/json")], big.as_bytes());
    assert_eq!(r.status, 413, "oversized body: {}", r.body);
    assert_eq!(error_code(&r), "payload_too_large");
    assert!(!r.body.contains(&token));

    // 6) Non-JSON body / wrong content type are rejected.
    let r = http_request(port, "POST", "/v1/action", &[("Authorization", &auth), ("Content-Type", "application/json")], b"{not json");
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_json");
    let r = http_request(port, "POST", "/v1/action", &[("Authorization", &auth), ("Content-Type", "text/plain")], extract_payload.as_bytes());
    assert_eq!(r.status, 415);
    assert_eq!(error_code(&r), "unsupported_media_type");

    // No state change and no output / extracted files were created.
    let after = state_of(port, &token);
    assert_eq!(after, before, "state must be identical after rejected requests");
    assert!(list_files_recursive(&fixture.output_root).is_empty(), "no output or extracted subtitle may be created");
    // The server still works normally.
    let ok = get_with_token(port, &token, "/v1/health");
    assert_eq!(ok.status, 200);
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn concurrent_requests_are_serialized_and_answered() {
    let fixture = Fixture::new("concurrent");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let mut handles = Vec::new();
    for t in 0..8 {
        let token = fixture.token.clone();
        handles.push(std::thread::spawn(move || {
            for i in 0..20 {
                let state = get_with_token(port, &token, "/v1/state");
                assert_eq!(state.status, 200, "thread {t} iter {i}: {}", state.body);
                let value = state.json();
                assert_eq!(value["api_version"], json!(1));
                assert!(value["settings"].is_object(), "{value}");
                assert_eq!(value["settings"]["remux_only"], json!(false));
                assert_eq!(value["settings"]["loudness"], json!(false));
                let body = match (t + i) % 3 {
                    0 => json!({"action":"set_theme","theme": if (t + i) % 2 == 0 { "light" } else { "dark" }}),
                    1 => json!({"action":"set_output_content","content": if (t + i) % 2 == 0 { "audio_only" } else { "video_only" }}),
                    _ => json!({"action":"set_audio_format","format": if (t + i) % 2 == 0 { "flac" } else { "m4a" }}),
                };
                let r = post_action(port, &token, body.clone());
                assert_eq!(r.status, 200, "thread {t} iter {i} action {body}: {} {}", r.status, r.body);
                let j = r.json();
                assert_eq!(j["api_version"], json!(1), "thread {t} iter {i}: {}", r.body);
                assert_eq!(j["ok"], json!(true));
            }
            get_with_token(port, &token, "/v1/health").json()
        }));
    }
    for h in handles {
        let health = h.join().expect("worker thread");
        assert_eq!(health["test_mode"], json!(true));
        assert_eq!(health["api_version"], json!(1));
    }
    let state = state_of(port, &fixture.token);
    let settings = &state["settings"];
    assert!(matches!(settings["theme"].as_str(), Some("light") | Some("dark")), "{settings}");
    assert!(
        matches!(settings["output_content"].as_str(), Some("audio_only") | Some("video_only") | Some("full_video") | Some("separate")),
        "{settings}"
    );
    assert!(matches!(settings["audio_format"].as_str(), Some("flac") | Some("m4a") | Some("mp3") | Some("wav") | Some("opus")), "{settings}");
    assert_eq!(settings["remux_only"], json!(false));
    assert_eq!(settings["loudness"], json!(false));

    // Deterministic final write must win and be persisted.
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"video_only"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_audio_format","format":"flac"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_theme","theme":"light"})));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["settings"]["output_content"], json!("video_only"));
    assert_eq!(state["settings"]["audio_format"], json!("flac"));
    assert_eq!(state["settings"]["theme"], json!("light"));
    let saved = saved_config(&fixture);
    assert_eq!(saved.get("output_content"), None, "recipe changes stay in the session draft");
    assert_eq!(saved.get("audio_format"), None);
    assert_eq!(saved["theme"], json!("light"));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn two_servers_with_different_tokens_and_roots_are_isolated() {
    let fixture_a = fixture_with_dummy_ffmpeg("iso_a");
    let fixture_b = Fixture::new("iso_b");
    let src_dir = fixture_a.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("emb.mkv");
    std::fs::write(&source, b"fake mkv").unwrap();
    let server_a = fixture_a.spawn();
    let server_b = fixture_b.spawn();
    let port_a = server_a.port;
    let port_b = server_b.port;
    assert_ne!(port_a, port_b, "two servers must bind different ephemeral ports");
    let ready_a: Value = serde_json::from_str(&std::fs::read_to_string(&server_a.ready_file).unwrap()).unwrap();
    let ready_b: Value = serde_json::from_str(&std::fs::read_to_string(&server_b.ready_file).unwrap()).unwrap();
    assert_eq!(ready_a["port"], json!(port_a));
    assert_eq!(ready_b["port"], json!(port_b));
    assert!(!ready_a.to_string().contains(&fixture_a.token));
    assert!(!ready_b.to_string().contains(&fixture_b.token));
    assert!(!ready_a.to_string().contains(&fixture_b.token));

    // Cross-token access and token-less access are rejected.
    let r = get_with_token(port_b, &fixture_a.token, "/v1/health");
    assert_eq!(r.status, 401, "{}", r.body);
    assert_eq!(error_code(&r), "unauthorized");
    assert!(!r.body.contains(&fixture_a.token) && !r.body.contains(&fixture_b.token));
    let r = post_action(port_b, &fixture_a.token, json!({"action":"shutdown"}));
    assert_eq!(r.status, 401, "{}", r.body);
    assert_eq!(error_code(&r), "unauthorized");
    let r = get_with_token(port_a, &fixture_b.token, "/v1/state");
    assert_eq!(r.status, 401);
    let r = get_no_auth(port_a, "/v1/state");
    assert_eq!(r.status, 401);
    assert_eq!(error_code(&r), "unauthorized");
    // B is still alive after A's token tried to shut it down.
    assert_eq!(get_with_token(port_b, &fixture_b.token, "/v1/health").status, 200);

    // A cannot point its output directory into B's root (existing or new subdir).
    let before_b = list_files_recursive(&fixture_b.root);
    for target in [fixture_b.output_root.clone(), fixture_b.output_root.join("from-a")] {
        let r = post_action(port_a, &fixture_a.token, json!({"action":"set_output_dir","path":target.to_string_lossy()}));
        assert_eq!(r.status, 400, "target {target:?}: {} {}", r.status, r.body);
        assert_eq!(error_code(&r), "invalid_argument");
    }
    assert!(!fixture_b.output_root.join("from-a").exists());
    assert_eq!(list_files_recursive(&fixture_b.root), before_b, "B's root must be untouched");

    // A's extract_subtitle can only ever write inside A's root; with the dummy
    // ffmpeg it fails before creating anything, and B's root stays untouched.
    ok_json(&post_action(port_a, &fixture_a.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    let r = post_action(port_a, &fixture_a.token, json!({"action":"extract_subtitle","id":1,"ordinal":0}));
    assert_eq!(r.status, 503, "{} {}", r.status, r.body);
    assert_eq!(error_code(&r), "ffmpeg_unavailable");
    assert_eq!(list_files_recursive(&fixture_b.root), before_b);
    assert!(list_files_recursive(&fixture_a.output_root).is_empty());

    // Shutting down A removes only A's ready file and leaves B serving.
    let a_ready = fixture_a.ready.clone();
    let b_ready = fixture_b.ready.clone();
    server_a.shutdown();
    assert_eq!(server_a.join(), 0);
    assert!(!a_ready.exists(), "A's ready file must be removed");
    assert!(b_ready.exists(), "B's ready file must remain");
    assert_eq!(get_with_token(port_b, &fixture_b.token, "/v1/health").status, 200);
    let state_b = state_of(port_b, &fixture_b.token);
    assert_eq!(state_b["queue"], json!([]));
    assert_eq!(state_b["completed"], json!([]));
    assert!(same_path(Path::new(state_b["settings"]["output_dir"].as_str().unwrap()), &fixture_b.output_root));

    server_b.shutdown();
    assert_eq!(server_b.join(), 0);
    assert!(!b_ready.exists(), "B's ready file must be removed on its own shutdown");
}

#[test]
fn oversized_event_wait_does_not_block_other_requests() {
    let fixture = Fixture::new("wait_nonblock");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let token = fixture.token.clone();
    ok_json(&post_action(port, &token, json!({"action":"clear_log"})));
    let cursor = get_with_token(port, &token, "/v1/events?after=0&timeout_ms=0").json()["last_seq"].as_u64().unwrap();
    let waiter_token = token.clone();
    let waiter = std::thread::spawn(move || {
        let started = Instant::now();
        let resp = get_with_token(port, &waiter_token, &format!("/v1/events?after={cursor}&timeout_ms=2000"));
        (resp.status, resp.json(), started.elapsed())
    });
    std::thread::sleep(Duration::from_millis(100));
    let started = Instant::now();
    let state = get_with_token(port, &token, "/v1/state");
    let elapsed = started.elapsed();
    assert_eq!(state.status, 200, "{}", state.body);
    assert!(elapsed < Duration::from_millis(500), "/v1/state blocked behind long-poll: {elapsed:?}");
    let (status, body, waited) = waiter.join().expect("waiter thread");
    assert_eq!(status, 200, "{body}");
    assert!(waited >= Duration::from_millis(1500), "long-poll returned too early: {waited:?}");
    assert_eq!(body["events"], json!([]));
    assert_eq!(body["next_after"], json!(cursor));
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn test_hooks_sources_do_not_reference_preview_or_libmpv() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    // The headless engine and the CLI now live outside the debug-only module;
    // keep the "no preview/libmpv" guard over all of them, recursively.
    fn collect_rs(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_rs(&path, files);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                files.push(path);
            }
        }
    }
    let mut files = vec![manifest.join("src").join("cli.rs")];
    collect_rs(&manifest.join("src").join("cli"), &mut files);
    collect_rs(&manifest.join("src").join("engine"), &mut files);
    collect_rs(&manifest.join("src").join("test_hooks"), &mut files);
    assert!(files.len() >= 8, "expected CLI, engine and test_hooks modules, got {files:?}");
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        for needle in ["preview::", "PreviewEngine", "ANQUE_LIBMPV_PATH"] {
            assert!(!text.contains(needle), "{path:?} must not reference {needle}");
        }
    }
}

#[test]
#[ignore]
fn real_repeated_batches_increment_ids_and_never_overwrite_existing_deliverables() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_repeat");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("clip.mp4");
    make_av_clip(&ff, &source, 1.5, "160x90", 24, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_dir","path":out_dir.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_output_content","content":"separate"})));
    ok_json(&post_action(port, &fixture.token, json!({"action":"set_audio_format","format":"flac"})));

    // Batch 1: clip.mp4 + clip_audio.flac.
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    let start1 = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(start1["batch_id"], json!(1));
    let mut after = 0u64;
    let events1 = wait_batch_events(port, &fixture.token, &mut after, 1, Duration::from_secs(120));
    let finished1 = events_for(&events1, "file_finished", 1);
    assert_eq!(finished1.len(), 1);
    assert_eq!(finished1[0]["outcome"], json!("done"), "{:?}", finished1[0]);
    let final1 = PathBuf::from(finished1[0]["final_path"].as_str().unwrap());
    let state = state_of(port, &fixture.token);
    let sidecar1 = PathBuf::from(state["completed"][0]["sidecar_path"].as_str().expect("sidecar 1"));
    assert!(final1.is_file() && sidecar1.is_file(), "{final1:?} {sidecar1:?}");
    assert_eq!(final1.file_name().unwrap().to_string_lossy().to_lowercase(), "clip.mp4");
    let final1_bytes = std::fs::read(&final1).unwrap();
    let final1_mtime = std::fs::metadata(&final1).unwrap().modified().unwrap();
    let sidecar1_bytes = std::fs::read(&sidecar1).unwrap();
    let sidecar1_mtime = std::fs::metadata(&sidecar1).unwrap().modified().unwrap();
    let cursor_after_batch1 = after;

    // Batch 2 with the same source: the original name collides, so the plan
    // must pick "clip (2).mp4". Pre-create a sentinel at the planned sidecar
    // path before the batch starts so the worker has to rename its sidecar
    // instead of overwriting the existing file.
    ok_json(&post_action(port, &fixture.token, json!({"action":"add_files","paths":[source.to_string_lossy()]})));
    let queued = state_of(port, &fixture.token);
    let planned_final_text = queued["queue"][0]["planned"].as_str().unwrap().to_string();
    assert!(planned_final_text.to_lowercase().ends_with("clip (2).mp4"), "{planned_final_text}");
    let sidecar2_planned = PathBuf::from(queued["queue"][0]["planned_sidecar"].as_str().expect("planned sidecar"));
    assert!(sidecar2_planned.to_string_lossy().to_lowercase().ends_with("clip (2)_audio.flac"), "{sidecar2_planned:?}");
    let sentinel = b"KEEP-SIDECAR-SENTINEL";
    std::fs::write(&sidecar2_planned, sentinel).unwrap();
    let sentinel_mtime = std::fs::metadata(&sidecar2_planned).unwrap().modified().unwrap();
    let start2 = ok_json(&post_action(port, &fixture.token, json!({"action":"start"})));
    assert_eq!(start2["batch_id"], json!(2));
    let planned_final_json = PathBuf::from(start2["finals"][0].as_str().unwrap());
    assert_eq!(
        planned_final_json.file_name().unwrap().to_string_lossy().to_lowercase(),
        "clip (2).mp4",
        "planned {planned_final_json:?}"
    );
    assert_eq!(start2["sidecars"][0], json!(sidecar2_planned.to_string_lossy()));

    let events2 = wait_batch_events(port, &fixture.token, &mut after, 2, Duration::from_secs(120));
    let finished2 = events_for(&events2, "file_finished", 2);
    assert_eq!(finished2.len(), 1);
    assert_eq!(finished2[0]["outcome"], json!("done"), "{:?}", finished2[0]);
    let final2 = PathBuf::from(finished2[0]["final_path"].as_str().unwrap());
    assert!(final2.is_file());
    assert_ne!(final2.to_string_lossy().to_lowercase(), final1.to_string_lossy().to_lowercase());
    assert_eq!(final2.file_name().unwrap().to_string_lossy().to_lowercase(), "clip (2).mp4");

    let state = state_of(port, &fixture.token);
    assert_eq!(state["completed"].as_array().unwrap().len(), 2);
    assert_eq!(state["completed"][0]["id"], json!(2));
    assert_eq!(state["completed"][1]["id"], json!(1));
    let sidecar2 = PathBuf::from(state["completed"][0]["sidecar_path"].as_str().expect("sidecar 2 resolved"));
    assert!(sidecar2.is_file(), "{sidecar2:?}");
    assert_ne!(
        sidecar2.to_string_lossy().to_lowercase(),
        sidecar2_planned.to_string_lossy().to_lowercase(),
        "worker must rename a colliding sidecar"
    );
    assert_eq!(std::fs::read(&sidecar2_planned).unwrap(), sentinel, "pre-existing sidecar must not be overwritten");
    assert_eq!(std::fs::metadata(&sidecar2_planned).unwrap().modified().unwrap(), sentinel_mtime);
    assert!(std::fs::metadata(&sidecar2).unwrap().len() > 0);
    let info = banner(&ff, &sidecar2);
    assert!(info.contains("Audio: flac") && !info.contains("Video:"), "{info}");

    // Batch 1 deliverables are intact byte-for-byte.
    assert_eq!(std::fs::metadata(&final1).unwrap().len(), final1_bytes.len() as u64);
    assert_eq!(std::fs::read(&final1).unwrap(), final1_bytes);
    assert_eq!(std::fs::metadata(&final1).unwrap().modified().unwrap(), final1_mtime);
    assert_eq!(std::fs::read(&sidecar1).unwrap(), sidecar1_bytes);
    assert_eq!(std::fs::metadata(&sidecar1).unwrap().modified().unwrap(), sidecar1_mtime);
    assert!(after > cursor_after_batch1, "seq cursor must advance across batches");
    assert_eq!(state["last_batch"]["batch_id"], json!(2));
    assert_eq!(state["last_batch"]["done"], json!(1));
    assert_work_cleaned(&out_dir);
    assert_no_ffmpeg_children();
    assert_eq!(guard.shutdown(), 0);
}

// ---------------------------------------------------------------- Task model + loopback agent surface

fn wait_for_event(port: u16, token: &str, after: &mut u64, kind: &str, timeout: Duration) -> Vec<Value> {
    let deadline = Instant::now() + timeout;
    let mut out: Vec<Value> = Vec::new();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let brief: Vec<&Value> = out.iter().filter(|e| e["type"] != json!("log") && e["type"] != json!("file_progress")).collect();
            panic!("timed out waiting for event {kind}; events so far: {brief:?}");
        }
        let timeout_ms = remaining.as_millis().min(2000).max(1);
        let path = format!("/v1/events?after={}&timeout_ms={}&limit=500", *after, timeout_ms);
        let resp = get_with_token(port, token, &path);
        assert_eq!(resp.status, 200, "events failed: {} {}", resp.status, resp.body);
        let body = resp.json();
        for ev in body["events"].as_array().unwrap().clone() {
            let seq = ev["seq"].as_u64().unwrap();
            assert!(seq > *after);
            *after = seq;
            let hit = ev["type"] == json!(kind);
            out.push(ev);
            if hit {
                return out;
            }
        }
    }
}

fn task_api_fixture_source(fixture: &Fixture, name: &str) -> String {
    let dir = fixture.root.join("src");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, b"not-decoded-yet").unwrap();
    path.to_string_lossy().into_owned()
}

#[test]
fn catalog_and_task_queue_actions_edit_snapshots_through_the_loopback_api() {
    let fixture = Fixture::new("task_api");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();

    let catalog = get_with_token(port, &fixture.token, "/v1/catalog");
    assert_eq!(catalog.status, 200, "{}", catalog.body);
    let cat = catalog.json();
    assert!(cat["templates"].as_array().unwrap().iter().any(|t| t["id"] == json!("h264-mp4")));
    assert!(cat["task_kinds"].as_array().unwrap().len() >= 5);
    assert!(cat["backends"].as_array().unwrap().iter().any(|b| b["key"] == json!("h264_cpu")));

    let a = task_api_fixture_source(&fixture, "a.mp4");
    let b = task_api_fixture_source(&fixture, "b.mp4");
    let out = fixture.output_root.join("tasks-out");

    let first = ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue",
        "paths": [a],
        "params": {"template": "h264-mp4", "backend": "h264_cpu", "quality": "high", "output_dir": out.to_string_lossy()}
    })));
    assert_eq!(first["task"]["id"], json!(1));
    assert_eq!(first["task"]["kind"], json!("convert"));
    assert_eq!(first["task"]["checked"], json!(true));
    assert_eq!(first["task"]["params"]["quality"], json!("high"));

    let second = ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue",
        "paths": [b],
        "params": {"template": "h264-mp4", "backend": "h264_cpu", "quality": "low"}
    })));
    assert_eq!(second["task"]["id"], json!(2));

    let state = state_of(port, &fixture.token);
    assert_eq!(state["queue"], json!([]), "explicit task paths do not touch the draft queue");
    assert_eq!(state["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(state["run"]["lifecycle"], json!("lifecycle_stopped"));

    ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.set_checked", "ids": [2], "checked": false})));
    assert_eq!(state_of(port, &fixture.token)["tasks"][1]["checked"], json!(false));
    ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.select_all", "checked": true})));
    assert!(state_of(port, &fixture.token)["tasks"].as_array().unwrap().iter().all(|t| t["checked"] == json!(true)));

    let reordered = ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.reorder", "ids": [2, 1]})));
    assert_eq!(reordered["order"], json!([2, 1]));
    ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.move", "id": 1, "to": 0})));
    assert_eq!(state_of(port, &fixture.token)["tasks"][0]["id"], json!(1));

    // Snapshot edit: changes live in the working copy; update writes them back
    // without leaking into the draft settings.
    let draft_quality_before = state_of(port, &fixture.token)["settings"]["quality"].clone();
    let editing = ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.begin_edit", "id": 1})));
    assert_eq!(editing["editing"], json!(true));
    assert_eq!(state_of(port, &fixture.token)["edit_task_id"], json!(1));
    ok_json(&post_action(port, &fixture.token, json!({"action": "set_quality", "quality": "low"})));
    assert_eq!(state_of(port, &fixture.token)["edit_task_id"], json!(1));
    let updated = ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.update_snapshot"})));
    assert_eq!(updated["task"]["params"]["quality"], json!("low"));
    assert_eq!(updated["restarted"], json!(false));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["edit_task_id"], Value::Null);
    assert_eq!(state["settings"]["quality"], draft_quality_before, "snapshot edit must not leak into draft settings");
    assert_eq!(state["tasks"][0]["params"]["quality"], json!("low"));

    // Cancel restores the draft untouched.
    ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.begin_edit", "id": 2})));
    ok_json(&post_action(port, &fixture.token, json!({"action": "set_quality", "quality": "high"})));
    ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.cancel_edit"})));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["tasks"][1]["params"]["quality"], json!("low"));
    assert_eq!(state["settings"]["quality"], draft_quality_before);

    // Validation errors are stable.
    let r = post_action(port, &fixture.token, json!({"action": "tasks.get", "id": 999}));
    assert_eq!(r.status, 400);
    assert_eq!(error_code(&r), "invalid_argument");
    let err_body = r.json();
    let err = &err_body["error"];
    assert!(err["reason_key"].as_str().unwrap().starts_with("fail_human_"));
    assert!(!err["human"].as_str().unwrap().is_empty());
    assert!(!err["suggestion"].as_str().unwrap().is_empty());
    assert_eq!(err["raw"], err["message"]);
    let r = post_action(port, &fixture.token, json!({"action": "tasks.move", "id": 999, "to": 0}));
    assert_eq!(r.status, 400);
    let r = post_action(port, &fixture.token, json!({"action": "tasks.reorder", "ids": [1]}));
    assert_eq!(r.status, 400);
    let r = post_action(port, &fixture.token, json!({"action": "tasks.cancel_edit"}));
    assert_eq!(r.status, 409);
    assert_eq!(error_code(&r), "not_editing");
    let removed = ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.remove", "ids": [2]})));
    assert_eq!(removed["removed"], json!([2]));
    ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.clear"})));
    assert_eq!(state_of(port, &fixture.token)["tasks"], json!([]));

    // Optional per-input extras are frozen into the task snapshot.
    let srt = fixture.root.join("src").join("c.srt");
    std::fs::write(&srt, "1\n00:00:00,000 --> 00:00:01,000\nhi\n").unwrap();
    let with_extras = ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue",
        "paths": [b],
        "params": {"template": "h264-mp4", "backend": "h264_cpu", "output_dir": out.to_string_lossy(), "remux_only": true},
        "extras": [{"removed_subtitles": [0, 0, 2], "subtitles": [srt.to_string_lossy()]}]
    })));
    let te = &with_extras["task"];
    assert_eq!(te["kind"], json!("remux"));
    assert_eq!(te["inputs"][0]["extras"]["removed_subtitles"], json!([0, 2]));
    assert_eq!(te["inputs"][0]["extras"]["subtitles"][0], json!(srt.to_string_lossy().to_string()));
    // Extra keys and bad extras are rejected with structured errors.
    let r = post_action(port, &fixture.token, json!({"action": "tasks.enqueue", "paths": [b], "params": {"bogus": 1}}));
    assert_eq!(r.status, 400);
    let r = post_action(port, &fixture.token, json!({"action": "tasks.enqueue", "paths": [b], "extras": [{"trim": {"start_frame": 9, "end_frame": 1}}]}));
    assert_eq!(r.status, 400);
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn real_tasks_run_sequentially_append_while_paused_and_interrupt_on_stop() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("task_seq");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let source = src_dir.join("source.mp4");
    // Long enough to pause/stop while the encoder is still live.
    make_av_clip(&ff, &source, 6.0, "480x270", 24, true);
    let out1 = fixture.output_root.join("seq-1");
    let out2 = fixture.output_root.join("seq-2");
    let out3 = fixture.output_root.join("seq-3");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();

    let selected = post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"}));
    if selected.status == 409 {
        eprintln!("h264_cpu unavailable on this machine; skipping: {}", selected.body);
        return;
    }
    ok_json(&selected);
    for (name, out, quality) in [("a.mp4", &out1, "high"), ("b.mp4", &out2, "low")] {
        let p = src_dir.join(name);
        make_av_clip(&ff, &p, 1.0, "160x90", 24, true);
        ok_json(&post_action(port, &fixture.token, json!({
            "action": "tasks.enqueue",
            "paths": [p.to_string_lossy()],
            "params": {"template": "h264-mp4", "backend": "h264_cpu", "quality": quality, "output_dir": out.to_string_lossy()}
        })));
    }
    let mut after = 0u64;
    let started = ok_json(&post_action(port, &fixture.token, json!({"action": "start"})));
    assert_eq!(started["lifecycle"], json!("lifecycle_running"));
    assert_eq!(started["active_task_id"], json!(1));
    assert_eq!(started["run_id"], json!(1));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["run"]["run_id"], json!(1));
    assert_eq!(state["run"]["task_ordinal"], json!(1));
    assert_eq!(state["run"]["tasks_total"], json!(2));
    assert_eq!(state["run"]["active_task_id"], json!(1));
    assert_eq!(state["run"]["files"].as_array().unwrap().len(), 1);
    assert!(state["run"]["files"][0]["state"].is_string());

    // Pause the live encoder, verify lock, append a third task, then resume.
    let paused = ok_json(&post_action(port, &fixture.token, json!({"action": "pause"})));
    assert_eq!(paused["state"], json!("paused"));
    assert_eq!(state_of(port, &fixture.token)["run"]["lifecycle"], json!("lifecycle_paused"));
    let locked = post_action(port, &fixture.token, json!({"action": "tasks.begin_edit", "id": 1}));
    assert_eq!(locked.status, 409, "{}", locked.body);
    assert_eq!(error_code(&locked), "task_locked");
    let locked = post_action(port, &fixture.token, json!({"action": "tasks.set_checked", "ids": [1], "checked": false}));
    assert_eq!(locked.status, 409);
    assert_eq!(error_code(&locked), "task_locked");
    // The draft stays editable while a task run is paused: build a new task
    // through the ordinary draft actions, then enqueue it without paths.
    ok_json(&post_action(port, &fixture.token, json!({"action": "set_output_dir", "path": out3.to_string_lossy()})));
    ok_json(&post_action(port, &fixture.token, json!({"action": "set_quality", "quality": "low"})));
    let draft_added = ok_json(&post_action(port, &fixture.token, json!({"action": "add_files", "paths": [source.to_string_lossy()]})));
    let draft_id = draft_added["added"][0]["id"].as_u64().unwrap();
    ok_json(&post_action(port, &fixture.token, json!({"action": "set_trim", "id": draft_id, "start_frame": 0, "end_frame": 11})));
    let appended = ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.enqueue"})));
    assert_eq!(appended["task"]["id"], json!(3));
    assert_eq!(appended["task"]["params"]["quality"], json!("low"));
    assert_eq!(appended["task"]["params"]["output_dir"], json!(out3.to_string_lossy()));
    assert_eq!(appended["task"]["inputs"][0]["extras"]["trim"]["frames"], json!(12));
    assert_eq!(state_of(port, &fixture.token)["queue"], json!([]));
    // Sealed tasks and draft settings did not leak into each other.
    let state = state_of(port, &fixture.token);
    assert_eq!(state["tasks"][0]["params"]["quality"], json!("high"));
    assert_eq!(state["tasks"][1]["params"]["quality"], json!("low"));
    assert_eq!(state["run"]["tasks_total"], json!(3));
    ok_json(&post_action(port, &fixture.token, json!({"action": "resume"})));

    let events = wait_for_event(port, &fixture.token, &mut after, "run_finished", Duration::from_secs(180));
    assert_eq!(events.last().unwrap()["run_id"], json!(1));
    assert_eq!(events.last().unwrap()["stopped"], json!(false));
    let started_events: Vec<&Value> = events.iter().filter(|e| e["type"] == json!("task_started")).collect();
    let started_tasks: Vec<u64> = started_events.iter().filter_map(|e| e["task_id"].as_u64()).collect();
    assert_eq!(started_tasks, vec![1, 2, 3], "tasks must run in queue order, including the paused append");
    let ordinals: Vec<u64> = started_events.iter().filter_map(|e| e["task_ordinal"].as_u64()).collect();
    assert_eq!(ordinals, vec![1, 2, 3]);
    assert_eq!(started_events[2]["tasks_total"], json!(3));
    let finished_tasks: Vec<u64> = events
        .iter()
        .filter(|e| e["type"] == json!("task_finished"))
        .filter_map(|e| e["task_id"].as_u64())
        .collect();
    assert_eq!(finished_tasks, vec![1, 2, 3]);
    let state = state_of(port, &fixture.token);
    let finished_slots: Vec<u64> = state["tasks"].as_array().unwrap().iter().map(|t| t["id"].as_u64().unwrap()).collect();
    assert_eq!(finished_slots, vec![1, 2, 3], "completed tasks stay in their original slots");
    assert!(state["tasks"].as_array().unwrap().iter().all(|t| t["state"] == json!("completed")));
    assert_eq!(state["errors"], json!([]));
    assert_eq!(state["run"]["lifecycle"], json!("lifecycle_stopped"));
    assert_eq!(state["run"]["tasks_finished"], json!(3));
    let completed = state["completed"].as_array().unwrap();
    assert_eq!(completed.len(), 3);
    assert!(completed.iter().all(|c| c["status"] == json!("done")));
    // The trimmed third task must not publish the full-length clip frame count.
    let trimmed_len = std::fs::metadata(std::fs::read_dir(&out3).unwrap().flatten().find(|e| e.path().is_file()).unwrap().path())
        .unwrap()
        .len();
    let full_len = std::fs::metadata(std::fs::read_dir(&out2).unwrap().flatten().find(|e| e.path().is_file()).unwrap().path())
        .unwrap()
        .len();
    assert!(trimmed_len < full_len, "trimmed task output ({trimmed_len}) should be smaller than full output ({full_len})");
    for out in [&out1, &out2, &out3] {
        let mp4s: Vec<_> = std::fs::read_dir(out)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().map(|x| x.eq_ignore_ascii_case("mp4")).unwrap_or(false))
            .collect();
        assert_eq!(mp4s.len(), 1, "one output in {}", out.display());
        assert!(std::fs::metadata(mp4s[0].path()).unwrap().len() > 0);
        assert_work_cleaned(out);
    }

    // Interrupt a running task, edit its snapshot and confirm the whole task
    // resets to queued with no carried-over partial progress.
    let out4 = fixture.output_root.join("seq-4");
    let a4 = src_dir.join("a.mp4");
    // Two inputs: stop during the second one leaves the first in the ledger
    // while the interrupted task keeps only the remainder.
    let fourth = ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue",
        "paths": [a4.to_string_lossy(), source.to_string_lossy()],
        "params": {"template": "h264-mp4", "backend": "h264_cpu", "quality": "high", "output_dir": out4.to_string_lossy()}
    })));
    assert_eq!(fourth["task"]["id"], json!(4));
    let second_started = ok_json(&post_action(port, &fixture.token, json!({"action": "start"})));
    assert_eq!(second_started["run_id"], json!(2));
    // Wait until the short first input has been published, then stop the long one.
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let state = state_of(port, &fixture.token);
        if state["completed"].as_array().unwrap().iter().any(|c| c["task_id"] == json!(4) && c["status"] == json!("done")) {
            break;
        }
        assert!(Instant::now() < deadline, "first input of task 4 never finished");
        std::thread::sleep(Duration::from_millis(40));
    }
    ok_json(&post_action(port, &fixture.token, json!({"action": "stop"})));
    let events = wait_for_event(port, &fixture.token, &mut after, "task_interrupted", Duration::from_secs(60));
    assert!(events.iter().any(|e| e["type"] == json!("task_interrupted")));
    let drained = wait_for_event(port, &fixture.token, &mut after, "run_finished", Duration::from_secs(5));
    assert_eq!(drained.last().unwrap()["stopped"], json!(true));
    assert_eq!(drained.last().unwrap()["run_id"], json!(2));
    let state = state_of(port, &fixture.token);
    // Completed tasks keep their slots, so task 4 is not at index 0 anymore.
    let task4 = state["tasks"].as_array().unwrap().iter().find(|t| t["id"] == json!(4)).expect("interrupted task stays in its slot");
    assert_eq!(task4["state"], json!("interrupted"));
    assert_eq!(task4["completed_inputs"].as_array().unwrap().len(), 1);
    assert_eq!(task4["inputs"].as_array().unwrap().len(), 2);
    assert!(state["tasks"].as_array().unwrap().iter().take(3).all(|t| t["state"] == json!("completed")));
    assert_eq!(state["run"]["lifecycle"], json!("lifecycle_stopped"));
    let first_count = std::fs::read_dir(&out4).unwrap().flatten().filter(|e| e.path().is_file()).count();
    assert_eq!(first_count, 1, "published output of the completed input stays on disk");
    // Editing the interrupted snapshot resets the whole task: no carried
    // partial progress, all inputs run again from scratch.
    ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.begin_edit", "id": 4})));
    assert_eq!(state_of(port, &fixture.token)["queue"].as_array().unwrap().len(), 2);
    ok_json(&post_action(port, &fixture.token, json!({"action": "set_quality", "quality": "low"})));
    let updated = ok_json(&post_action(port, &fixture.token, json!({"action": "tasks.update_snapshot", "id": 4})));
    assert_eq!(updated["restarted"], json!(true));
    assert_eq!(updated["task"]["state"], json!("queued"));
    assert_eq!(updated["task"]["completed_inputs"], json!([]));
    assert_eq!(updated["task"]["params"]["quality"], json!("low"));
    // Starting again runs the full two-input task under the new snapshot.
    ok_json(&post_action(port, &fixture.token, json!({"action": "start"})));
    let rerun = wait_for_event(port, &fixture.token, &mut after, "run_finished", Duration::from_secs(180));
    let rerun_started: Vec<&Value> = rerun
        .iter()
        .filter(|e| e["type"] == json!("task_started") && e["task_id"] == json!(4))
        .collect();
    assert_eq!(rerun_started.len(), 1);
    assert_eq!(rerun_started[0]["total"], json!(2), "whole task reruns, not just the unfinished file");
    let state = state_of(port, &fixture.token);
    let slots = state["tasks"].as_array().unwrap();
    assert_eq!(slots.len(), 4, "all four completed tasks remain in place");
    let task4 = slots.iter().find(|t| t["id"] == json!(4)).unwrap();
    assert_eq!(task4["state"], json!("completed"));
    assert_eq!(task4["completion"]["done"], json!(2));
    assert_eq!(task4["completion"]["failed"], json!(0));
    let done_for_4 = state["completed"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["task_id"] == json!(4) && c["status"] == json!("done"))
        .count();
    assert_eq!(done_for_4, 3, "one old published output plus two fresh outputs from the reset task");
    assert_eq!(guard.shutdown(), 0);
}

#[test]
fn real_task_preflight_failure_does_not_block_the_next_task_and_reports_friendly_and_raw_error() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("task_fail");
    let src_dir = fixture.root.join("src");
    std::fs::create_dir_all(&src_dir).unwrap();
    let gone = src_dir.join("gone.mp4");
    make_av_clip(&ff, &gone, 1.0, "160x90", 24, true);
    let good = src_dir.join("good.mp4");
    make_av_clip(&ff, &good, 1.0, "160x90", 24, true);
    let out1 = fixture.output_root.join("fail-1");
    let out2 = fixture.output_root.join("fail-2");
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    let selected = post_action(port, &fixture.token, json!({"action":"select_backend","backend":"h264_cpu"}));
    if selected.status == 409 {
        eprintln!("h264_cpu unavailable on this machine; skipping: {}", selected.body);
        return;
    }
    ok_json(&selected);
    ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue",
        "paths": [gone.to_string_lossy()],
        "params": {"template": "h264-mp4", "backend": "h264_cpu", "output_dir": out1.to_string_lossy()}
    })));
    ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue",
        "paths": [good.to_string_lossy()],
        "params": {"template": "h264-mp4", "backend": "h264_cpu", "output_dir": out2.to_string_lossy()}
    })));
    std::fs::remove_file(&gone).unwrap();
    let mut after = 0u64;
    ok_json(&post_action(port, &fixture.token, json!({"action": "start"})));
    let events = wait_for_event(port, &fixture.token, &mut after, "run_finished", Duration::from_secs(120));
    let failed = events.iter().find(|e| e["type"] == json!("task_failed")).expect("task_failed event");
    let err = &failed["error"];
    assert_eq!(err["reason_key"], json!("fail_human_source_missing"));
    assert!(!err["human"].as_str().unwrap().is_empty());
    assert!(!err["suggestion"].as_str().unwrap().is_empty());
    assert!(err["raw"].as_str().unwrap().contains("gone.mp4"));
    let finished = events.iter().find(|e| e["type"] == json!("task_finished")).expect("second task finished");
    assert_eq!(finished["task_id"], json!(2));
    let state = state_of(port, &fixture.token);
    let slots = state["tasks"].as_array().unwrap();
    assert_eq!(slots.len(), 2, "preflight failure and success both remain in their slots");
    assert_eq!(slots[0]["id"], json!(1));
    assert_eq!(slots[0]["state"], json!("completed"));
    assert_eq!(slots[0]["completion"], json!({"done": 0, "failed": 1}));
    assert_eq!(slots[1]["id"], json!(2));
    assert_eq!(slots[1]["state"], json!("completed"));
    assert_eq!(slots[1]["completion"], json!({"done": 1, "failed": 0}));
    let completed = state["completed"].as_array().unwrap();
    assert!(completed.iter().any(|c| c["status"] == json!("failed") && c["error"]["reason_key"] == json!("fail_human_source_missing")));
    assert!(completed.iter().any(|c| c["status"] == json!("done")));
    let errors = state["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["task_id"], json!(1));
    assert_eq!(errors[0]["path"], json!(gone.to_string_lossy()));
    assert_eq!(errors[0]["error"]["reason_key"], json!("fail_human_source_missing"));
    assert!(errors[0]["error"]["human"].as_str().unwrap().len() > 0);
    assert!(errors[0]["error"]["suggestion"].as_str().unwrap().len() > 0);
    assert!(errors[0]["error"]["raw"].as_str().unwrap().contains("gone.mp4"));
    assert!(std::fs::read_dir(&out2).unwrap().flatten().any(|e| e.path().is_file()));
    // After the run the session is in task mode: a plain start with no
    // checked tasks must not silently fall back to a flat draft batch.
    let r = post_action(port, &fixture.token, json!({"action": "start"}));
    assert_eq!(r.status, 409, "{}", r.body);
    assert_eq!(error_code(&r), "no_tasks_checked");
    assert_eq!(guard.shutdown(), 0);
}

#[test]
#[ignore]
fn real_merge_task_publishes_one_normalized_ordered_output() {
    let ff = ffmpeg_path();
    let fixture = fixture_with_ffmpeg("real_merge");
    let src_dir = fixture.root.join("src");
    let out_dir = fixture.output_root.join("merged-out");
    std::fs::create_dir_all(&src_dir).unwrap();
    let a = src_dir.join("first.mp4");
    let b = src_dir.join("second.mp4");
    make_av_clip(&ff, &a, 1.0, "160x90", 24, true);
    make_av_clip(&ff, &b, 1.0, "160x90", 24, true);
    let guard = ServerGuard::new(fixture.spawn());
    let port = guard.port();
    ok_json(&post_action(port, &fixture.token, json!({
        "action": "tasks.enqueue",
        "paths": [a.to_string_lossy(), b.to_string_lossy()],
        "params": {"template": "h264-mp4", "backend": "h264_cpu", "quality": "medium", "output_dir": out_dir.to_string_lossy(), "merge_sequence": true, "loudness": true, "output_content": "audio_only"}
    })));
    let state = state_of(port, &fixture.token);
    assert_eq!(state["tasks"][0]["kind"], json!("merge"));
    assert_eq!(state["tasks"][0]["params"]["merge_sequence"], json!(true));
    assert_eq!(state["tasks"][0]["params"]["output_content"], json!("full_video"), "merge normalizes to one full-video deliverable");
    assert_eq!(state["tasks"][0]["params"]["loudness"], json!(false));
    let mut after = 0u64;
    let started = ok_json(&post_action(port, &fixture.token, json!({"action": "start"})));
    assert_eq!(started["lifecycle"], json!("lifecycle_running"));
    assert_eq!(state_of(port, &fixture.token)["run"]["files"].as_array().unwrap().len(), 1, "one outcome for the merged film");
    let events = wait_for_event(port, &fixture.token, &mut after, "run_finished", Duration::from_secs(180));
    let started_events: Vec<&Value> = events.iter().filter(|e| e["type"] == json!("task_started")).collect();
    assert_eq!(started_events.len(), 1, "{events:?}");
    assert_eq!(started_events[0]["kind"], json!("merge"));
    assert_eq!(started_events[0]["total"], json!(1));
    let finished = events.iter().filter(|e| e["type"] == json!("task_finished")).collect::<Vec<_>>();
    assert_eq!(finished.len(), 1, "{events:?}");
    assert_eq!(finished[0]["task_id"], json!(1));
    let state = state_of(port, &fixture.token);
    let files: Vec<_> = std::fs::read_dir(&out_dir).unwrap().flatten().filter(|e| e.path().is_file()).collect();
    assert_eq!(files.len(), 1, "exactly one merged deliverable: {files:?}");
    let out = files[0].path();
    let frames = anque_video_converter::ffmpeg::count_video_frames(&ff, &out.to_string_lossy()).unwrap();
    assert_eq!(frames, 48, "two 1 s @24 fps clips merge to 48 normalized frames");
    let samples = anque_video_converter::ffmpeg::count_audio_samples(&ff, &out.to_string_lossy()).unwrap();
    assert!(samples.abs_diff(96_000) <= 4096, "about two seconds of audio, got {samples}");
    assert_work_cleaned(&out_dir);
    assert_eq!(guard.shutdown(), 0);
}
