//! Real sample-based size estimation for the draft's normal quality tier.
//!
//! Target-size mode itself is driven by the requested cap, not by this module.
//! The grey number shown before the user edits it is a starting suggestion:
//! "what would this file weigh at the current codec / acceleration / quality /
//! resolution?" To answer that honestly we encode a short, real slice with the
//! real encoder arguments into the template's container, measure the resulting
//! file (video + audio + muxing overhead), and extrapolate linearly to the
//! output duration. This is still an estimate: content complexity varies
//! across a file, so the UI never presents it as a guarantee.
//!
//! Runs happen on a background thread only while the app is idle. Changing a
//! setting cancels the obsolete trial encoder; starting a batch cancels any
//! trial so it can never compete with the deliverable.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::ffmpeg::{command_with_no_window, probe_media, probe_video_color};
use crate::formats::{audio_encode_args_for, backend_by_key, build_video_args_for, template_by_id, AudioCodec, Quality, Resolution};
use crate::hdr2sdr::{self, HdrTreatment};
use crate::p0::with_frame_filters_and_tone_map;

/// Longest slice actually encoded for an estimate, in seconds.
pub const SAMPLE_SECS: f64 = 1.5;
/// Where inside the kept range the sample is taken, as a fraction of the
/// available slack. A quarter in avoids most intros and trailing credits.
pub const SAMPLE_START_FRACTION: f64 = 0.25;
/// Changes are coalesced so dragging a control does not launch a trial per tick.
pub const DEBOUNCE: Duration = Duration::from_millis(320);

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// The kept region of interest for the sample. `duration_sec` is the length of
/// the eventual output (trimmed length when the draft has a frame range).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EstimateWindow {
    pub start_sec: f64,
    pub duration_sec: f64,
}

/// Everything that can change the sampled result. `key` is an opaque identity
/// computed by the caller; results are only offered back for the same key.
#[derive(Clone, Debug)]
pub struct EstimateRequest {
    pub key: String,
    pub ffmpeg: String,
    pub source: String,
    pub backend_key: String,
    pub template_id: String,
    pub quality: Quality,
    pub resolution: Resolution,
    /// `None` samples the whole source; `Some` samples inside a trimmed output.
    pub window: Option<EstimateWindow>,
}

/// A finished real-sample estimate.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleEstimate {
    pub key: String,
    /// Measured size of the encoded sample including its soundtrack and mux.
    pub sample_bytes: u64,
    /// How many seconds the sample actually covered.
    pub sample_secs: f64,
    /// Output duration the sample was projected to.
    pub output_secs: f64,
    /// Projected size of the first draft file at the current quality tier.
    pub estimated_bytes: u64,
    /// Suggested editable cap in whole MiB: the projected size rounded up, at
    /// least 1 MiB. Editing the field replaces this suggestion with a real cap.
    pub estimated_mib: u32,
}

/// What the sidebar should display for the current draft request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstimateStatus {
    /// A real sample result is ready for this exact request.
    Ready { estimated_mib: u32 },
    /// Debouncing or encoding the short sample right now.
    Sampling,
    /// The trial encoder could not produce a sample (fallback hint only).
    Unavailable,
    /// Nothing can be sampled yet (no file/backend).
    Idle,
}

/// Pure projection from a measured sample to the full output. Clamped to the
/// u32 range the sidebar uses. Returns None for nonsensical measurements.
pub fn project_sample(sample_bytes: u64, sample_secs: f64, output_secs: f64) -> Option<(u64, u32)> {
    if sample_bytes == 0 || !sample_secs.is_finite() || sample_secs <= 0.0 || !output_secs.is_finite() || output_secs <= 0.0 {
        return None;
    }
    let projected = (sample_bytes as f64 * (output_secs / sample_secs)).ceil();
    if !projected.is_finite() || projected <= 0.0 {
        return None;
    }
    let bytes = projected.min(u64::MAX as f64) as u64;
    let mib_f = (bytes as f64 / (1024.0 * 1024.0)).ceil();
    let mib = mib_f.clamp(1.0, u32::MAX as f64) as u32;
    Some((bytes, mib))
}

/// Decide where to sample and how long the projected output is. For a trimmed
/// draft the output length is exactly the kept interval; otherwise it is the
/// probed source duration. The sample never runs past the kept region.
pub fn plan_sample(source_duration: Option<f64>, window: Option<EstimateWindow>) -> Result<(f64, f64, f64), String> {
    let (region_start, output_duration) = match window {
        Some(w) => (w.start_sec, w.duration_sec),
        None => (0.0, source_duration.unwrap_or(0.0)),
    };
    if !output_duration.is_finite() || output_duration <= 0.0 || !region_start.is_finite() || region_start < 0.0 {
        return Err("source duration is unknown or not positive".into());
    }
    let sample_secs = output_duration.min(SAMPLE_SECS);
    // Never seek past the kept interval; for clips shorter than the sample
    // length the whole clip is the sample.
    let slack = (output_duration - sample_secs).max(0.0);
    let start = region_start + slack * SAMPLE_START_FRACTION;
    if !start.is_finite() || start < 0.0 || sample_secs < 0.02 {
        return Err("source is too short to sample".into());
    }
    Ok((start, sample_secs, output_duration))
}

/// Video + audio sample command. Encoder arguments come from the same builders
/// the real quality-tier encode uses; nothing target-specific is involved.
pub fn sample_command(
    req: &EstimateRequest,
    output_path: &Path,
    start_sec: f64,
    sample_secs: f64,
) -> Result<Vec<String>, String> {
    sample_command_for_source(req, output_path, start_sec, sample_secs, None)
}

/// Same trial encode, optionally through the automatic HDR→SDR chain that the
/// real worker will apply to this source. `tone_map` is `None` for ordinary
/// SDR and for callers that only inspect the argument construction.
fn sample_command_for_source(
    req: &EstimateRequest,
    output_path: &Path,
    start_sec: f64,
    sample_secs: f64,
    tone_map: Option<&str>,
) -> Result<Vec<String>, String> {
    let backend = backend_by_key(&req.backend_key).ok_or_else(|| format!("unknown encoder backend {}", req.backend_key))?;
    let template = template_by_id(&req.template_id).ok_or_else(|| format!("unknown output template {}", req.template_id))?;
    if backend.video != template.video {
        return Err("encoder does not produce the template's video codec".into());
    }
    let mut args: Vec<String> = vec![
        req.ffmpeg.clone(),
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostats".into(),
        "-y".into(),
        "-ss".into(),
        format!("{start_sec:.3}"),
        "-i".into(),
        req.source.clone(),
        "-t".into(),
        format!("{sample_secs:.3}"),
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "0:a:0?".into(),
        "-sn".into(),
        "-dn".into(),
    ];
    args.extend(build_video_args_for(backend.key, req.quality, crate::formats::ProResProfile::DEFAULT, req.resolution));
    let audio_args = audio_encode_args_for(template.audio, req.quality);
    if let Some(codec_pos) = audio_args.iter().position(|a| a == "-c:a") {
        if let Some(codec) = audio_args.get(codec_pos + 1) {
            args.push("-c:a".into());
            args.push(codec.clone());
            if let Some(rate_pos) = audio_args.iter().position(|a| a == "-b:a") {
                if let Some(rate) = audio_args.get(rate_pos + 1) {
                    args.push("-b:a".into());
                    args.push(rate.clone());
                }
            }
        }
    } else if matches!(template.audio, AudioCodec::PcmS24le) {
        args.push("-c:a".into());
        args.push(template.audio.encoder().into());
    }
    if let Some(chain) = tone_map {
        // The grey suggested size must describe the mapped SDR picture the
        // worker will really encode, not an unconverted HDR source.
        args = with_frame_filters_and_tone_map(&args, None, None, Some(chain));
        args.extend(hdr2sdr::sdr_output_tag_args());
    }
    args.push(output_path.to_string_lossy().into_owned());
    Ok(args)
}

struct CancelState {
    canceled: bool,
    child: Option<Child>,
}

/// Per-job cancellation handle. Killing the trial encoder is deliberate:
/// it only ever writes a private temporary sample, never a deliverable.
pub struct JobCancel {
    state: Mutex<CancelState>,
}

impl JobCancel {
    /// A fresh, uncanceled job handle. Usually owned by `SampleEstimator`;
    /// public so acceptance tests can drive the real trial encoder directly.
    pub fn new() -> Self {
        Self { state: Mutex::new(CancelState { canceled: false, child: None }) }
    }

    pub fn cancel(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.canceled = true;
        if let Some(mut child) = st.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn is_canceled(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).canceled
    }
}

fn run_cancelable(mut cmd: Command, cancel: &JobCancel) -> Result<std::process::ExitStatus, String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let stderr_pipe = child.stderr.take();
    let err_thread = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    });
    {
        let mut st = cancel.state.lock().unwrap_or_else(|e| e.into_inner());
        if st.canceled {
            drop(st);
            let _ = child.kill();
            let _ = child.wait();
            let _ = err_thread.join();
            return Err("canceled".into());
        }
        st.child = Some(child);
    }
    let status = loop {
        {
            let mut st = cancel.state.lock().unwrap_or_else(|e| e.into_inner());
            if st.canceled {
                if let Some(mut c) = st.child.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                drop(st);
                let _ = err_thread.join();
                return Err("canceled".into());
            }
            let Some(child) = st.child.as_mut() else {
                drop(st);
                let _ = err_thread.join();
                return Err("canceled".into());
            };
            match child.try_wait() {
                Ok(Some(status)) => {
                    st.child.take();
                    break status;
                }
                Ok(None) => {}
                Err(e) => {
                    st.child.take();
                    drop(st);
                    let _ = err_thread.join();
                    return Err(e.to_string());
                }
            }
        }
        std::thread::sleep(Duration::from_millis(12));
    };
    let stderr = err_thread.join().unwrap_or_default();
    if status.success() {
        Ok(status)
    } else {
        let tail: String = stderr.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
        Err(format!("sample encoder exited with {:?}: {}", status.code(), tail.trim()))
    }
}

fn temp_output_path(extension: &str) -> PathBuf {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("anque-estimate-{}-{n}{}", std::process::id(), extension))
}

/// Blocking real-sample estimate. Public so acceptance tests can call the same
/// code the background manager runs. `cancel` may be used to abort the trial.
pub fn estimate_sample(req: &EstimateRequest, cancel: &JobCancel) -> Result<SampleEstimate, String> {
    let template = template_by_id(&req.template_id).ok_or_else(|| format!("unknown output template {}", req.template_id))?;
    let info = probe_media(&req.ffmpeg, &req.source).ok_or_else(|| "could not read source metadata for sampling".to_string())?;
    if cancel.is_canceled() {
        return Err("canceled".into());
    }
    let (start, sample_secs, output_secs) = plan_sample(info.duration, req.window)?;
    // Automatic colour policy applies to estimates too. A short HDR sample is
    // decoded and mapped on the estimator's own background thread; any HDR
    // the converter cannot safely map simply makes the real estimate
    // unavailable, leaving the clearly-labelled coarse fallback in the UI.
    let color = probe_video_color(&req.ffmpeg, &req.source).unwrap_or_default();
    let tone_map = match hdr2sdr::treatment(&color) {
        HdrTreatment::PassThrough => None,
        HdrTreatment::ToneMap(source) => Some(hdr2sdr::tone_map_filter(source, &color)),
        HdrTreatment::Unsupported(_) => return Err("source HDR variant cannot be converted automatically".into()),
    };
    let output = temp_output_path(template.extension());
    let args = sample_command_for_source(req, &output, start, sample_secs, tone_map.as_deref())?;
    let mut cmd = command_with_no_window(&args[0]);
    cmd.args(&args[1..]);
    let result = run_cancelable(cmd, cancel);
    let measured = fs::metadata(&output).map(|m| m.len()).ok();
    let _ = fs::remove_file(&output);
    let status = result?;
    if !status.success() {
        return Err(format!("sample encoder exited with {:?}", status.code()));
    }
    let sample_bytes = measured.filter(|b| *b > 0).ok_or_else(|| "sample encoder produced no measurable output".to_string())?;
    let (estimated_bytes, estimated_mib) =
        project_sample(sample_bytes, sample_secs, output_secs).ok_or_else(|| "sample measurement could not be projected".to_string())?;
    Ok(SampleEstimate { key: req.key.clone(), sample_bytes, sample_secs, output_secs, estimated_bytes, estimated_mib })
}

struct JobDone {
    id: u64,
    key: String,
    result: Result<SampleEstimate, String>,
}

/// Owns the single trial-encoder slot and the latest finished result. Never
/// runs more than one sample at a time, and cancels a stale one immediately
/// when the draft recipe changes or the app starts real work.
pub struct SampleEstimator {
    tx: Sender<JobDone>,
    rx: Receiver<JobDone>,
    next_id: u64,
    desired: Option<EstimateRequest>,
    pending_since: Option<Instant>,
    active: Option<(u64, Arc<JobCancel>)>,
    latest: Option<SampleEstimate>,
    failed_key: Option<String>,
}

impl SampleEstimator {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx, next_id: 1, desired: None, pending_since: None, active: None, latest: None, failed_key: None }
    }

    fn cancel_active(&mut self) {
        if let Some((_, cancel)) = self.active.take() {
            cancel.cancel();
        }
    }

    /// Feed the current desired recipe (None while busy/unsupported/target
    /// mode) and poll finished jobs. Cheap enough to call every UI frame.
    pub fn update(&mut self, desired: Option<EstimateRequest>, now: Instant) {
        loop {
            match self.rx.try_recv() {
                Ok(done) => {
                    let is_current = self.active.as_ref().map(|(id, _)| *id == done.id).unwrap_or(false);
                    if !is_current {
                        continue; // stale result from a canceled/obsolete recipe
                    }
                    self.active = None;
                    match done.result {
                        Ok(est) => {
                            self.failed_key = None;
                            self.latest = Some(est);
                        }
                        Err(err) if err == "canceled" => {}
                        Err(_) => {
                            self.failed_key = Some(done.key);
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.active = None;
                    break;
                }
            }
        }
        let new_key = desired.as_ref().map(|d| d.key.as_str());
        let old_key = self.desired.as_ref().map(|d| d.key.as_str());
        if new_key != old_key {
            self.cancel_active();
            self.failed_key = None;
            self.desired = desired;
            self.pending_since = if self.desired.is_some() { Some(now) } else { None };
        }
        let Some(req) = self.desired.as_ref() else { return };
        if self.latest.as_ref().map(|e| e.key == req.key).unwrap_or(false) {
            self.pending_since = None;
            return;
        }
        if self.active.is_some() {
            return;
        }
        let due = self.pending_since.map(|at| now.duration_since(at) >= DEBOUNCE).unwrap_or(false);
        if !due {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let req = req.clone();
        let key = req.key.clone();
        let tx = self.tx.clone();
        let cancel = Arc::new(JobCancel::new());
        self.active = Some((id, cancel.clone()));
        self.pending_since = None;
        std::thread::spawn(move || {
            let result = estimate_sample(&req, &cancel);
            let _ = tx.send(JobDone { id, key, result });
        });
    }

    /// Cancel any running trial immediately; used before the app exits or a
    /// real batch takes ownership of encoding resources.
    pub fn cancel(&mut self) {
        self.cancel_active();
        self.pending_since = None;
    }

    /// Whether a debounce timer or trial encoder still needs UI wake-ups.
    pub fn is_busy(&self) -> bool {
        self.active.is_some()
            || self
                .desired
                .as_ref()
                .map(|d| self.pending_since.is_some() && !self.latest.as_ref().map(|e| e.key == d.key).unwrap_or(false))
                .unwrap_or(false)
    }

    pub fn latest(&self) -> Option<&SampleEstimate> {
        self.latest.as_ref()
    }

    /// Status for one request key, so a stale result is never shown as if it
    /// described the recipe currently on screen.
    pub fn status_for(&self, key: &str) -> EstimateStatus {
        if let Some(e) = self.latest.as_ref().filter(|e| e.key == key) {
            return EstimateStatus::Ready { estimated_mib: e.estimated_mib };
        }
        if self.failed_key.as_deref() == Some(key) {
            return EstimateStatus::Unavailable;
        }
        if self.desired.as_ref().map(|d| d.key.as_str()) == Some(key) && (self.active.is_some() || self.pending_since.is_some()) {
            return EstimateStatus::Sampling;
        }
        EstimateStatus::Idle
    }
}

impl Default for SampleEstimator {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SampleEstimator {
    fn drop(&mut self) {
        self.cancel_active();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> EstimateRequest {
        EstimateRequest {
            key: "test-key".into(),
            ffmpeg: "ffmpeg.exe".into(),
            source: "C:/videos/source clip.mp4".into(),
            backend_key: "h264_cpu".into(),
            template_id: "h264-mp4".into(),
            quality: Quality::Medium,
            resolution: Resolution::Source,
            window: None,
        }
    }

    #[test]
    fn sample_plan_takes_a_short_slice_inside_the_full_or_trimmed_output() {
        // A 60 s source samples 1.5 s starting 25% into the slack.
        let (start, len, out) = plan_sample(Some(60.0), None).unwrap();
        assert!((len - SAMPLE_SECS).abs() < 1e-9);
        assert!((out - 60.0).abs() < 1e-9);
        assert!((start - (60.0 - SAMPLE_SECS) * 0.25).abs() < 1e-9);
        // Shorter than the sample window: the entire clip is the sample.
        let (start, len, out) = plan_sample(Some(0.8), None).unwrap();
        assert_eq!(start, 0.0);
        assert!((len - 0.8).abs() < 1e-9 && (out - 0.8).abs() < 1e-9);
        // Trimmed: stay strictly inside [trim start, trim end], project to the
        // trimmed duration, never to the whole source.
        let w = EstimateWindow { start_sec: 10.0, duration_sec: 4.0 };
        let (start, len, out) = plan_sample(Some(120.0), Some(w)).unwrap();
        assert!(start >= 10.0 && start + len <= 14.0 + 1e-9);
        assert!((len - SAMPLE_SECS).abs() < 1e-9);
        assert!((out - 4.0).abs() < 1e-9);
        // Unknown/zero duration is refused rather than guessed.
        assert!(plan_sample(None, None).is_err());
        assert!(plan_sample(Some(0.0), None).is_err());
        assert!(plan_sample(Some(f64::NAN), None).is_err());
        assert!(plan_sample(Some(5.0), Some(EstimateWindow { start_sec: 1.0, duration_sec: 0.0 })).is_err());
    }

    #[test]
    fn projection_extrapolates_measured_bytes_and_rounds_the_cap_up_to_whole_mib() {
        // 1.5 s sample of 300,000 bytes over a 60 s output → 12,000,000 bytes.
        let (bytes, mib) = project_sample(300_000, 1.5, 60.0).unwrap();
        assert_eq!(bytes, 12_000_000);
        assert_eq!(mib, 12);
        // Exactly on a MiB boundary stays there; one byte over rounds up.
        let (_, mib) = project_sample(1024 * 1024, 1.5, 1.5).unwrap();
        assert_eq!(mib, 1);
        let (_, mib) = project_sample(1024 * 1024 + 1, 1.5, 1.5).unwrap();
        assert_eq!(mib, 2);
        // Tiny outputs still get an editable positive integer.
        let (_, mib) = project_sample(100, 1.5, 1.5).unwrap();
        assert_eq!(mib, 1);
        assert!(project_sample(0, 1.5, 3.0).is_none());
        assert!(project_sample(100, 0.0, 3.0).is_none());
        assert!(project_sample(100, 1.5, 0.0).is_none());
    }

    #[test]
    fn sample_command_uses_real_quality_encoder_and_keeps_audio_in_the_measurement() {
        let req = request();
        let out = Path::new("C:/tmp/sample.mp4");
        let args = sample_command(&req, out, 12.5, 1.5).unwrap();
        let join = args.join(" ");
        let pair = |a: &str, b: &str| args.windows(2).any(|w| w[0] == a && w[1] == b);
        assert!(pair("-ss", "12.500") && pair("-t", "1.500"));
        assert!(pair("-i", "C:/videos/source clip.mp4"));
        assert!(pair("-map", "0:v:0") && pair("-map", "0:a:0?"));
        assert!(args.contains(&"-sn".to_string()) && args.contains(&"-dn".to_string()));
        // Exact same medium-tier CPU arguments as the real encoder.
        let real = build_video_args_for("h264_cpu", Quality::Medium, crate::formats::ProResProfile::DEFAULT, Resolution::Source);
        for needle in ["-c:v", "libx264", "-preset", "medium", "-crf", "23", "-g", "240"] {
            assert!(args.contains(&needle.to_string()), "missing {needle}: {join}");
        }
        for pair_args in real.windows(2) {
            assert!(args.windows(2).any(|w| w == pair_args), "real encoder pair {:?} missing from sample: {join}", pair_args);
        }
        assert!(pair("-c:a", "aac") && pair("-b:a", "128k"), "audio is encoded into the measured sample: {join}");
        assert_eq!(args.last().unwrap(), "C:/tmp/sample.mp4");
        assert!(!args.iter().any(|a| a == "-pass" || a == "-passlogfile" || a == "targetpass"), "estimation is not target mode: {join}");

        // Quality, codec family and WebM/Opus all follow the real builders.
        let mut hq = request();
        hq.quality = Quality::High;
        hq.template_id = "vp9-webm".into();
        hq.backend_key = "vp9_cpu".into();
        let args = sample_command(&hq, Path::new("C:/tmp/sample.webm"), 0.0, 1.5).unwrap();
        let join = args.join(" ");
        for needle in ["-c:v", "libvpx-vp9", "-crf", "24", "-c:a", "libopus", "-b:a", "192k"] {
            assert!(args.contains(&needle.to_string()), "missing {needle}: {join}");
        }
        // Mismatched backend/template is a caller bug, refused rather than sampling the wrong codec.
        let mut bad = request();
        bad.backend_key = "hevc_cpu".into();
        assert!(sample_command(&bad, out, 0.0, 1.0).is_err());
    }

    #[test]
    fn hdr_sampling_uses_the_same_automatic_tone_map_chain_and_marks_the_sample_sdr() {
        let req = request();
        let info = crate::ffmpeg::VideoColorInfo { content_light: Some("MaxCLL=4000, MaxFALL=1200".into()), ..Default::default() };
        let chain = crate::hdr2sdr::tone_map_filter(crate::hdr2sdr::HdrSource::Pq, &info);
        let args = sample_command_for_source(&req, Path::new("C:/tmp/sample.mp4"), 12.5, 1.5, Some(&chain)).unwrap();
        let join = args.join(" ");
        let pair = |a: &str, b: &str| args.windows(2).any(|w| w[0] == a && w[1] == b);
        assert!(pair("-vf", &chain), "sample must use the real automatic colour chain: {join}");
        assert!(pair("-color_trc", "bt709") && pair("-color_primaries", "bt709") && pair("-colorspace", "bt709"));
        assert!(args.iter().filter(|a| *a == "-vf").count() == 1, "one composed graph, not a duplicate -vf: {join}");
        // Ordinary SDR requests remain byte-for-byte the old command.
        let sdr = sample_command(&req, Path::new("C:/tmp/sample.mp4"), 12.5, 1.5).unwrap();
        assert!(!sdr.contains(&"-vf".to_string()) && !sdr.contains(&"-color_trc".to_string()));
    }

    #[test]
    fn estimator_cancels_superseded_work_and_never_reports_a_stale_result_for_a_new_key() {
        // Pure state-machine check with synthetic completions: no encoder is started
        // because the desired key only becomes eligible after the debounce; we
        // inject a finished result by hand to verify key matching and id checks.
        let mut est = SampleEstimator::new();
        let now = Instant::now();
        est.update(Some(request()), now);
        assert_eq!(est.status_for("test-key"), EstimateStatus::Sampling);
        assert!(est.is_busy());
        est.update(None, now + Duration::from_millis(10));
        assert!(!est.is_busy(), "clearing the request cancels pending sampling");
        assert_eq!(est.status_for("test-key"), EstimateStatus::Idle);
        est.latest = Some(SampleEstimate { key: "old".into(), sample_bytes: 1, sample_secs: 1.0, output_secs: 1.0, estimated_bytes: 1, estimated_mib: 1 });
        assert_eq!(est.status_for("test-key"), EstimateStatus::Idle, "a stale result is never offered for the current key");
        assert_eq!(est.status_for("old"), EstimateStatus::Ready { estimated_mib: 1 });
    }
}