// Included in app.rs: P0 state helpers, the focused 剪辑 window with its lazy
// libmpv preview, and the per-file subtitle panel. The visual vocabulary is
// the existing safelight/darkroom palette: neutral wells and chips, one amber
// primary action per surface, coral reserved for failure.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TrimDrag {
    Start,
    End,
    Playhead,
}

struct TrimDialog {
    item_id: ItemId,
    path: String,
    name: String,
    /// Metadata probe running on a helper thread; only opens header info.
    rx: Option<Receiver<Result<p0::ClipMeta, String>>>,
    meta: Option<p0::ClipMeta>,
    /// Existing attached range, restored when it still fits the source.
    restore: Option<p0::FrameRange>,
    /// The one live preview instance, created only after metadata arrives and
    /// dropped (after releasing its GL texture) when this window closes.
    engine: Option<PreviewEngine>,
    engine_error: Option<String>,
    meta_error: Option<String>,
    start_frame: u64,
    end_frame: u64,
    /// Playback/scrub position in seconds.
    playhead: f64,
    playing: bool,
    drag: Option<TrimDrag>,
    /// Set when a progress-bar scrub interrupts active playback: releasing
    /// the bar seeks to the chosen frame and continues playing from there.
    /// Boundary-handle drags still stop on release.
    resume_after_scrub: bool,
}

impl TrimDialog {
    fn start_sec(&self, meta: &p0::ClipMeta) -> f64 {
        meta.frame_start_sec(self.start_frame)
    }
    fn end_exclusive_sec(&self, meta: &p0::ClipMeta) -> f64 {
        meta.frame_start_sec(self.end_frame.saturating_add(1))
    }
    fn kept_frames(&self) -> u64 {
        self.end_frame.saturating_sub(self.start_frame).saturating_add(1)
    }
}

struct ExtractionDone {
    result: Result<(PathBuf, u64), String>,
}

struct SubtitleDialog {
    item_id: ItemId,
    path: String,
    name: String,
    /// All offered external files, including auto-discovered ones that are not
    /// currently selected.
    available: Vec<String>,
    /// Embedded stream listing runs on a helper thread (header read only).
    embedded_rx: Option<Receiver<Result<Vec<EmbeddedSubtitle>, String>>>,
    embedded: Option<Vec<EmbeddedSubtitle>>,
    embedded_error: Option<String>,
    error: Option<String>,
    /// Transient panel guidance for multi-file loading (for example: several
    /// candidates were added while burn-in can paint only one).
    hint: Option<String>,
    /// Staged copy of the per-file extras: the dialog is the only writer while
    /// open, and `self.extras` is touched only when the user presses Apply.
    /// Cancel / Esc / X simply drop this struct.
    subtitles: Vec<String>,
    removed_subtitles: Vec<usize>,
    burn_in: bool,
    subtitle_style: crate::subtitle_style::SubtitleStyle,
}

fn probe_clip_meta(ffmpeg: &str, path: &str) -> Result<p0::ClipMeta, String> {
    let mut cmd = crate::ffmpeg::command_with_no_window(ffmpeg);
    cmd.args(["-hide_banner", "-i", path]);
    let out = cmd.output().map_err(|e| format!("cannot inspect video: {e}"))?;
    let banner = String::from_utf8_lossy(&out.stderr);
    p0::parse_clip_meta(&banner).ok_or_else(|| "无法从该文件读取视频时长或帧率，不能打开剪辑。".to_string())
}

fn subtitle_badge(path: &str) -> String {
    let p = Path::new(path);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("SUB").to_ascii_uppercase();
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut found = None;
    let parts: Vec<&str> = stem.split('.').collect();
    for token in parts.iter().skip(1).rev() {
        let low = token.to_ascii_lowercase();
        let known = matches!(low.as_str(), "zh" | "chi" | "zho" | "cmn" | "chs" | "cht" | "zh-cn" | "zh-tw" | "en" | "eng" | "ja" | "jpn" | "ko" | "kor" | "und");
        if known {
            found = Some(subtitles::language_label(&low));
            break;
        }
    }
    found.unwrap_or(ext)
}

fn subtitle_summary(paths: &[String]) -> String {
    let mut labels: Vec<String> = Vec::new();
    for p in paths {
        let label = subtitle_badge(p);
        if !labels.contains(&label) {
            labels.push(label);
        }
    }
    if labels.len() > 2 {
        labels.truncate(2);
        labels.push(format!("+{}", paths.len().saturating_sub(2)));
    } else if paths.len() > labels.len() {
        labels.push(format!("+{}", paths.len() - labels.len()));
    }
    labels.join(" / ")
}

/// Move the displayed playhead without asking libmpv for pixels. Used for every
/// pointer-move while dragging: decoding a 4K frame on each intermediate
/// timestamp would queue seeks far faster than the decoder can service them.
fn trim_move_playhead(dlg: &mut TrimDialog, meta: &p0::ClipMeta, sec: f64) {
    dlg.playhead = sec.clamp(0.0, meta.duration_sec);
    dlg.playing = false;
}

/// Ask the preview for the chosen frame. Dragging calls this once on release;
/// button nudges and clicks may call it immediately for the one target frame.
fn trim_seek_preview(dlg: &TrimDialog) {
    if let Some(engine) = &dlg.engine {
        let _ = engine.pause();
        let _ = engine.seek_exact(dlg.playhead);
    }
}

fn trim_set_playhead(dlg: &mut TrimDialog, meta: &p0::ClipMeta, sec: f64) {
    dlg.resume_after_scrub = false;
    trim_move_playhead(dlg, meta, sec);
    trim_seek_preview(dlg);
}

/// A timeline gesture starts. Active playback freezes while the pointer owns
/// the playhead so frames cannot fight the drag. Only a plain playhead scrub
/// remembers to resume; dragging a trim boundary is a deliberate pause.
fn trim_begin_drag(dlg: &mut TrimDialog, kind: TrimDrag) {
    let was_playing = dlg.playing;
    if was_playing {
        if let Some(engine) = &dlg.engine {
            let _ = engine.pause();
        }
    }
    dlg.playing = false;
    dlg.resume_after_scrub = was_playing && kind == TrimDrag::Playhead;
    dlg.drag = Some(kind);
}

/// Commit the gesture's single exact seek on release. A scrub that started
/// during playback resumes from the clicked frame; a paused preview (or a
/// boundary drag) stays paused on the frame under the pointer.
fn trim_finish_drag(dlg: &mut TrimDialog) {
    dlg.drag = None;
    let resume = std::mem::take(&mut dlg.resume_after_scrub);
    dlg.playing = resume;
    if let Some(engine) = &dlg.engine {
        let _ = engine.pause();
        let _ = engine.seek_exact(dlg.playhead);
        if resume {
            let _ = engine.play();
        }
    }
}

fn trim_apply_drag(dlg: &mut TrimDialog, meta: &p0::ClipMeta, track: Rect, kind: TrimDrag, x: f32) {
    let n = meta.total_frames.max(1);
    let frac = ((x - track.left()) / track.width().max(1.0)).clamp(0.0, 1.0);
    let boundary = ((frac * n as f32).round() as u64).min(n);
    match kind {
        TrimDrag::Start => {
            let next = boundary.min(dlg.end_frame);
            dlg.start_frame = next;
            let sec = meta.frame_start_sec(next);
            trim_move_playhead(dlg, meta, sec);
        }
        TrimDrag::End => {
            let next = boundary.saturating_sub(1).max(dlg.start_frame).min(n - 1);
            dlg.end_frame = next;
            let sec = meta.frame_start_sec(next);
            trim_move_playhead(dlg, meta, sec);
        }
        TrimDrag::Playhead => {
            let frame = ((frac * n as f32).floor() as u64).min(n - 1);
            let sec = meta.frame_start_sec(frame);
            trim_move_playhead(dlg, meta, sec);
        }
    }
}

/// Dialog outer size (width, height) and the preview-well height inside it.
/// The trim surface is responsive: a maximized main window gives the picture
/// and timeline proportionally more room instead of staying at the old fixed
/// 860 px card. Bounds keep a usable minimum on small windows and avoid an
/// unbounded texture on very large displays.
fn trim_window_geometry(screen: Vec2) -> (f32, f32, f32) {
    const CHROME_H: f32 = 396.0;
    let safe_w = (screen.x - 24.0).max(360.0);
    let safe_h = (screen.y - 24.0).max(400.0);
    let win_w = (screen.x * 0.82).clamp(560.0, 2200.0).min(safe_w);
    let win_h = (screen.y - 64.0).clamp(500.0, 1400.0).min(safe_h);
    let preview_h = (win_h - CHROME_H).max(80.0);
    (win_w, win_h, preview_h)
}

/// Set the start or end frame to the exact playhead frame. `round()` avoids
/// a floating-point floor off-by-one when the playhead was set from
/// `meta.frame_start_sec(frame)`.
fn trim_set_boundary_from_playhead(dlg: &mut TrimDialog, meta: &p0::ClipMeta, end_handle: bool) {
    let frame = ((dlg.playhead * meta.fps).round() as u64).min(meta.total_frames.saturating_sub(1));
    if end_handle {
        dlg.end_frame = frame.max(dlg.start_frame);
    } else {
        dlg.start_frame = frame.min(dlg.end_frame);
    }
    trim_seek_preview(dlg);
}

fn trim_nudge(dlg: &mut TrimDialog, meta: &p0::ClipMeta, end_handle: bool, delta: i64) {
    let n = meta.total_frames.max(1);
    if end_handle {
        let next = (dlg.end_frame as i64 + delta).clamp(dlg.start_frame as i64, n as i64 - 1) as u64;
        if next != dlg.end_frame {
            dlg.end_frame = next;
            let sec = meta.frame_start_sec(next);
            trim_set_playhead(dlg, meta, sec);
        }
    } else {
        let next = (dlg.start_frame as i64 + delta).clamp(0, dlg.end_frame as i64) as u64;
        if next != dlg.start_frame {
            dlg.start_frame = next;
            let sec = meta.frame_start_sec(next);
            trim_set_playhead(dlg, meta, sec);
        }
    }
}

impl ConverterApp {
    // ------------------------------------------------------------ per-file state
    fn attach_discovered_subtitles(&mut self, id: ItemId, path: &str) {
        let found = subtitles::discover_external(path);
        if !found.is_empty() {
            self.extras.entry(id).or_default().subtitles = found;
        }
    }

    fn extras_forget_ids<'a>(&mut self, ids: impl Iterator<Item = &'a ItemId>) {
        for id in ids {
            self.extras.remove(id);
        }
    }

    /// Neutral row chips summarizing a pending/running file's locked extras.
    fn p0_row_chips(&self, id: ItemId) -> Vec<String> {
        let Some(ex) = self.extras.get(&id) else { return Vec::new() };
        let mut chips = Vec::new();
        // HDR colour adaptation is runtime feedback shown on the sealed task
        // card, never on an unsealed draft row.
        if let Some(t) = ex.trim {
            chips.push(tf(
                self.lang,
                "chip_trim",
                &[("start", &p0::format_timecode(t.start_sec)), ("end", &p0::format_timecode(t.end_sec))],
            ));
        }
        // Audio-only output has no picture or subtitle muxing; keep the
        // attachment for a later video batch but do not promise it on screen.
        if self.output_content != OutputContent::AudioOnly && ex.burn_in {
            if let Some(one) = ex.burn_subtitle() {
                chips.push(tf(self.lang, "chip_subtitles_burn", &[("detail", &subtitle_summary(&[one.to_string()]))]));
            }
        } else if self.output_content != OutputContent::AudioOnly && !ex.subtitles.is_empty() {
            chips.push(tf(self.lang, "chip_subtitles", &[("detail", &subtitle_summary(&ex.subtitles))]));
        }
        // Re-encoding omits every embedded track already; only remux carries
        // the rest, so only remux needs a visible reminder of what was removed.
        if self.remux_only && !ex.removed_subtitles.is_empty() {
            chips.push(tf(self.lang, "chip_remove_subtitles", &[("n", &ex.removed_subtitles.len().to_string())]));
        }
        chips
    }

    // ------------------------------------------------------------ opening panels
    fn open_trim_dialog(&mut self, id: ItemId) {
        if self.remux_only {
            self.set_notice(
                NoticeKind::Warn,
                self.t("remux_blocked_title").into(),
                self.t("remux_blocked_body").into(),
            );
            return;
        }
        if self.output_content == OutputContent::Separate && self.copy_video_stream {
            self.set_notice(
                NoticeKind::Warn,
                self.t("copy_video_blocked_title").into(),
                self.t("copy_video_blocked_body").into(),
            );
            return;
        }
        if self.trim_dialog.is_some() {
            return;
        }
        let Some((path, name)) = self.queue.iter().find(|f| f.id == id).map(|f| (f.path.clone(), f.name.clone())) else { return };
        if !Path::new(&path).is_file() {
            self.set_notice(NoticeKind::Warn, self.t("trim_missing_title").into(), tf(self.lang, "trim_missing_body", &[("name", &name)]));
            return;
        }
        self.subtitle_dialog = None;
        let ff = self.ffmpeg_cmd.clone();
        let probe_path = path.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(probe_clip_meta(&ff, &probe_path));
        });
        let restore = self.extras.get(&id).and_then(|e| e.trim);
        self.trim_dialog = Some(TrimDialog {
            item_id: id,
            path,
            name,
            rx: Some(rx),
            meta: None,
            restore,
            engine: None,
            engine_error: None,
            meta_error: None,
            start_frame: 0,
            end_frame: 0,
            playhead: 0.0,
            playing: false,
            drag: None,
            resume_after_scrub: false,
        });
    }

    fn open_subtitle_dialog(&mut self, id: ItemId) {
        if self.trim_dialog.is_some() {
            return;
        }
        if self.output_content == OutputContent::AudioOnly {
            self.set_notice(NoticeKind::Info, self.t("subs_audio_only_title").into(), self.t("subs_audio_only_body").into());
            return;
        }
        if self.subtitle_dialog.is_some() {
            return;
        }
        let Some((path, name)) = self.queue.iter().find(|f| f.id == id).map(|f| (f.path.clone(), f.name.clone())) else { return };
        if !Path::new(&path).is_file() {
            self.set_notice(NoticeKind::Warn, self.t("trim_missing_title").into(), tf(self.lang, "trim_missing_body", &[("name", &name)]));
            return;
        }
        // First visit: same-stem SRT/ASS/SSA/VTT files are auto-discovered
        // into the dialog's staging area. An explicit empty selection is
        // remembered in `extras`, so cancelling never writes anything back.
        let ex = self.extras.get(&id).cloned().unwrap_or_default();
        let discovered = subtitles::discover_external(&path);
        let staged_subtitles = if self.extras.contains_key(&id) { ex.subtitles.clone() } else { discovered.clone() };
        let mut available = staged_subtitles.clone();
        for p in discovered {
            if !available.iter().any(|a| a.eq_ignore_ascii_case(&p)) {
                available.push(p);
            }
        }
        let ff = self.ffmpeg_cmd.clone();
        let list_path = path.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(subtitles::list_embedded(&ff, &list_path));
        });
        self.subtitle_dialog = Some(SubtitleDialog {
            item_id: id,
            path,
            name,
            available,
            embedded_rx: Some(rx),
            embedded: None,
            embedded_error: None,
            error: None,
            hint: None,
            subtitles: staged_subtitles,
            removed_subtitles: ex.removed_subtitles,
            burn_in: ex.burn_in,
            subtitle_style: ex.subtitle_style,
        });
    }

    // ------------------------------------------------------------ batch-level setters
    fn has_draft_trim(&self) -> bool {
        self.queue.iter().any(|f| self.extras.get(&f.id).and_then(|e| e.trim).is_some())
    }

    fn has_draft_burn(&self) -> bool {
        self.queue.iter().any(|f| self.extras.get(&f.id).map(|e| e.burn_in && !e.subtitles.is_empty()).unwrap_or(false))
    }

    /// Whether the current draft kind/params can use target-size compression:
    /// only lossy video re-encoding of the single main picture (Convert or
    /// Video only). Remux, audio extraction, ProRes and Separate are excluded.
    fn target_size_supported_now(&self) -> bool {
        matches!(self.output_content, OutputContent::FullVideo | OutputContent::VideoOnly)
            && !self.remux_only
            && matches!(self.template.video, VideoCodec::H264 | VideoCodec::Hevc | VideoCodec::Av1 | VideoCodec::Vp9)
    }

    /// Leave target-size mode and fall back to the remembered quality tier.
    fn clear_target_size_mode(&mut self) -> bool {
        let was_active = self.target_size_mb.take().is_some();
        self.target_size_text.clear();
        was_active
    }

    /// Fast fallback shown only while the real sample is pending or when a
    /// trial encode is unavailable (missing backend, unreadable media, encoder
    /// refused the sample). It is a rough heuristic from the first draft
    /// file's byte size, codec and quality tier — never presented as a
    /// measured result. Ready samples come from `estimator.latest()`.
    fn target_size_estimate_mb(&self) -> Option<u32> {
        let first = self.queue.first()?;
        let bytes = std::fs::metadata(&first.path).ok()?.len();
        if bytes == 0 {
            return None;
        }
        let quality_factor = match self.quality {
            Quality::High => 0.72,
            Quality::Medium => 0.50,
            Quality::Low => 0.32,
        };
        let codec_factor = match self.template.video {
            VideoCodec::Av1 => 0.80,
            VideoCodec::Hevc => 0.88,
            VideoCodec::Vp9 => 0.80,
            _ => 1.0,
        };
        let mb = (bytes as f64 / (1024.0 * 1024.0) * quality_factor * codec_factor).round();
        Some(mb.clamp(1.0, u32::MAX as f64) as u32)
    }

    fn set_output_content(&mut self, next: OutputContent) {
        if self.output_content == next {
            return;
        }
        // Hard-subtitle burn-in paints pixels during a video re-encode.
        // Audio-only produces no picture at all, so refuse the switch until
        // the draft is returned to soft subtitle embedding.
        if next == OutputContent::AudioOnly && self.has_draft_burn() {
            self.set_notice(
                NoticeKind::Warn,
                self.t("subs_burn_blocked_title").into(),
                self.t("audio_only_blocked_burn_body").into(),
            );
            return;
        }
        self.output_content = next;
        // Target-size compression only exists for full-video / video-only
        // re-encoding of the main picture.
        if !matches!(next, OutputContent::FullVideo | OutputContent::VideoOnly) && self.clear_target_size_mode() {
            self.log_normal(tr(self.lang, "log_target_size_cleared"));
        }
        // Remux-only is defined exclusively for whole full-video files.
        if next != OutputContent::FullVideo {
            self.remux_only = false;
        }
        // Same rule whether Separate was chosen from the task picker or from
        // this in-sidebar Output content segmented control: an existing trim
        // range or burned subtitle needs the encoder path, so the incompatible
        // fast-copy default turns off explicitly (with a notice) instead of
        // carrying into a snapshot that could only fail preflight.
        if next == OutputContent::Separate && self.copy_video_stream && (self.has_draft_trim() || self.has_draft_burn()) {
            self.copy_video_stream = false;
            let body = if self.has_draft_trim() { self.t("copy_video_auto_off_trim") } else { self.t("copy_video_auto_off_burn") };
            self.set_notice(NoticeKind::Warn, self.t("copy_video_blocked_title").into(), body.into());
        }
        self.preview_dirty = true;
        let line = tf(self.lang, "log_output_content_switched", &[("label", tr(self.lang, output_content_label_key(next)))]);
        self.log(line, LogTone::Accent);
    }

    fn set_audio_format(&mut self, next: AudioFormat) {
        if self.audio_format == next {
            return;
        }
        self.audio_format = next;
        self.log_normal(tf(self.lang, "log_audio_format_switched", &[("label", next.display())]));
    }

    fn set_remux_only(&mut self, enabled: bool) {
        if self.remux_only == enabled {
            return;
        }
        if enabled {
            if self.has_draft_trim() {
                self.set_notice(NoticeKind::Warn, self.t("remux_blocked_title").into(), self.t("remux_blocked_body").into());
                return;
            }
            if self.has_draft_burn() {
                self.set_notice(NoticeKind::Warn, self.t("remux_blocked_title").into(), self.t("remux_blocked_burn_body").into());
                return;
            }
            // Only whole full-video files can be remuxed. Choosing it is an
            // explicit switch back to that content mode; loudness is turned
            // off because loudnorm requires an audio re-encode.
            self.output_content = OutputContent::FullVideo;
            self.loudness = false;
            self.remux_only = true;
            if self.clear_target_size_mode() {
                self.log_normal(tr(self.lang, "log_target_size_cleared"));
            }
            self.log(tf(self.lang, "log_remux_on", &[]), LogTone::Accent);
        } else {
            self.remux_only = false;
            self.log_normal(tf(self.lang, "log_remux_off", &[]));
        }
        self.preview_dirty = true;
    }

    /// Separate's fast picture path. Turning it off only changes how video is
    /// produced; the audio format, loudness choice and standalone soundtrack
    /// are untouched. It is snapshotted with the task like every other recipe
    /// choice, and running tasks keep the value they were latched with.
    fn set_copy_video_stream(&mut self, enabled: bool) {
        if self.output_content != OutputContent::Separate || self.copy_video_stream == enabled {
            return;
        }
        if enabled && self.has_draft_trim() {
            self.set_notice(
                NoticeKind::Warn,
                self.t("copy_video_blocked_title").into(),
                self.t("copy_video_blocked_body").into(),
            );
            return;
        }
        if enabled && self.has_draft_burn() {
            self.set_notice(
                NoticeKind::Warn,
                self.t("copy_video_blocked_title").into(),
                self.t("copy_video_blocked_burn_body").into(),
            );
            return;
        }
        self.copy_video_stream = enabled;
        let key = if enabled { "log_copy_video_on" } else { "log_copy_video_off" };
        let line = tr(self.lang, key).to_string();
        self.log(line, if enabled { LogTone::Accent } else { LogTone::Normal });
        self.preview_dirty = true;
    }

    fn set_loudness(&mut self, enabled: bool) {
        if enabled && self.remux_only {
            return;
        }
        if self.loudness == enabled {
            return;
        }
        self.loudness = enabled;
        let line = tf(self.lang, if enabled { "log_loudness_on" } else { "log_loudness_off" }, &[("filter", p0::LOUDNORM_FILTER)]);
        self.log(line, if enabled { LogTone::Accent } else { LogTone::Normal });
    }

    // ------------------------------------------------------------ extraction worker
    fn poll_extraction(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.extraction_rx else { return };
        let outcome = match rx.try_recv() {
            Ok(done) => Some(done),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(ExtractionDone { result: Err("subtitle extraction stopped unexpectedly".into()) }),
        };
        let Some(done) = outcome else { return };
        self.extraction_rx = None;
        self.extracting_label = None;
        match done.result {
            Ok((path, size)) => {
                let shown = path.to_string_lossy().into_owned();
                let line = tf(self.lang, "log_subtitle_extracted", &[("path", &shown), ("size", &progress::format_size(size))]);
                self.log(line, LogTone::Good);
                self.set_status(tf(self.lang, "status_subtitle_extracted", &[("name", &shown)]));
                let body = tf(self.lang, "sub_extracted_body", &[("path", &shown), ("size", &progress::format_size(size))]);
                self.set_notice(NoticeKind::Info, self.t("sub_extracted_title").into(), body);
            }
            Err(err) => {
                self.log(tf(self.lang, "log_subtitle_extract_failed", &[("detail", &err)]), LogTone::Bad);
                self.set_notice(NoticeKind::Error, self.t("sub_extract_failed_title").into(), err);
            }
        }
        ctx.request_repaint();
    }

    fn start_subtitle_extraction(&mut self, source: String, stream: EmbeddedSubtitle, ctx: &egui::Context) {
        if self.extraction_rx.is_some() {
            return;
        }
        // The dialog is temporarily taken out of `self` while it is being
        // drawn, so its source path is passed in explicitly. Reading
        // `self.subtitle_dialog` here would always be None and silently drop
        // the extraction request.
        let ff = self.ffmpeg_cmd.clone();
        let output_dir = PathBuf::from(clean_path(&settings::resolve_output_dir(&self.output_text)));
        let label = stream.display_label();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = subtitles::extract_blocking(&ff, &source, &stream, &output_dir);
            let _ = tx.send(ExtractionDone { result });
        });
        self.extraction_rx = Some(rx);
        self.extracting_label = Some(label.clone());
        self.log(tf(self.lang, "log_subtitle_extracting", &[("label", &label)]), LogTone::Normal);
        ctx.request_repaint();
    }

    // ------------------------------------------------------------ drawing entry
    fn draw_p0_dialogs(&mut self, ui: &mut Ui, ctx: &egui::Context, gl: Option<&eframe::glow::Context>) {
        if self.trim_dialog.is_some() {
            self.draw_trim_dialog(ui, ctx, gl);
        } else if self.subtitle_dialog.is_some() {
            self.draw_subtitle_dialog(ui, ctx);
        }
    }

    fn draw_trim_timeline_frame(&self, ui: &mut Ui, ctx: &egui::Context, dlg: &mut TrimDialog, meta: &p0::ClipMeta, p: &Palette, inner_w: f32) {
        let (area, _) = ui.allocate_exact_size(vec2(inner_w, 78.0), Sense::hover());
        let track = Rect::from_min_size(pos2(area.left() + 9.0, area.top() + 8.0), vec2(inner_w - 18.0, 36.0));
        let painter = ui.painter().clone();
        let resp = ui.interact(area, Id::new("p0_trim_timeline"), Sense::click_and_drag());
        let n = meta.total_frames.max(1);
        let slider_enabled = ui.is_enabled();
        let fps = if meta.fps.is_finite() && meta.fps > 0.0 { meta.fps } else { 1.0 };
        a11y::slider(
            &resp,
            slider_enabled,
            dlg.playhead,
            0.0,
            meta.duration_sec.max(0.0).max(1e-9),
            1.0 / fps,
            tr(self.lang, "a11y_trim_playhead"),
        );
        if slider_enabled {
            // UIA RangeValue.SetValue and Left/Right arrows both land in the
            // same playhead command the pointer scrub uses.
            let requested = a11y::numeric_set_value(ui, resp.id);
            let (left, right) = ui.input(|i| (i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight)));
            if let Some(sec) = requested {
                trim_set_playhead(dlg, meta, sec);
                ctx.request_repaint();
            } else if resp.has_focus() && (left || right) {
                let cur = ((dlg.playhead * fps).round() as i64).clamp(0, meta.total_frames.saturating_sub(1) as i64);
                let next = (cur + if right { 1 } else { -1 }).clamp(0, meta.total_frames.saturating_sub(1) as i64) as u64;
                trim_set_playhead(dlg, meta, meta.frame_start_sec(next));
                ctx.request_repaint();
            }
        }
        let x_of = |boundary: u64| track.left() + track.width() * (boundary as f32 / n as f32);

        // Drag state is owned by the dialog so leaving the track mid-drag
        // still clamps to the nearest edge until the button is released.
        let (pressed, down, pointer) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.interact_pos()));
        if resp.hovered() && pressed {
            if let Some(pos) = pointer {
                let xs = x_of(dlg.start_frame);
                let xe = x_of(dlg.end_frame + 1);
                let ds = (pos.x - xs).abs();
                let de = (pos.x - xe).abs();
                let kind = if ds <= 11.0 && ds <= de {
                    TrimDrag::Start
                } else if de <= 11.0 {
                    TrimDrag::End
                } else {
                    TrimDrag::Playhead
                };
                // Freeze active playback while the pointer moves, but do not
                // decode intermediates. The handle and readouts update from
                // pure frame arithmetic; libmpv gets one exact seek on release
                // and resumes automatically if this was a playhead scrub that
                // interrupted playing preview.
                trim_begin_drag(dlg, kind);
                trim_apply_drag(dlg, meta, track, kind, pos.x);
                ctx.request_repaint();
            }
        } else if let Some(kind) = dlg.drag {
            if down {
                if let Some(pos) = pointer {
                    trim_apply_drag(dlg, meta, track, kind, pos.x);
                    ctx.request_repaint();
                }
            } else {
                // Lazy decode: only the resting frame after release is fetched.
                // If playback was active when the progress bar was pressed,
                // resume from the clicked frame instead of leaving it paused.
                trim_finish_drag(dlg);
                ctx.request_repaint();
            }
        }

        painter.rect_filled(track, CornerRadius::same(9), p.well);
        painter.rect_stroke(track, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
        for i in 0..=20u64 {
            let x = x_of((n * i + 10) / 20);
            let major = i % 5 == 0;
            painter.vline(x, egui::Rangef::new(track.top() + if major { 7.0 } else { 12.0 }, track.bottom() - if major { 7.0 } else { 12.0 }), Stroke::new(1.0, p.line));
        }
        let xs = x_of(dlg.start_frame);
        let xe = x_of(dlg.end_frame + 1);
        let kept = Rect::from_min_max(pos2(xs, track.top() + 1.0), pos2(xe.max(xs + 1.0), track.bottom() - 1.0));
        painter.rect_filled(kept, CornerRadius::same(4), p.accent_tint);
        painter.vline(xs, egui::Rangef::new(track.top() + 2.0, track.bottom() - 2.0), Stroke::new(1.5, p.accent_border));
        painter.vline(xe, egui::Rangef::new(track.top() + 2.0, track.bottom() - 2.0), Stroke::new(1.5, p.accent_border));

        // Five timecode labels below the track.
        let label_font = theme::font_mono(theme::scale::MICRO);
        for i in 0..=4u64 {
            let frac = i as f32 / 4.0;
            let x = track.left() + track.width() * frac;
            let sec = meta.duration_sec * frac as f64;
            let anchor = if i == 0 { Align2::LEFT_TOP } else if i == 4 { Align2::RIGHT_TOP } else { Align2::CENTER_TOP };
            painter.text(pos2(x, track.bottom() + 6.0), anchor, p0::format_timecode(sec), label_font.clone(), p.faint);
        }

        // Current playhead.
        let t = (dlg.playhead / meta.duration_sec.max(1e-9)).clamp(0.0, 1.0) as f32;
        let px = track.left() + track.width() * t;
        painter.line_segment([pos2(px, track.top() - 5.0), pos2(px, track.bottom() + 5.0)], Stroke::new(1.6, p.text));
        painter.circle_filled(pos2(px, track.top() - 5.0), 2.6, p.text);

        // Dual handles on the selection boundaries.
        for (x, hot) in [(xs, dlg.drag == Some(TrimDrag::Start)), (xe, dlg.drag == Some(TrimDrag::End))] {
            let grip = Rect::from_center_size(pos2(x, track.center().y), vec2(12.0, 44.0));
            painter.rect_filled(grip, CornerRadius::same(5), if hot { p.accent_hover } else { p.accent });
            painter.rect_stroke(grip, CornerRadius::same(5), Stroke::new(1.0, p.on_accent), StrokeKind::Inside);
            for dx in [-1.8f32, 1.8] {
                painter.vline(x + dx, egui::Rangef::new(grip.top() + 14.0, grip.bottom() - 14.0), Stroke::new(1.2, with_alpha(p.on_accent, 0.72)));
            }
        }
    }

    fn draw_trim_dialog(&mut self, ui: &mut Ui, ctx: &egui::Context, gl: Option<&eframe::glow::Context>) {
        let Some(mut dlg) = self.trim_dialog.take() else { return };
        let p = self.pal.clone();
        let lang = self.lang;
        let mut close = false;

        // Header probe result. No DLL is touched until metadata is in hand.
        let probe_event = dlg.rx.as_ref().map(|rx| rx.try_recv());
        match probe_event {
            Some(Ok(Ok(meta))) => {
                dlg.rx = None;
                if let Some(t) = dlg.restore {
                    let last = meta.total_frames.saturating_sub(1);
                    if t.start_frame <= t.end_frame && t.end_frame <= last {
                        dlg.start_frame = t.start_frame;
                        dlg.end_frame = t.end_frame;
                    } else {
                        dlg.start_frame = 0;
                        dlg.end_frame = last;
                    }
                } else {
                    dlg.start_frame = 0;
                    dlg.end_frame = meta.total_frames.saturating_sub(1);
                }
                dlg.playhead = meta.frame_start_sec(dlg.start_frame);
                dlg.meta = Some(meta);
            }
            Some(Ok(Err(err))) => {
                dlg.rx = None;
                dlg.meta_error = Some(err);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                dlg.rx = None;
                dlg.meta_error = Some("无法读取影片信息。".into());
            }
            _ => {}
        }

        if dlg.rx.is_none() && dlg.meta.is_some() && dlg.engine.is_none() && dlg.engine_error.is_none() {
            // Lazily load libmpv only now, on the UI thread with the glow
            // context current, and only because the 剪辑 window is open.
            match PreviewEngine::open(ctx, Some(Path::new(&dlg.path))) {
                Ok(engine) => {
                    let _ = engine.pause();
                    let _ = engine.seek_exact(dlg.playhead);
                    dlg.engine = Some(engine);
                }
                Err(err) => dlg.engine_error = Some(err),
            }
        }

        if dlg.playing {
            if let (Some(engine), Some(meta)) = (&dlg.engine, &dlg.meta) {
                let end_excl = dlg.end_exclusive_sec(meta);
                let start = dlg.start_sec(meta);
                if let Some(pos) = engine.time_pos() {
                    if pos >= end_excl - 0.0005 || engine.is_eof_reached() {
                        let _ = engine.pause();
                        dlg.playing = false;
                        dlg.playhead = start;
                        let _ = engine.seek_exact(start);
                    } else {
                        dlg.playhead = pos.clamp(start, (end_excl - 0.0005).max(start));
                    }
                }
            } else {
                dlg.playing = false;
            }
        }

        let win_shadow = ui.style().visuals.window_shadow;
        let (win_w, win_h, preview_h) = trim_window_geometry(ui.max_rect().size());
        let inner_w = win_w - 44.0;
        let frame = egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.line_strong))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(egui::Margin::same(22))
            .shadow(win_shadow);

        // A real modal: centered foreground layer plus an input-blocking
        // backdrop. The main surface underneath is also disabled that frame.
        egui::Modal::new(Id::new("p0_trim_window"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(if p.dark { 96 } else { 64 }))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.set_width(inner_w);
                ui.set_min_size(vec2(inner_w, win_h - 44.0));
                let painter = ui.painter().clone();

                // ------------------------------------------------------ header
                let (header, _) = ui.allocate_exact_size(vec2(inner_w, 38.0), Sense::hover());
                let title_font = theme::font_semibold(theme::scale::TITLE);
                let title = format!("{} · {}", tr(lang, "trim_title"), dlg.name);
                let title = self.elide(&painter, &title, &title_font, (header.width() - 44.0).max(80.0));
                painter.text(pos2(header.left(), header.center().y), Align2::LEFT_CENTER, title, title_font, p.text);
                let close_rect = Rect::from_center_size(pos2(header.right() - 12.0, header.center().y), Vec2::splat(30.0));
                let cr = ui.interact(close_rect, Id::new("p0_trim_close"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                a11y::button(&cr, ui.is_enabled(), tr(lang, "trim_cancel"));
                if cr.hovered() {
                    painter.circle_filled(close_rect.center(), 13.0, p.raised);
                }
                icons::close(&painter, Rect::from_center_size(close_rect.center(), Vec2::splat(12.0)), if cr.hovered() { p.text } else { p.muted }, 1.5);
                if cr.clicked() {
                    close = true;
                }
                ui.add_space(10.0);

                // ------------------------------------------------------ preview
                let (well, _) = ui.allocate_exact_size(vec2(inner_w, preview_h), Sense::hover());
                painter.rect_filled(well, CornerRadius::same(12), p.well);
                painter.rect_stroke(well, CornerRadius::same(12), Stroke::new(1.0, p.line), StrokeKind::Inside);
                if let Some(meta) = dlg.meta {
                    let aspect = (meta.width.max(1) as f32) / (meta.height.max(1) as f32);
                    let mut vw = well.width();
                    let mut vh = vw / aspect;
                    if vh > well.height() {
                        vh = well.height();
                        vw = vh * aspect;
                    }
                    let video_rect = Rect::from_center_size(well.center(), vec2(vw, vh));
                    if let Some(engine) = &dlg.engine {
                        engine.paint(ui, video_rect);
                    } else {
                        let msg = dlg
                            .engine_error
                            .clone()
                            .unwrap_or_else(|| tr(lang, "preview_starting").to_string());
                        let color = if dlg.engine_error.is_some() { p.danger } else { p.muted };
                        let galley = theme::layout_wrapped(&painter, msg, theme::font(theme::scale::BODY), color, well.width() - 64.0, theme::scale::LINE_BODY);
                        let pos = well.center() - galley.size() / 2.0;
                        painter.galley(pos, galley, color);
                    }
                } else {
                    let (msg, color) = match &dlg.meta_error {
                        Some(err) => (err.clone(), p.danger),
                        None => (tr(lang, "preview_probing").to_string(), p.muted),
                    };
                    let galley = theme::layout_wrapped(&painter, msg, theme::font(theme::scale::BODY), color, well.width() - 64.0, theme::scale::LINE_BODY);
                    let pos = well.center() - galley.size() / 2.0;
                    painter.galley(pos, galley, color);
                }
                ui.add_space(10.0);

                if let Some(meta) = dlg.meta {
                    // ---------------------------------------------- transport
                    let (row, _) = ui.allocate_exact_size(vec2(inner_w, 34.0), Sense::hover());
                    let play_rect = Rect::from_min_size(row.min, vec2(108.0, 34.0));
                    let can_play = dlg.engine.is_some();
                    let label = if dlg.playing { tr(lang, "trim_pause") } else { tr(lang, "trim_play") };
                    let icon = if dlg.playing { Icon::Pause } else { Icon::Play };
                    if self.button(ui, play_rect, Id::new("p0_trim_play"), label, Some(icon), BtnKind::Secondary, can_play, theme::font(theme::scale::BODY), 10).1 && can_play {
                        if let Some(engine) = &dlg.engine {
                            if dlg.playing {
                                if let Some(pos) = engine.time_pos() {
                                    dlg.playhead = pos.clamp(dlg.start_sec(&meta), dlg.end_exclusive_sec(&meta));
                                }
                                let _ = engine.pause();
                                dlg.playing = false;
                            } else {
                                let start = dlg.start_sec(&meta);
                                let end_excl = dlg.end_exclusive_sec(&meta);
                                if dlg.playhead < start - 1e-4 || dlg.playhead >= end_excl - 1e-4 || engine.is_eof_reached() {
                                    dlg.playhead = start;
                                    let _ = engine.seek_exact(start);
                                }
                                let _ = engine.play();
                                dlg.playing = true;
                            }
                        }
                    }
                    let tc_font = theme::font_mono(theme::scale::BODY);
                    let cur_tc = p0::format_timecode(dlg.playhead);
                    let cur_frame = ((dlg.playhead * meta.fps).floor() as u64).min(meta.total_frames.saturating_sub(1)) + 1;
                    let tr_cur = painter.text(pos2(play_rect.right() + 14.0, row.center().y), Align2::LEFT_CENTER, cur_tc, tc_font, if dlg.playing { p.accent_text } else { p.text });
                    painter.text(
                        pos2(tr_cur.right() + 12.0, row.center().y),
                        Align2::LEFT_CENTER,
                        tf(lang, "trim_current_frame", &[("frame", &cur_frame.to_string())]),
                        theme::font(theme::scale::CAPTION),
                        p.muted,
                    );
                    let summary = tf(
                        lang,
                        "trim_summary",
                        &[
                            ("start", &p0::format_timecode(dlg.start_sec(&meta))),
                            ("end", &p0::format_timecode(meta.frame_start_sec(dlg.end_frame))),
                            ("count", &dlg.kept_frames().to_string()),
                        ],
                    );
                    let sum_font = theme::font(theme::scale::CAPTION);
                    let sum = self.elide(&painter, &summary, &sum_font, (row.right() - 220.0).max(40.0));
                    painter.text(pos2(row.right(), row.center().y), Align2::RIGHT_CENTER, sum, sum_font, p.muted);
                    ui.add_space(10.0);

                    // ---------------------------------------------- timeline
                    self.draw_trim_timeline_frame(ui, ctx, &mut dlg, &meta, &p, inner_w);
                    ui.add_space(8.0);

                    // ---------------------------------------------- endpoint cards
                    let (cards, _) = ui.allocate_exact_size(vec2(inner_w, 68.0), Sense::hover());
                    let gap = 10.0;
                    let cw = (inner_w - gap) / 2.0;
                    let start_card = Rect::from_min_size(cards.min, vec2(cw, 68.0));
                    let end_card = Rect::from_min_size(pos2(cards.left() + cw + gap, cards.top()), vec2(cw, 68.0));
                    for (card, is_end) in [(start_card, false), (end_card, true)] {
                        painter.rect_filled(card, CornerRadius::same(10), p.well);
                        painter.rect_stroke(card, CornerRadius::same(10), Stroke::new(1.0, p.line), StrokeKind::Inside);
                        let label = tr(lang, if is_end { "trim_end_label" } else { "trim_start_label" });
                        painter.text(pos2(card.left() + 14.0, card.top() + 15.0), Align2::LEFT_CENTER, label, theme::font(theme::scale::MICRO), p.muted);
                        let frame = if is_end { dlg.end_frame } else { dlg.start_frame };
                        let tc = p0::format_timecode(meta.frame_start_sec(frame));
                        painter.text(pos2(card.left() + 14.0, card.top() + 37.0), Align2::LEFT_CENTER, tc, theme::font_mono(theme::scale::HEADING), p.text);
                        let info = tf(lang, "trim_frame_number", &[("frame", &(frame + 1).to_string()), ("total", &meta.total_frames.to_string())]);
                        painter.text(pos2(card.left() + 14.0, card.top() + 55.0), Align2::LEFT_CENTER, info, theme::font(theme::scale::CAPTION), p.faint);
                        let bw = 42.0;
                        let minus_r = Rect::from_min_size(pos2(card.right() - 14.0 - bw * 2.0 - 6.0, card.top() + 22.0), vec2(bw, 26.0));
                        let plus_r = Rect::from_min_size(pos2(card.right() - 14.0 - bw, card.top() + 22.0), vec2(bw, 26.0));
                        let idb = if is_end { "p0_trim_end" } else { "p0_trim_start" };
                        let tip = if is_end { tr(lang, "trim_end_nudge_tip") } else { tr(lang, "trim_start_nudge_tip") };
                        let (mr, mc) = self.button(ui, minus_r, Id::new((idb, "minus")), "-1", None, BtnKind::Secondary, true, theme::font(theme::scale::COMPACT), 6);
                        // The painted "-1"/"+1" glyphs are too terse when spoken:
                        // give the same button a directional localized name.
                        a11y::button(&mr, ui.is_enabled(), tr(lang, if is_end { "a11y_end_earlier" } else { "a11y_start_earlier" }));
                        let _ = mr.on_hover_text(tip);
                        let (pr, pc) = self.button(ui, plus_r, Id::new((idb, "plus")), "+1", None, BtnKind::Secondary, true, theme::font(theme::scale::COMPACT), 6);
                        a11y::button(&pr, ui.is_enabled(), tr(lang, if is_end { "a11y_end_later" } else { "a11y_start_later" }));
                        let _ = pr.on_hover_text(tip);
                        if mc {
                            trim_nudge(&mut dlg, &meta, is_end, -1);
                        }
                        if pc {
                            trim_nudge(&mut dlg, &meta, is_end, 1);
                        }
                    }
                    // Set either boundary from the exact playhead frame.
                    ui.add_space(4.0);
                    let (set_row, _) = ui.allocate_exact_size(vec2(inner_w, 32.0), Sense::hover());
                    let set_gap = 8.0;
                    let set_w = (set_row.width() - set_gap) / 2.0;
                    let start_here = Rect::from_min_size(set_row.min, vec2(set_w, 32.0));
                    let end_here = Rect::from_min_size(pos2(set_row.left() + set_w + set_gap, set_row.top()), vec2(set_w, 32.0));
                    let sf = theme::font(theme::scale::COMPACT);
                    if self.button(ui, start_here, Id::new("p0_trim_set_start_here"), tr(lang, "trim_set_start_here"), None, BtnKind::Secondary, true, sf.clone(), 8).1 {
                        trim_set_boundary_from_playhead(&mut dlg, &meta, false);
                        ctx.request_repaint();
                    }
                    if self.button(ui, end_here, Id::new("p0_trim_set_end_here"), tr(lang, "trim_set_end_here"), None, BtnKind::Secondary, true, sf, 8).1 {
                        trim_set_boundary_from_playhead(&mut dlg, &meta, true);
                        ctx.request_repaint();
                    }
                    ui.add_space(4.0);

                    // ---------------------------------------------- footer actions
                    let (foot, _) = ui.allocate_exact_size(vec2(inner_w, 40.0), Sense::hover());
                    let apply_w = 132.0;
                    let apply_rect = Rect::from_min_size(pos2(foot.right() - apply_w, foot.top()), vec2(apply_w, 40.0));
                    let cancel_w = 88.0;
                    let cancel_rect = Rect::from_min_size(pos2(apply_rect.left() - 8.0 - cancel_w, foot.top()), vec2(cancel_w, 40.0));
                    if self.button(ui, cancel_rect, Id::new("p0_trim_cancel"), tr(lang, "trim_cancel"), None, BtnKind::Secondary, true, theme::font(theme::scale::BODY), 10).1 {
                        close = true;
                    }
                    let existing_trim = self.extras.get(&dlg.item_id).and_then(|e| e.trim).is_some();
                    if existing_trim {
                        let clear_w = 108.0;
                        let clear_rect = Rect::from_min_size(foot.min, vec2(clear_w, 40.0));
                        if self.button(ui, clear_rect, Id::new("p0_trim_clear"), tr(lang, "trim_clear"), None, BtnKind::Ghost, true, theme::font(theme::scale::BODY), 10).1 {
                            if let Some(entry) = self.extras.get_mut(&dlg.item_id) {
                                entry.trim = None;
                            }
                            self.log(tf(lang, "log_trim_cleared", &[("name", &dlg.name)]), LogTone::Normal);
                            close = true;
                        }
                    }
                    let can_apply = dlg.start_frame <= dlg.end_frame && dlg.kept_frames() > 0;
                    if self.button(ui, apply_rect, Id::new("p0_trim_apply"), tr(lang, "trim_apply"), None, BtnKind::Primary, can_apply, theme::font(theme::scale::BODY), 10).1 && can_apply {
                        if let Some(range) = meta.range_for(dlg.start_frame, dlg.end_frame) {
                            self.extras.entry(dlg.item_id).or_default().trim = Some(range);
                            let line = tf(
                                lang,
                                "log_trim_applied",
                                &[
                                    ("name", &dlg.name),
                                    ("start", &(dlg.start_frame + 1).to_string()),
                                    ("end", &(dlg.end_frame + 1).to_string()),
                                    ("count", &dlg.kept_frames().to_string()),
                                ],
                            );
                            self.log(line, LogTone::Accent);
                            self.set_status(tf(lang, "status_trim_applied", &[("name", &dlg.name), ("count", &dlg.kept_frames().to_string())]));
                            close = true;
                        }
                    }
                } else {
                    // Probe failed or still running: only a way out is needed.
                    ui.add_space(12.0);
                    let (foot, _) = ui.allocate_exact_size(vec2(inner_w, 40.0), Sense::hover());
                    let cancel_rect = Rect::from_min_size(pos2(foot.right() - 88.0, foot.top()), vec2(88.0, 40.0));
                    if self.button(ui, cancel_rect, Id::new("p0_trim_cancel"), tr(lang, "trim_cancel"), None, BtnKind::Secondary, true, theme::font(theme::scale::BODY), 10).1 {
                        close = true;
                    }
                }
            });

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if close {
            // Release the cached GPU target while the glow context is current,
            // then drop the engine: mpv is terminated synchronously and the
            // DLL is unloaded once the last queued paint callback is released.
            if let Some(engine) = dlg.engine.take() {
                if let Some(gl) = gl {
                    engine.release_gl(gl);
                }
                drop(engine);
            }
            ctx.request_repaint();
        } else {
            if dlg.rx.is_some() || dlg.playing || dlg.meta.is_some() {
                let wait_ms = if dlg.playing || dlg.drag.is_some() { 16 } else { 60 };
                ctx.request_repaint_after(Duration::from_millis(wait_ms));
            }
            self.trim_dialog = Some(dlg);
        }
    }

    /// Accept a multi-file selection or an OS drop inside the subtitle panel.
    /// Unsupported entries are ignored with a visible count; soft mode selects
    /// every accepted subtitle. Burn mode renders one, so one dropped file is
    /// adopted while several files become candidates and wait for an explicit
    /// radio choice instead of silently keeping only the last one.
    fn add_subtitle_files_to_dialog(&mut self, dlg: &mut SubtitleDialog, raw_paths: Vec<String>, ctx: &egui::Context) {
        let lang = self.lang;
        let mut valid: Vec<String> = Vec::new();
        let mut ignored = 0usize;
        for raw in raw_paths {
            let trimmed = raw.trim().trim_matches('"');
            if trimmed.is_empty() {
                continue;
            }
            let path = clean_path(trimmed);
            let p = Path::new(&path);
            let is_sub = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| matches!(e.to_ascii_lowercase().as_str(), "srt" | "ass" | "ssa" | "vtt"))
                .unwrap_or(false);
            if !p.is_file() || !is_sub {
                ignored += 1;
                continue;
            }
            if !valid.iter().any(|v| v.eq_ignore_ascii_case(&path)) {
                valid.push(path);
            }
        }
        if valid.is_empty() {
            if ignored > 0 {
                dlg.hint = Some(tf(lang, "subs_ignored_hint", &[("n", &ignored.to_string())]));
            }
            return;
        }
        let incoming = valid.len();
        for path in &valid {
            if !dlg.available.iter().any(|a| a.eq_ignore_ascii_case(path)) {
                dlg.available.push(path.clone());
            }
        }
        let burn_mode = dlg.burn_in;
        let mut hint = String::new();
        if burn_mode {
            if incoming == 1 {
                dlg.burn_in = true;
                dlg.subtitles = vec![valid[0].clone()];
            } else {
                hint = tf(lang, "subs_multi_burn_hint", &[("n", &incoming.to_string())]);
            }
        } else {
            for path in &valid {
                if !dlg.subtitles.iter().any(|s| s.eq_ignore_ascii_case(path)) {
                    dlg.subtitles.push(path.clone());
                }
            }
            hint = tf(lang, "subs_loaded_hint", &[("n", &incoming.to_string())]);
        }
        if ignored > 0 {
            let more = tf(lang, "subs_ignored_hint", &[("n", &ignored.to_string())]);
            if !hint.is_empty() {
                hint.push(' ');
            }
            hint.push_str(&more);
        }
        dlg.hint = (!hint.is_empty()).then_some(hint);
        dlg.error = None;
        ctx.request_repaint();
    }

    fn draw_subtitle_dialog(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(mut dlg) = self.subtitle_dialog.take() else { return };
        let p = self.pal.clone();
        let lang = self.lang;
        let container = self.template.container;
        let mut close = false;
        let mut apply = false;
        let mut add_files = false;
        let files_hovered = ctx.input(|i| !i.raw.hovered_files.is_empty());

        // Non-blocking embedded stream listing.
        let list_event = dlg.embedded_rx.as_ref().map(|rx| rx.try_recv());
        match list_event {
            Some(Ok(Ok(list))) => {
                dlg.embedded_rx = None;
                dlg.embedded = Some(list);
            }
            Some(Ok(Err(err))) => {
                dlg.embedded_rx = None;
                dlg.embedded_error = Some(err);
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                dlg.embedded_rx = None;
                dlg.embedded_error = Some("无法读取内嵌字幕列表。".into());
            }
            _ => {}
        }

        // Delivery mode is exclusive per file: soft-embed tracks (default)
        // or burn exactly one subtitle into the re-encoded picture.
        // All four values live on `dlg` until Apply writes them back once.
        let burn_capable = !self.remux_only
            && self.output_content != OutputContent::AudioOnly
            && !(self.output_content == OutputContent::Separate && self.copy_video_stream);
        let has_burnable_file = dlg.available.iter().any(|p| p0::burn_in_supported(p) && Path::new(p).is_file());

        let screen = ui.max_rect();
        let win_shadow = ui.style().visuals.window_shadow;
        let win_w = (screen.width() - 32.0).clamp(540.0, 720.0);
        let win_h = (screen.height() - 80.0).clamp(380.0, 610.0);
        let frame = egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.line_strong))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(egui::Margin::same(22))
            .shadow(win_shadow);

        // Real modal (not just a floating card): the dim backdrop owns input
        // while open, so queue rows/toolbar/settings underneath cannot react.
        egui::Modal::new(Id::new("p0_subtitle_window"))
            .frame(frame)
            .backdrop_color(Color32::from_black_alpha(if p.dark { 96 } else { 64 }))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let inner_w = win_w - 44.0;
                ui.set_width(inner_w);
                ui.set_min_size(vec2(inner_w, win_h - 44.0));
                let painter = ui.painter().clone();

                // Header
                let (header, _) = ui.allocate_exact_size(vec2(inner_w, 38.0), Sense::hover());
                let title = format!("{} · {}", tr(lang, "subs_title"), dlg.name);
                let title_font = theme::font_semibold(theme::scale::TITLE);
                let title = self.elide(&painter, &title, &title_font, inner_w - 44.0);
                painter.text(pos2(header.left(), header.center().y), Align2::LEFT_CENTER, title, title_font, p.text);
                let close_rect = Rect::from_center_size(pos2(header.right() - 12.0, header.center().y), Vec2::splat(30.0));
                let cr = ui.interact(close_rect, Id::new("p0_subs_close"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                a11y::button(&cr, ui.is_enabled(), tr(lang, "trim_cancel"));
                if cr.hovered() {
                    painter.circle_filled(close_rect.center(), 13.0, p.raised);
                }
                icons::close(&painter, Rect::from_center_size(close_rect.center(), Vec2::splat(12.0)), if cr.hovered() { p.text } else { p.muted }, 1.5);
                if cr.clicked() {
                    close = true;
                }
                ui.add_space(6.0);

                // Delivery mode, chosen first: embed as subtitle track(s) or
                // burn into the picture. The two are mutually exclusive; the
                // burn choice is unavailable whenever the current task would
                // copy compressed video instead of re-encoding it.
                let mode_font = theme::font(theme::scale::BODY);
                let soft_label = tr(lang, "subs_mode_soft");
                let burn_label = tr(lang, "subs_mode_burn");
                let soft_w = self.measure_button(ui, soft_label, None, mode_font.clone(), 10.0).max(126.0);
                let burn_w = self.measure_button(ui, burn_label, None, mode_font.clone(), 10.0).max(112.0);
                let (mode_row, _) = ui.allocate_exact_size(vec2(inner_w, 32.0), Sense::hover());
                let soft_rect = Rect::from_min_size(pos2(mode_row.left(), mode_row.top() + 1.0), vec2(soft_w, 30.0));
                let burn_rect = Rect::from_min_size(pos2(soft_rect.right() + 8.0, mode_row.top() + 1.0), vec2(burn_w, 30.0));
                let soft_kind = if dlg.burn_in { BtnKind::Secondary } else { BtnKind::Primary };
                if self.button_ex(ui, soft_rect, Id::new("p0_subs_mode_soft"), soft_label, None, soft_kind, true, mode_font.clone(), 10, ButtonSemantic::Radio(!dlg.burn_in)).1 && dlg.burn_in {
                    dlg.burn_in = false;
                    dlg.hint = None;
                    ctx.request_repaint();
                }
                let burn_enabled = burn_capable && has_burnable_file;
                let burn_kind = if dlg.burn_in { BtnKind::Primary } else { BtnKind::Secondary };
                if self.button_ex(ui, burn_rect, Id::new("p0_subs_mode_burn"), burn_label, None, burn_kind, burn_enabled, mode_font.clone(), 10, ButtonSemantic::Radio(dlg.burn_in)).1 && !dlg.burn_in && burn_enabled {
                    let first_supported = dlg.available.iter().find(|p| p0::burn_in_supported(p) && Path::new(p).is_file()).cloned();
                    dlg.burn_in = true;
                    // Burn-in renders one file: keep the first current choice
                    // if it is burnable, otherwise adopt the first available.
                    if dlg.subtitles.first().map(|p| !p0::burn_in_supported(p)).unwrap_or(true) {
                        dlg.subtitles.clear();
                    }
                    if dlg.subtitles.len() > 1 {
                        dlg.subtitles.truncate(1);
                    }
                    if dlg.subtitles.is_empty() {
                        if let Some(first) = first_supported {
                            dlg.subtitles.push(first);
                        }
                    }
                    dlg.hint = None;
                    ctx.request_repaint();
                }
                let mode_note = if !burn_capable {
                    "subs_burn_unavailable_short"
                } else if !has_burnable_file {
                    "subs_burn_needs_file_short"
                } else {
                    ""
                };
                if !mode_note.is_empty() {
                    let note_font = theme::font(theme::scale::MICRO);
                    let note_x = burn_rect.right() + 12.0;
                    let note = self.elide(&painter, tr(lang, mode_note), &note_font, (mode_row.right() - note_x).max(0.0));
                    painter.text(pos2(note_x, mode_row.center().y), Align2::LEFT_CENTER, note, note_font, p.faint);
                }
                ui.add_space(8.0);

                // Burn-in typography. Plain text always receives the adaptive
                // Clear style; authored ASS/SSA can keep its own design or be
                // explicitly unified, never changed behind the user's back.
                if dlg.burn_in {
                    let (style_row, _) = ui.allocate_exact_size(vec2(inner_w, 30.0), Sense::hover());
                    let sf = theme::font(theme::scale::CAPTION);
                    let label = tr(lang, "subs_style_label");
                    let label_rect = painter.text(pos2(style_row.left() + 2.0, style_row.center().y), Align2::LEFT_CENTER, label, theme::font(theme::scale::CAPTION), p.muted);
                    let selected_is_authored_ass = dlg.subtitles.len() == 1
                        && Path::new(&dlg.subtitles[0])
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| matches!(e.to_ascii_lowercase().as_str(), "ass" | "ssa"))
                            .unwrap_or(false);
                    let style_unified = dlg.subtitle_style == SubtitleStyle::Unified;
                    if selected_is_authored_ass {
                        let mut x = label_rect.right() + 12.0;
                        let keep_label = tr(lang, "subs_style_keep");
                        let unified_label = tr(lang, "subs_style_unified");
                        let kw = self.measure_button(ui, keep_label, None, theme::font(theme::scale::COMPACT), 9.0).max(104.0);
                        let keep_rect = Rect::from_min_size(pos2(x, style_row.top() + 2.0), vec2(kw, 26.0));
                        x += kw + 6.0;
                        let uw = self.measure_button(ui, unified_label, None, theme::font(theme::scale::COMPACT), 9.0).max(122.0);
                        let unified_rect = Rect::from_min_size(pos2(x, style_row.top() + 2.0), vec2(uw, 26.0));
                        if self.button_ex(ui, keep_rect, Id::new("p0_subs_style_keep"), keep_label, None, if style_unified { BtnKind::Secondary } else { BtnKind::Primary }, true, theme::font(theme::scale::COMPACT), 8, ButtonSemantic::Radio(!style_unified)).1 && style_unified {
                            dlg.subtitle_style = SubtitleStyle::Auto;
                            ctx.request_repaint();
                        }
                        if self.button_ex(ui, unified_rect, Id::new("p0_subs_style_unified"), unified_label, None, if style_unified { BtnKind::Primary } else { BtnKind::Secondary }, true, theme::font(theme::scale::COMPACT), 8, ButtonSemantic::Radio(style_unified)).1 && !style_unified {
                            dlg.subtitle_style = SubtitleStyle::Unified;
                            ctx.request_repaint();
                        }
                    } else {
                        let note = tr(lang, "subs_style_auto_note");
                        let max = (style_row.right() - label_rect.right() - 14.0).max(40.0);
                        let note_show = self.elide(&painter, note, &sf, max);
                        painter.text(pos2(label_rect.right() + 12.0, style_row.center().y), Align2::LEFT_CENTER, note_show, sf, p.faint);
                    }
                    ui.add_space(6.0);
                }

                // External subtitles section heading.
                let (sec_head, _) = ui.allocate_exact_size(vec2(inner_w, 24.0), Sense::hover());
                painter.text(pos2(sec_head.left(), sec_head.center().y), Align2::LEFT_CENTER, tr(lang, "subs_external_section"), theme::font(theme::scale::COMPACT), p.muted);
                let add_label = tr(lang, "subs_add_files");
                let add_font = theme::font(theme::scale::COMPACT);
                let add_w = self.measure_button(ui, add_label, Some(Icon::Plus), add_font.clone(), 10.0);
                let add_rect = Rect::from_min_size(pos2(sec_head.right() - add_w, sec_head.top()), vec2(add_w, 24.0));
                // Quiet affordance: multi-file drops work anywhere on the panel,
                // and the list below paints an explicit accept state on hover.
                let drop_hint = tr(lang, "subs_drop_hint_short");
                let drop_font = theme::font(theme::scale::CAPTION);
                let hint_right = add_rect.left() - 10.0;
                let hint_left = sec_head.left() + 132.0;
                if hint_right - hint_left > 48.0 {
                    let shown_hint = self.elide(&painter, drop_hint, &drop_font, hint_right - hint_left);
                    painter.text(pos2(hint_right, sec_head.center().y), Align2::RIGHT_CENTER, shown_hint, drop_font, p.faint);
                }
                if self.button(ui, add_rect, Id::new("p0_subs_add"), add_label, Some(Icon::Plus), BtnKind::Secondary, true, add_font, 6).1 {
                    add_files = true;
                }
                ui.add_space(6.0);

                // External files occupy the flexible upper list. Embedded
                // streams get their own bounded scroll viewport: at most seven
                // rows are visible (fewer only when the window is very short),
                // so a 33-track remux stays inside the dialog and wheels scroll.
                let avail_h = ui.available_height().max(120.0);
                let desired_rows = match &dlg.embedded {
                    Some(list) if !list.is_empty() => list.len(),
                    _ => 1,
                };
                // Reserved below the viewport: gap + footer (10 + 40), gap
                // before embedded block + section heading (10 + 24 + 4),
                // at least one embedded row (32), and external list floor (70).
                let row_cap = (((avail_h - 100.0 - 38.0 - 32.0 - 70.0).max(0.0)) / 32.0).floor() as usize;
                let visible_rows = desired_rows.min(row_cap.clamp(1, 7));
                let embedded_h = visible_rows as f32 * 32.0;
                let remaining = (avail_h - 50.0).max(120.0);
                let list_h = (remaining - 10.0 - 28.0 - embedded_h).max(70.0);
                let (list_area, _) = ui.allocate_exact_size(vec2(inner_w, list_h), Sense::hover());
                painter.rect_filled(list_area, CornerRadius::same(10), p.well);
                painter.rect_stroke(list_area, CornerRadius::same(10), Stroke::new(1.0, p.line), StrokeKind::Inside);
                if dlg.available.is_empty() {
                    let hint = theme::layout_wrapped(&painter, tr(lang, "subs_none_found").to_string(), theme::font(theme::scale::CAPTION), p.faint, inner_w - 32.0, theme::scale::LINE_CAPTION);
                    painter.galley(pos2(list_area.left() + 16.0, list_area.top() + 16.0), hint, p.faint);
                } else {
                    ui.scope_builder(UiBuilder::new().max_rect(list_area.shrink2(vec2(6.0, 6.0))), |ui| {
                        ScrollArea::vertical().id_salt("p0_subs_external_scroll").auto_shrink([false, false]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                            let row_w = inner_w - 12.0;
                            for path in dlg.available.clone() {
                                let checked = dlg.subtitles.iter().any(|s| s.eq_ignore_ascii_case(&path));
                                // Burn mode renders pixels and therefore accepts
                                // any libass-readable text subtitle regardless
                                // of the output container; soft mode keeps the
                                // container's track-codec rules.
                                let supported = if dlg.burn_in { p0::burn_in_supported(&path) } else { p0::subtitle_supported(&path, container) };
                                // An incompatible row is still clickable when
                                // checked, so the user can always deselect it
                                // instead of being locked out of Apply.
                                let row_clickable = supported || checked;
                                let (row, resp) = ui.allocate_exact_size(vec2(row_w, 40.0), Sense::click());
                                let file_name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
                                if dlg.burn_in {
                                    a11y::radio(&resp, row_clickable && ui.is_enabled(), checked, &file_name);
                                } else {
                                    a11y::checkbox(&resp, row_clickable && ui.is_enabled(), checked, &file_name);
                                }
                                let resp = if !supported {
                                    resp.on_hover_text(tr(lang, "tip_sub_incompatible_row"))
                                } else {
                                    resp
                                }.on_hover_cursor(CursorIcon::PointingHand);
                                if resp.hovered() {
                                    painter.rect_filled(row, CornerRadius::same(7), p.raised);
                                }
                                let box_r = Rect::from_center_size(pos2(row.left() + 16.0, row.center().y), Vec2::splat(15.0));
                                let box_fill = if checked && supported { p.accent } else if checked { p.accent_tint } else { p.well };
                                painter.rect_filled(box_r, CornerRadius::same(4), box_fill);
                                painter.rect_stroke(box_r, CornerRadius::same(4), Stroke::new(1.2, if checked && supported { p.accent } else if checked { p.accent_text } else { p.line_strong }), StrokeKind::Inside);
                                if checked && supported {
                                    icons::check(&painter, box_r.shrink(2.5), p.on_accent, 1.7);
                                } else if checked {
                                    icons::check(&painter, box_r.shrink(2.5), p.accent_text, 1.7);
                                }
                                let file_name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
                                let name_col = if supported { p.text } else { p.disabled };
                                let nf = theme::font(theme::scale::BODY);
                                let shown = self.elide(&painter, &file_name, &nf, row.width() - 145.0);
                                painter.text(pos2(row.left() + 32.0, row.top() + 13.0), Align2::LEFT_CENTER, shown, nf, name_col);
                                let parent = Path::new(&path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                                let pf = theme::font(theme::scale::MICRO);
                                let shown_p = self.elide(&painter, &parent, &pf, row.width() - 44.0);
                                painter.text(pos2(row.left() + 32.0, row.top() + 29.0), Align2::LEFT_CENTER, shown_p, pf, p.faint);
                                let badge = if !supported {
                                    format!("{} · {}", tr(lang, "subs_incompatible_row_badge"), subtitle_badge(&path))
                                } else {
                                    subtitle_badge(&path)
                                };
                                let bf = theme::font(theme::scale::MICRO);
                                painter.text(pos2(row.right() - 10.0, row.center().y), Align2::RIGHT_CENTER, badge, bf, if supported { p.muted } else { p.accent_text });
                                if resp.clicked() && row_clickable {
                                    if dlg.burn_in {
                                        // Single-choice radio: burning
                                        // renders exactly one subtitle file.
                                        if supported && !checked {
                                            dlg.burn_in = true;
                                            dlg.subtitles = vec![path.clone()];
                                            dlg.hint = None;
                                            ctx.request_repaint();
                                        }
                                    } else if checked {
                                        dlg.subtitles.retain(|s| !s.eq_ignore_ascii_case(&path));
                                        ctx.request_repaint();
                                    } else if supported && !dlg.subtitles.iter().any(|s| s.eq_ignore_ascii_case(&path)) {
                                        dlg.subtitles.push(path.clone());
                                        ctx.request_repaint();
                                    }
                                }
                            }
                        });
                    });
                }
                if files_hovered {
                    // OS drop target state: clearly inside the subtitle panel,
                    // above the candidate rows, with multi-file copy.
                    painter.rect_filled(list_area, CornerRadius::same(10), with_alpha(p.accent_tint, 0.97));
                    painter.rect_stroke(list_area.shrink(1.0), CornerRadius::same(9), Stroke::new(2.0, p.accent), StrokeKind::Inside);
                    painter.text(list_area.center(), Align2::CENTER_CENTER, tr(lang, "subs_drop_active"), theme::font_semibold(theme::scale::BODY), p.accent_text);
                }
                ui.add_space(10.0);

                // Embedded subtitle streams: extraction for text tracks and
                // opt-out markers for whole-file remux. This list owns a fixed
                // viewport and scrolls independently for large collections.
                let (emb_head, _) = ui.allocate_exact_size(vec2(inner_w, 24.0), Sense::hover());
                painter.text(pos2(emb_head.left(), emb_head.center().y), Align2::LEFT_CENTER, tr(lang, "subs_embedded_section"), theme::font(theme::scale::COMPACT), p.muted);
                let embedded_snapshot = dlg.embedded.clone();
                if self.remux_only {
                    if let Some(label) = &self.extracting_label {
                        painter.text(pos2(emb_head.right(), emb_head.center().y), Align2::RIGHT_CENTER, tf(lang, "subs_extracting", &[("label", label)]), theme::font(theme::scale::CAPTION), p.accent_text);
                    } else if let Some(list) = embedded_snapshot.as_ref().filter(|list| !list.is_empty()) {
                        let all_removed = list.iter().all(|stream| dlg.removed_subtitles.contains(&stream.ordinal));
                        let bulk_label = tr(lang, if all_removed { "subs_restore_all" } else { "subs_remove_all" });
                        let bulk_font = theme::font(theme::scale::COMPACT);
                        let bulk_w = self.measure_button(ui, bulk_label, None, bulk_font.clone(), 9.0);
                        let bulk_rect = Rect::from_min_size(pos2(emb_head.right() - bulk_w, emb_head.center().y - 12.0), vec2(bulk_w, 24.0));
                        if self.button(ui, bulk_rect, Id::new("p0_subs_bulk_remove"), bulk_label, None, BtnKind::Ghost, true, bulk_font, 7).1 {
                            if all_removed {
                                dlg.removed_subtitles.clear();
                            } else {
                                dlg.removed_subtitles = list.iter().map(|stream| stream.ordinal).collect();
                            }
                            ctx.request_repaint();
                        }
                    }
                } else {
                    // Re-encoding never carries embedded subtitle tracks, so
                    // "remove embedded" would be a no-op button. Keep export
                    // and explain what actually happens in this mode.
                    let note_font = theme::font(theme::scale::MICRO);
                    let note = tr(lang, "subs_embedded_reencode_note");
                    let note = self.elide(&painter, note, &note_font, (emb_head.right() - emb_head.left() - 132.0).max(0.0));
                    painter.text(pos2(emb_head.right(), emb_head.center().y), Align2::RIGHT_CENTER, note, note_font, p.faint);
                }
                ui.add_space(4.0);
                let (emb_area, _) = ui.allocate_exact_size(vec2(inner_w, embedded_h), Sense::hover());
                if let Some(err) = &dlg.embedded_error {
                    let g = theme::layout_wrapped(&painter, err.clone(), theme::font(theme::scale::CAPTION), p.muted, inner_w - 8.0, theme::scale::LINE_CAPTION);
                    painter.galley(pos2(emb_area.left(), emb_area.top() + 6.0), g, p.muted);
                } else if let Some(list) = embedded_snapshot {
                    if list.is_empty() {
                        painter.text(pos2(emb_area.left() + 2.0, emb_area.center().y), Align2::LEFT_CENTER, tr(lang, "subs_no_embedded"), theme::font(theme::scale::CAPTION), p.faint);
                    } else {
                        let overflow = list.len() > visible_rows;
                        let row_w = inner_w - if overflow { 12.0 } else { 0.0 };
                        ui.scope_builder(UiBuilder::new().max_rect(emb_area), |ui| {
                            ScrollArea::vertical().id_salt("p0_subs_embedded_scroll").max_height(embedded_h).auto_shrink([false, false]).show(ui, |ui| {
                                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                                ui.set_width(row_w);
                                for stream in list.clone() {
                                    let row_painter = ui.painter().clone();
                                    let (row, _) = ui.allocate_exact_size(vec2(row_w, 32.0), Sense::hover());
                                    let is_removed = dlg.removed_subtitles.contains(&stream.ordinal);
                                    let extracting = self.extraction_rx.is_some();
                                    let remove_w = 58.0;
                                    let gap = 6.0;
                                    let action_left = if self.remux_only { row.right() - remove_w } else { row.right() };
                                    let label_max: f32;
                                    let label = stream.display_label();
                                    let label_font = theme::font_mono(theme::scale::CAPTION);
                                    let label_col = if is_removed {
                                        p.disabled
                                    } else if stream.is_text {
                                        p.text
                                    } else {
                                        p.muted
                                    };
                                    if stream.is_text {
                                        let btn_w = 104.0;
                                        let extract_rect = Rect::from_min_size(pos2(action_left - gap - btn_w, row.center().y - 13.0), vec2(btn_w, 26.0));
                                        label_max = extract_rect.left() - 10.0 - row.left() - 2.0;
                                        let extract_label = tf(lang, "subs_extract_as", &[("ext", &stream.extraction_extension().to_uppercase())]);
                                        if self.button(ui, extract_rect, Id::new(("p0_extract", stream.ordinal)), &extract_label, None, BtnKind::Secondary, !extracting, theme::font(theme::scale::COMPACT), 8).1 && !extracting {
                                            self.start_subtitle_extraction(dlg.path.clone(), stream.clone(), ctx);
                                        }
                                    } else {
                                        // Picture subtitles cannot become text; keep the
                                        // explanation to the left of the removal action.
                                        let status = tr(lang, "subs_bitmap_refused");
                                        let status_font = theme::font(theme::scale::MICRO);
                                        let status_w = row_painter.layout_no_wrap(status.to_string(), status_font.clone(), Color32::WHITE).size().x;
                                        let status_right = action_left - gap;
                                        row_painter.text(pos2(status_right, row.center().y), Align2::RIGHT_CENTER, status, status_font, if is_removed { p.faint } else { p.muted });
                                        label_max = status_right - status_w - 10.0 - row.left() - 2.0;
                                    }
                                    let shown = self.elide(&row_painter, &label, &label_font, label_max.max(60.0));
                                    row_painter.text(pos2(row.left() + 2.0, row.center().y), Align2::LEFT_CENTER, shown, label_font, label_col);

                                    if self.remux_only {
                                        let remove_rect = Rect::from_min_size(pos2(row.right() - remove_w, row.center().y - 13.0), vec2(remove_w, 26.0));
                                        let remove_label = tr(lang, if is_removed { "subs_restore_track" } else { "subs_remove_track" });
                                        let (remove_resp, remove_clicked) = self.button(ui, remove_rect, Id::new(("p0_remove_subs", stream.ordinal)), remove_label, None, BtnKind::Secondary, true, theme::font(theme::scale::COMPACT), 8);
                                        let _ = remove_resp.on_hover_text(tr(lang, "subs_remove_tip"));
                                        if remove_clicked {
                                            if is_removed {
                                                dlg.removed_subtitles.retain(|ordinal| *ordinal != stream.ordinal);
                                            } else if !dlg.removed_subtitles.contains(&stream.ordinal) {
                                                dlg.removed_subtitles.push(stream.ordinal);
                                                dlg.removed_subtitles.sort_unstable();
                                            }
                                            ctx.request_repaint();
                                        }
                                    }
                                }
                            });
                        });
                    }
                } else {
                    painter.text(pos2(emb_area.left() + 2.0, emb_area.center().y), Align2::LEFT_CENTER, tr(lang, "subs_scanning"), theme::font(theme::scale::CAPTION), p.faint);
                }

                // Bottom actions are allocated in the window's normal layout flow so
                // they are always inside the painted frame; drawing them at a
                // guessed absolute screen Y let them escape the window bottom.
                ui.add_space(10.0);
                let (footer, _) = ui.allocate_exact_size(vec2(inner_w, 40.0), Sense::hover());
                let apply_w = 124.0;
                let apply_rect = Rect::from_min_size(pos2(footer.right() - apply_w, footer.top()), vec2(apply_w, 40.0));
                let cancel_w = 88.0;
                let cancel_rect = Rect::from_min_size(pos2(apply_rect.left() - 8.0 - cancel_w, footer.top()), vec2(cancel_w, 40.0));
                // Recompute after every interaction branch so this frame's
                // Apply enable state always matches the staged selection.
                let unsupported: Option<String> = if !dlg.burn_in {
                    dlg.subtitles.iter().find(|s| !p0::subtitle_supported(s, container)).cloned()
                } else {
                    None
                };
                if dlg.burn_in && !burn_capable {
                    let g = theme::layout_wrapped(&painter, tr(lang, "subs_burn_unavailable").to_string(), theme::font(theme::scale::CAPTION), p.accent_text, footer.width() - 240.0, theme::scale::LINE_CAPTION);
                    painter.galley(pos2(footer.left() + 2.0, footer.center().y - g.size().y / 2.0), g, p.accent_text);
                } else if let Some(hint) = &dlg.hint {
                    // Multi-file guidance is the most specific feedback right
                    // after a drop/pick; show it before generic one-track rules.
                    let g = theme::layout_wrapped(&painter, hint.clone(), theme::font(theme::scale::CAPTION), p.accent_text, footer.width() - 240.0, theme::scale::LINE_CAPTION);
                    painter.galley(pos2(footer.left() + 2.0, footer.center().y - g.size().y / 2.0), g, p.accent_text);
                } else if dlg.burn_in && (dlg.subtitles.len() != 1 || !p0::burn_in_supported(dlg.subtitles.first().map(String::as_str).unwrap_or(""))) {
                    let g = theme::layout_wrapped(&painter, tr(lang, "subs_burn_one_only").to_string(), theme::font(theme::scale::CAPTION), p.accent_text, footer.width() - 240.0, theme::scale::LINE_CAPTION);
                    painter.galley(pos2(footer.left() + 2.0, footer.center().y - g.size().y / 2.0), g, p.accent_text);
                } else if let Some(bad) = &unsupported {
                    let msg = tf(lang, "subs_incompatible", &[("file", &Path::new(bad).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), ("target", container.display())]);
                    let g = theme::layout_wrapped(&painter, msg, theme::font(theme::scale::CAPTION), p.accent_text, footer.width() - 240.0, theme::scale::LINE_CAPTION);
                    painter.galley(pos2(footer.left() + 2.0, footer.center().y - g.size().y / 2.0), g, p.accent_text);
                } else if dlg.error.is_some() {
                    let msg = dlg.error.clone().unwrap_or_default();
                    let g = theme::layout_wrapped(&painter, msg, theme::font(theme::scale::CAPTION), p.danger, footer.width() - 240.0, theme::scale::LINE_CAPTION);
                    painter.galley(pos2(footer.left() + 2.0, footer.center().y - g.size().y / 2.0), g, p.danger);
                } else if dlg.burn_in {
                    let g = theme::layout_wrapped(&painter, tr(lang, "subs_burn_hint").to_string(), theme::font(theme::scale::CAPTION), p.muted, footer.width() - 240.0, theme::scale::LINE_CAPTION);
                    painter.galley(pos2(footer.left() + 2.0, footer.center().y - g.size().y / 2.0), g, p.muted);
                }
                if self.button(ui, cancel_rect, Id::new("p0_subs_cancel"), tr(lang, "trim_cancel"), None, BtnKind::Secondary, true, theme::font(theme::scale::BODY), 10).1 {
                    close = true;
                }
                let burn_ready = !dlg.burn_in
                    || (burn_capable
                        && dlg.subtitles.len() == 1
                        && p0::burn_in_supported(dlg.subtitles.first().map(String::as_str).unwrap_or("")));
                let can_apply = unsupported.is_none() && burn_ready;
                if self.button(ui, apply_rect, Id::new("p0_subs_apply"), tr(lang, "subs_apply"), None, BtnKind::Primary, can_apply, theme::font(theme::scale::BODY), 10).1 && can_apply {
                    apply = true;
                }
            });

        if add_files {
            if ctx.input(|i| i.raw.dropped_files.is_empty()) {
                if let Some(picked) = rfd::FileDialog::new()
                    .set_title(tr(lang, "subs_add_files"))
                    .add_filter("Subtitle", &["srt", "ass", "ssa", "vtt"])
                    .pick_files()
                {
                    let paths: Vec<String> = picked.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
                    self.add_subtitle_files_to_dialog(&mut dlg, paths, ctx);
                }
            }
        }
        if apply {
            let chosen = dlg.subtitles.clone();
            let entry = self.extras.entry(dlg.item_id).or_default();
            entry.subtitles = chosen.clone();
            entry.removed_subtitles = dlg.removed_subtitles.clone();
            entry.burn_in = dlg.burn_in;
            entry.subtitle_style = dlg.subtitle_style;
            let removed_n = entry.removed_subtitles.len();
            if entry.burn_in {
                let file = chosen.first().map(|p| Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.clone())).unwrap_or_default();
                self.log(tf(lang, "log_subs_burned", &[("name", &dlg.name), ("file", &file)]), LogTone::Accent);
            } else if chosen.is_empty() && removed_n == 0 {
                self.log(tf(lang, "log_subs_cleared", &[("name", &dlg.name)]), LogTone::Normal);
            } else if chosen.is_empty() {
                self.log(tf(lang, "log_subs_marked_removed", &[("name", &dlg.name), ("n", &removed_n.to_string())]), LogTone::Accent);
            } else {
                self.log(tf(lang, "log_subs_applied", &[("name", &dlg.name), ("n", &chosen.len().to_string())]), LogTone::Accent);
            }
            close = true;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if !close {
            ctx.request_repaint_after(Duration::from_millis(120));
            self.subtitle_dialog = Some(dlg);
        }
    }
}

fn output_content_label_key(content: OutputContent) -> &'static str {
    match content {
        OutputContent::FullVideo => "content_full_video",
        OutputContent::AudioOnly => "content_audio_only",
        OutputContent::VideoOnly => "content_video_only",
        OutputContent::Separate => "content_separate",
    }
}

fn output_content_short_key(content: OutputContent) -> &'static str {
    match content {
        OutputContent::FullVideo => "content_full_video_short",
        OutputContent::AudioOnly => "content_audio_only_short",
        OutputContent::VideoOnly => "content_video_only_short",
        OutputContent::Separate => "content_separate_short",
    }
}

#[cfg(test)]
mod p0_ui_tests {
    use super::*;

    #[test]
    fn trim_window_grows_when_the_main_window_is_maximized() {
        let normal = trim_window_geometry(Vec2::new(1222.0, 952.0));
        let maximized = trim_window_geometry(Vec2::new(1920.0, 1040.0));
        assert!(normal.0 >= 560.0 && normal.1 >= 500.0 && normal.2 >= 150.0, "normal geometry regressed: {normal:?}");
        assert!(maximized.0 > normal.0 + 400.0, "maximized width must grow: {normal:?} -> {maximized:?}");
        assert!(maximized.1 > normal.1 + 40.0, "maximized height must grow: {normal:?} -> {maximized:?}");
        assert!(maximized.2 > normal.2 + 40.0, "preview well must grow: {normal:?} -> {maximized:?}");
        assert!(maximized.0 <= 1920.0 - 24.0 && maximized.1 <= 1040.0 - 24.0, "dialog stays inside the viewport");
        // The picture well always fills the window except for fixed chrome.
        assert!((normal.1 - normal.2 - 396.0).abs() < 0.01);
        assert!((maximized.1 - maximized.2 - 396.0).abs() < 0.01);
    }

    #[test]
    fn subtitle_badges_prefer_language_then_extension() {
        assert_eq!(subtitle_badge(r"D:\a\episode.zh.srt"), "中文");
        assert_eq!(subtitle_badge(r"D:\a\episode.en.forced.ass"), "English");
        assert_eq!(subtitle_badge(r"D:\a\episode.ass"), "ASS");
        assert_eq!(subtitle_summary(&[r"a.zh.srt".into(), r"a.eng.srt".into(), r"a.ja.srt".into()]), "中文 / English / +1");
    }

    fn scrub_dialog(playing: bool) -> TrimDialog {
        TrimDialog {
            item_id: 1,
            path: "D:/video/a.mp4".into(),
            name: "a.mp4".into(),
            rx: None,
            meta: None,
            restore: None,
            engine: None,
            engine_error: None,
            meta_error: None,
            start_frame: 0,
            end_frame: 99,
            playhead: 1.0,
            playing,
            drag: None,
            resume_after_scrub: false,
        }
    }

    #[test]
    fn playhead_at_exact_frame_sets_expected_start_end_without_off_by_one() {
        let meta = p0::ClipMeta { duration_sec: 10.0, fps: 30.0, width: 1920, height: 1080, total_frames: 300 };
        let mut dlg = scrub_dialog(false);
        dlg.end_frame = 250;
        dlg.playhead = meta.frame_start_sec(123);
        trim_set_boundary_from_playhead(&mut dlg, &meta, false);
        assert_eq!(dlg.start_frame, 123, "round() avoids a floating-point floor off-by-one");
        dlg.playhead = meta.frame_start_sec(200);
        trim_set_boundary_from_playhead(&mut dlg, &meta, true);
        assert_eq!(dlg.end_frame, 200);
        // Clamping keeps start <= end in both directions.
        dlg.playhead = meta.frame_start_sec(50);
        trim_set_boundary_from_playhead(&mut dlg, &meta, true);
        assert_eq!(dlg.end_frame, 123);
        dlg.playhead = meta.frame_start_sec(250);
        trim_set_boundary_from_playhead(&mut dlg, &meta, false);
        assert_eq!(dlg.start_frame, 123);
    }

    #[test]
    fn clicking_or_scrubbing_the_progress_bar_during_playback_resumes_on_release() {
        let mut dlg = scrub_dialog(true);
        trim_begin_drag(&mut dlg, TrimDrag::Playhead);
        assert!(!dlg.playing, "playback is frozen while the pointer owns the playhead");
        assert_eq!(dlg.drag, Some(TrimDrag::Playhead));
        assert!(dlg.resume_after_scrub, "the active-playback state is remembered across the gesture");
        dlg.playhead = 2.25;
        trim_finish_drag(&mut dlg);
        assert!(dlg.playing, "releasing a playhead scrub resumes instead of leaving preview paused");
        assert_eq!(dlg.playhead, 2.25);
        assert!(dlg.drag.is_none() && !dlg.resume_after_scrub);
    }

    #[test]
    fn paused_preview_and_trim_boundary_drags_never_start_playback() {
        let mut paused = scrub_dialog(false);
        trim_begin_drag(&mut paused, TrimDrag::Playhead);
        assert!(!paused.resume_after_scrub);
        trim_finish_drag(&mut paused);
        assert!(!paused.playing, "clicking while paused still seeks to a resting frame");

        for boundary in [TrimDrag::Start, TrimDrag::End] {
            let mut dlg = scrub_dialog(true);
            trim_begin_drag(&mut dlg, boundary);
            assert!(!dlg.resume_after_scrub, "changing trim boundaries is a deliberate pause");
            trim_finish_drag(&mut dlg);
            assert!(!dlg.playing);
        }
    }
}