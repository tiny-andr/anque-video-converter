//! Release-style gate: a binary built without the `test-hooks` feature must
//! reject `--test-mode` with exit code 2 and never create a ready file.

use std::fs;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn release_style_build_rejects_test_mode_without_ready_file() {
    if cfg!(feature = "test-hooks") {
        return;
    }
    let unique = format!(
        "anque-test-hooks-gate-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let dir = std::env::temp_dir().join(unique);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config.json");
    let output = dir.join("out");
    let ready = dir.join("ready.json");
    let token = "gate-token-0123456789abcdef0123456789abcdef";

    let mut child = Command::new(env!("CARGO_BIN_EXE_anque_video_converter"))
        .arg("--test-mode")
        .env("ANQUE_TEST_TOKEN", token)
        .env("ANQUE_CONFIG", &config)
        .env("ANQUE_TEST_OUTPUT_DIR", &output)
        .env("ANQUE_TEST_READY_FILE", &ready)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn binary");

    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait().expect("try_wait") {
            Some(status) => break status,
            None => {
                if Instant::now() > deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_dir_all(&dir);
                    panic!("binary did not exit within 5 seconds for --test-mode");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    assert_eq!(status.code(), Some(2), "release-style build must exit with code 2");
    assert!(!ready.exists(), "rejected --test-mode must not create a ready file");
    assert!(!output.exists(), "rejected --test-mode must not create the output root");
    let _ = fs::remove_dir_all(&dir);
}
