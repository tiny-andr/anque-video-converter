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
    /// currently selected. The selected subset is mirrored into `extras`.
    available: Vec<String>,
    /// Embedded stream listing runs on a helper thread (header read only).
    embedded_rx: Option<Receiver<Result<Vec<EmbeddedSubtitle>, String>>>,
    embedded: Option<Vec<EmbeddedSubtitle>>,
    embedded_error: Option<String>,
    error: Option<String>,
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
    trim_move_playhead(dlg, meta, sec);
    trim_seek_preview(dlg);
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
    const CHROME_H: f32 = 356.0;
    let safe_w = (screen.x - 24.0).max(360.0);
    let safe_h = (screen.y - 24.0).max(400.0);
    let win_w = (screen.x * 0.82).clamp(560.0, 2200.0).min(safe_w);
    let win_h = (screen.y - 64.0).clamp(500.0, 1400.0).min(safe_h);
    let preview_h = (win_h - CHROME_H).max(80.0);
    (win_w, win_h, preview_h)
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
        if let Some(t) = ex.trim {
            chips.push(tf(
                self.lang,
                "chip_trim",
                &[("start", &p0::format_timecode(t.start_sec)), ("end", &p0::format_timecode(t.end_sec))],
            ));
        }
        // Audio-only output has no picture or subtitle muxing; keep the
        // attachment for a later video batch but do not promise it on screen.
        if self.output_content != OutputContent::AudioOnly && !ex.subtitles.is_empty() {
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
        // and pre-selected. Files added while already queued are offered on
        // open; an explicit empty selection is remembered in `extras`.
        if !self.extras.contains_key(&id) {
            let found = subtitles::discover_external(&path);
            if !found.is_empty() {
                self.extras.insert(id, TaskExtras { trim: None, subtitles: found, removed_subtitles: Vec::new() });
            }
        }
        let selected = self.extras.get(&id).map(|e| e.subtitles.clone()).unwrap_or_default();
        let mut available = selected;
        for p in subtitles::discover_external(&path) {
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
        });
    }

    // ------------------------------------------------------------ batch-level setters
    fn set_output_content(&mut self, next: OutputContent) {
        if self.output_content == next {
            return;
        }
        self.output_content = next;
        // Remux-only is defined exclusively for whole full-video files.
        if next != OutputContent::FullVideo {
            self.remux_only = false;
        }
        // Same rule whether Separate was chosen from the task picker or from
        // this in-sidebar Output content segmented control: an existing trim
        // range needs the encoder path, so the incompatible fast-copy default
        // turns off explicitly (with a notice) instead of carrying into a
        // snapshot that could only fail preflight.
        if next == OutputContent::Separate
            && self.copy_video_stream
            && self.queue.iter().any(|f| self.extras.get(&f.id).and_then(|e| e.trim).is_some())
        {
            self.copy_video_stream = false;
            self.set_notice(NoticeKind::Warn, self.t("copy_video_blocked_title").into(), self.t("copy_video_auto_off_trim").into());
        }
        self.preview_dirty = true;
        let line = tf(self.lang, "log_output_content_switched", &[("label", tr(self.lang, output_content_label_key(next)))]);
        self.log(line, LogTone::Accent);
        self.save_now();
    }

    fn set_audio_format(&mut self, next: AudioFormat) {
        if self.audio_format == next {
            return;
        }
        self.audio_format = next;
        self.log_normal(tf(self.lang, "log_audio_format_switched", &[("label", next.display())]));
        self.save_now();
    }

    fn set_remux_only(&mut self, enabled: bool) {
        if self.remux_only == enabled {
            return;
        }
        if enabled {
            if self.queue.iter().any(|f| self.extras.get(&f.id).and_then(|e| e.trim).is_some()) {
                self.set_notice(NoticeKind::Warn, self.t("remux_blocked_title").into(), self.t("remux_blocked_body").into());
                return;
            }
            // Only whole full-video files can be remuxed. Choosing it is an
            // explicit switch back to that content mode; loudness is turned
            // off because loudnorm requires an audio re-encode.
            self.output_content = OutputContent::FullVideo;
            self.loudness = false;
            self.remux_only = true;
            self.log(tf(self.lang, "log_remux_on", &[]), LogTone::Accent);
        } else {
            self.remux_only = false;
            self.log_normal(tf(self.lang, "log_remux_off", &[]));
        }
        self.preview_dirty = true;
        self.save_now();
    }

    /// Separate's fast picture path. Turning it off only changes how video is
    /// produced; the audio format, loudness choice and standalone soundtrack
    /// are untouched. It is snapshotted with the task like every other recipe
    /// choice, and running tasks keep the value they were latched with.
    fn set_copy_video_stream(&mut self, enabled: bool) {
        if self.output_content != OutputContent::Separate || self.copy_video_stream == enabled {
            return;
        }
        if enabled && self.queue.iter().any(|f| self.extras.get(&f.id).and_then(|e| e.trim).is_some()) {
            self.set_notice(
                NoticeKind::Warn,
                self.t("copy_video_blocked_title").into(),
                self.t("copy_video_blocked_body").into(),
            );
            return;
        }
        self.copy_video_stream = enabled;
        let key = if enabled { "log_copy_video_on" } else { "log_copy_video_off" };
        let line = tr(self.lang, key).to_string();
        self.log(line, if enabled { LogTone::Accent } else { LogTone::Normal });
        self.preview_dirty = true;
        self.save_now();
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
        self.save_now();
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
                // Stop active playback immediately, but do not decode while
                // the pointer moves. The handle and readouts update from pure
                // frame arithmetic on every move; libmpv gets one exact seek
                // when the gesture ends.
                if dlg.playing {
                    if let Some(engine) = &dlg.engine {
                        let _ = engine.pause();
                    }
                    dlg.playing = false;
                }
                dlg.drag = Some(kind);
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
                dlg.drag = None;
                // Lazy decode: only the resting frame after release is fetched.
                trim_seek_preview(dlg);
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
        let label_font = theme::font_mono(9.5);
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
                let title_font = theme::font_semibold(17.0);
                let title = format!("{} · {}", tr(lang, "trim_title"), dlg.name);
                let title = self.elide(&painter, &title, &title_font, (header.width() - 44.0).max(80.0));
                painter.text(pos2(header.left(), header.center().y), Align2::LEFT_CENTER, title, title_font, p.text);
                let close_rect = Rect::from_center_size(pos2(header.right() - 12.0, header.center().y), Vec2::splat(30.0));
                let cr = ui.interact(close_rect, Id::new("p0_trim_close"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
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
                        let galley = painter.layout(msg, theme::font(12.5), color, well.width() - 64.0);
                        let pos = well.center() - galley.size() / 2.0;
                        painter.galley(pos, galley, color);
                    }
                } else {
                    let (msg, color) = match &dlg.meta_error {
                        Some(err) => (err.clone(), p.danger),
                        None => (tr(lang, "preview_probing").to_string(), p.muted),
                    };
                    let galley = painter.layout(msg, theme::font(12.5), color, well.width() - 64.0);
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
                    if self.button(ui, play_rect, Id::new("p0_trim_play"), label, Some(icon), BtnKind::Secondary, can_play, theme::font_semibold(12.5), 10).1 && can_play {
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
                    let tc_font = theme::font_mono(14.0);
                    let cur_tc = p0::format_timecode(dlg.playhead);
                    let cur_frame = ((dlg.playhead * meta.fps).floor() as u64).min(meta.total_frames.saturating_sub(1)) + 1;
                    let tr_cur = painter.text(pos2(play_rect.right() + 14.0, row.center().y), Align2::LEFT_CENTER, cur_tc, tc_font, if dlg.playing { p.accent_text } else { p.text });
                    painter.text(
                        pos2(tr_cur.right() + 12.0, row.center().y),
                        Align2::LEFT_CENTER,
                        tf(lang, "trim_current_frame", &[("frame", &cur_frame.to_string())]),
                        theme::font_mono(11.5),
                        p.muted,
                    );
                    let summary = tf(
                        lang,
                        "trim_summary",
                        &[
                            ("start", &p0::format_timecode(dlg.start_sec(&meta))),
                            ("end", &p0::format_timecode(dlg.end_exclusive_sec(&meta))),
                            ("count", &dlg.kept_frames().to_string()),
                        ],
                    );
                    let sum_font = theme::font(11.5);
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
                        painter.text(pos2(card.left() + 14.0, card.top() + 15.0), Align2::LEFT_CENTER, label, theme::font(11.0), p.muted);
                        let frame = if is_end { dlg.end_frame } else { dlg.start_frame };
                        let tc = p0::format_timecode(meta.frame_start_sec(frame));
                        painter.text(pos2(card.left() + 14.0, card.top() + 37.0), Align2::LEFT_CENTER, tc, theme::font_mono(16.0), p.text);
                        let info = tf(lang, "trim_frame_number", &[("frame", &(frame + 1).to_string()), ("total", &meta.total_frames.to_string())]);
                        painter.text(pos2(card.left() + 14.0, card.top() + 55.0), Align2::LEFT_CENTER, info, theme::font_mono(10.5), p.faint);
                        let bw = 42.0;
                        let minus_r = Rect::from_min_size(pos2(card.right() - 14.0 - bw * 2.0 - 6.0, card.top() + 22.0), vec2(bw, 26.0));
                        let plus_r = Rect::from_min_size(pos2(card.right() - 14.0 - bw, card.top() + 22.0), vec2(bw, 26.0));
                        let idb = if is_end { "p0_trim_end" } else { "p0_trim_start" };
                        let tip = if is_end { tr(lang, "trim_end_nudge_tip") } else { tr(lang, "trim_start_nudge_tip") };
                        let (mr, mc) = self.button(ui, minus_r, Id::new((idb, "minus")), "-1", None, BtnKind::Secondary, true, theme::font_semibold(12.0), 6);
                        let _ = mr.on_hover_text(tip);
                        let (pr, pc) = self.button(ui, plus_r, Id::new((idb, "plus")), "+1", None, BtnKind::Secondary, true, theme::font_semibold(12.0), 6);
                        let _ = pr.on_hover_text(tip);
                        if mc {
                            trim_nudge(&mut dlg, &meta, is_end, -1);
                        }
                        if pc {
                            trim_nudge(&mut dlg, &meta, is_end, 1);
                        }
                    }
                    ui.add_space(12.0);

                    // ---------------------------------------------- footer actions
                    let (foot, _) = ui.allocate_exact_size(vec2(inner_w, 40.0), Sense::hover());
                    let apply_w = 132.0;
                    let apply_rect = Rect::from_min_size(pos2(foot.right() - apply_w, foot.top()), vec2(apply_w, 40.0));
                    let cancel_w = 88.0;
                    let cancel_rect = Rect::from_min_size(pos2(apply_rect.left() - 8.0 - cancel_w, foot.top()), vec2(cancel_w, 40.0));
                    if self.button(ui, cancel_rect, Id::new("p0_trim_cancel"), tr(lang, "trim_cancel"), None, BtnKind::Secondary, true, theme::font_semibold(13.0), 10).1 {
                        close = true;
                    }
                    let existing_trim = self.extras.get(&dlg.item_id).and_then(|e| e.trim).is_some();
                    if existing_trim {
                        let clear_w = 108.0;
                        let clear_rect = Rect::from_min_size(foot.min, vec2(clear_w, 40.0));
                        if self.button(ui, clear_rect, Id::new("p0_trim_clear"), tr(lang, "trim_clear"), None, BtnKind::Ghost, true, theme::font_semibold(12.5), 10).1 {
                            if let Some(entry) = self.extras.get_mut(&dlg.item_id) {
                                entry.trim = None;
                            }
                            self.log(tf(lang, "log_trim_cleared", &[("name", &dlg.name)]), LogTone::Normal);
                            close = true;
                        }
                    }
                    let can_apply = dlg.start_frame <= dlg.end_frame && dlg.kept_frames() > 0;
                    if self.button(ui, apply_rect, Id::new("p0_trim_apply"), tr(lang, "trim_apply"), None, BtnKind::Primary, can_apply, theme::font_semibold(13.5), 10).1 && can_apply {
                        if let Some(range) = meta.range_for(dlg.start_frame, dlg.end_frame) {
                            self.extras.entry(dlg.item_id).or_default().trim = Some(range);
                            let line = tf(
                                lang,
                                "log_trim_applied",
                                &[
                                    ("name", &dlg.name),
                                    ("start", &dlg.start_frame.to_string()),
                                    ("end", &dlg.end_frame.to_string()),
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
                    if self.button(ui, cancel_rect, Id::new("p0_trim_cancel"), tr(lang, "trim_cancel"), None, BtnKind::Secondary, true, theme::font_semibold(13.0), 10).1 {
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

    fn draw_subtitle_dialog(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let Some(mut dlg) = self.subtitle_dialog.take() else { return };
        let p = self.pal.clone();
        let lang = self.lang;
        let container = self.template.container;
        let mut close = false;
        let mut apply = false;
        let mut add_files = false;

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

        let selected = self.extras.get(&dlg.item_id).map(|e| e.subtitles.clone()).unwrap_or_default();
        let mut removed: Vec<usize> = self.extras.get(&dlg.item_id).map(|e| e.removed_subtitles.clone()).unwrap_or_default();
        let mut unsupported: Option<String> = None;
        for path in &selected {
            if !p0::subtitle_supported(path, container) {
                unsupported = Some(path.clone());
                break;
            }
        }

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
                let title_font = theme::font_semibold(17.0);
                let title = self.elide(&painter, &title, &title_font, inner_w - 44.0);
                painter.text(pos2(header.left(), header.center().y), Align2::LEFT_CENTER, title, title_font, p.text);
                let close_rect = Rect::from_center_size(pos2(header.right() - 12.0, header.center().y), Vec2::splat(30.0));
                let cr = ui.interact(close_rect, Id::new("p0_subs_close"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                if cr.hovered() {
                    painter.circle_filled(close_rect.center(), 13.0, p.raised);
                }
                icons::close(&painter, Rect::from_center_size(close_rect.center(), Vec2::splat(12.0)), if cr.hovered() { p.text } else { p.muted }, 1.5);
                if cr.clicked() {
                    close = true;
                }
                ui.add_space(6.0);

                // External subtitles section heading.
                let (sec_head, _) = ui.allocate_exact_size(vec2(inner_w, 24.0), Sense::hover());
                painter.text(pos2(sec_head.left(), sec_head.center().y), Align2::LEFT_CENTER, tr(lang, "subs_external_section"), theme::font_semibold(12.5), p.muted);
                let add_label = tr(lang, "subs_add_files");
                let add_font = theme::font_semibold(12.0);
                let add_w = self.measure_button(ui, add_label, Some(Icon::Plus), add_font.clone(), 10.0);
                let add_rect = Rect::from_min_size(pos2(sec_head.right() - add_w, sec_head.top()), vec2(add_w, 24.0));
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
                    let hint = painter.layout(tr(lang, "subs_none_found").to_string(), theme::font(12.0), p.faint, inner_w - 32.0);
                    painter.galley(pos2(list_area.left() + 16.0, list_area.top() + 16.0), hint, p.faint);
                } else {
                    ui.scope_builder(UiBuilder::new().max_rect(list_area.shrink2(vec2(6.0, 6.0))), |ui| {
                        ScrollArea::vertical().id_salt("p0_subs_external_scroll").auto_shrink([false, false]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                            let row_w = inner_w - 12.0;
                            for path in dlg.available.clone() {
                                let checked = selected.iter().any(|s| s.eq_ignore_ascii_case(&path));
                                let supported = p0::subtitle_supported(&path, container);
                                let (row, resp) = ui.allocate_exact_size(vec2(row_w, 40.0), Sense::click());
                                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                if resp.hovered() {
                                    painter.rect_filled(row, CornerRadius::same(7), p.raised);
                                }
                                let box_r = Rect::from_center_size(pos2(row.left() + 16.0, row.center().y), Vec2::splat(15.0));
                                let box_fill = if checked && supported { p.accent } else { p.well };
                                painter.rect_filled(box_r, CornerRadius::same(4), box_fill);
                                painter.rect_stroke(box_r, CornerRadius::same(4), Stroke::new(1.2, if checked && supported { p.accent } else { p.line_strong }), StrokeKind::Inside);
                                if checked && supported {
                                    icons::check(&painter, box_r.shrink(2.5), p.on_accent, 1.7);
                                }
                                let file_name = Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.clone());
                                let name_col = if supported { p.text } else { p.disabled };
                                let nf = theme::font(12.5);
                                let shown = self.elide(&painter, &file_name, &nf, row.width() - 100.0);
                                painter.text(pos2(row.left() + 32.0, row.top() + 13.0), Align2::LEFT_CENTER, shown, nf, name_col);
                                let parent = Path::new(&path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
                                let pf = theme::font(10.5);
                                let shown_p = self.elide(&painter, &parent, &pf, row.width() - 44.0);
                                painter.text(pos2(row.left() + 32.0, row.top() + 29.0), Align2::LEFT_CENTER, shown_p, pf, p.faint);
                                let badge = subtitle_badge(&path);
                                let bf = theme::font_mono(10.0);
                                painter.text(pos2(row.right() - 10.0, row.center().y), Align2::RIGHT_CENTER, badge, bf, if supported { p.muted } else { p.accent_text });
                                if resp.clicked() && supported {
                                    if let Some(entry) = self.extras.get_mut(&dlg.item_id) {
                                        if checked {
                                            entry.subtitles.retain(|s| !s.eq_ignore_ascii_case(&path));
                                        } else if !entry.subtitles.iter().any(|s| s.eq_ignore_ascii_case(&path)) {
                                            entry.subtitles.push(path.clone());
                                        }
                                    } else if !checked {
                                        self.extras.insert(dlg.item_id, TaskExtras { trim: None, subtitles: vec![path.clone()], removed_subtitles: Vec::new() });
                                    }
                                }
                            }
                        });
                    });
                }
                ui.add_space(10.0);

                // Embedded subtitle streams: extraction for text tracks and
                // opt-out markers for whole-file remux. This list owns a fixed
                // viewport and scrolls independently for large collections.
                let (emb_head, _) = ui.allocate_exact_size(vec2(inner_w, 24.0), Sense::hover());
                painter.text(pos2(emb_head.left(), emb_head.center().y), Align2::LEFT_CENTER, tr(lang, "subs_embedded_section"), theme::font_semibold(12.5), p.muted);
                let embedded_snapshot = dlg.embedded.clone();
                if let Some(label) = &self.extracting_label {
                    painter.text(pos2(emb_head.right(), emb_head.center().y), Align2::RIGHT_CENTER, tf(lang, "subs_extracting", &[("label", label)]), theme::font(11.5), p.accent_text);
                } else if let Some(list) = embedded_snapshot.as_ref().filter(|list| !list.is_empty()) {
                    let all_removed = list.iter().all(|stream| removed.contains(&stream.ordinal));
                    let bulk_label = tr(lang, if all_removed { "subs_restore_all" } else { "subs_remove_all" });
                    let bulk_font = theme::font_semibold(11.5);
                    let bulk_w = self.measure_button(ui, bulk_label, None, bulk_font.clone(), 9.0);
                    let bulk_rect = Rect::from_min_size(pos2(emb_head.right() - bulk_w, emb_head.center().y - 12.0), vec2(bulk_w, 24.0));
                    if self.button(ui, bulk_rect, Id::new("p0_subs_bulk_remove"), bulk_label, None, BtnKind::Ghost, true, bulk_font, 7).1 {
                        if all_removed {
                            removed.clear();
                        } else {
                            removed = list.iter().map(|stream| stream.ordinal).collect();
                        }
                        self.extras.entry(dlg.item_id).or_default().removed_subtitles = removed.clone();
                        ctx.request_repaint();
                    }
                }
                ui.add_space(4.0);
                let (emb_area, _) = ui.allocate_exact_size(vec2(inner_w, embedded_h), Sense::hover());
                if let Some(err) = &dlg.embedded_error {
                    let g = painter.layout(err.clone(), theme::font(12.0), p.muted, inner_w - 8.0);
                    painter.galley(pos2(emb_area.left(), emb_area.top() + 6.0), g, p.muted);
                } else if let Some(list) = embedded_snapshot {
                    if list.is_empty() {
                        painter.text(pos2(emb_area.left() + 2.0, emb_area.center().y), Align2::LEFT_CENTER, tr(lang, "subs_no_embedded"), theme::font(12.0), p.faint);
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
                                    let is_removed = removed.contains(&stream.ordinal);
                                    let extracting = self.extraction_rx.is_some();
                                    let remove_w = 58.0;
                                    let gap = 6.0;
                                    let remove_rect = Rect::from_min_size(pos2(row.right() - remove_w, row.center().y - 13.0), vec2(remove_w, 26.0));
                                    let action_left = remove_rect.left();
                                    let label_max: f32;
                                    let label = stream.display_label();
                                    let label_font = theme::font_mono(11.5);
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
                                        if self.button(ui, extract_rect, Id::new(("p0_extract", stream.ordinal)), &extract_label, None, BtnKind::Secondary, !extracting, theme::font_semibold(11.5), 8).1 && !extracting {
                                            self.start_subtitle_extraction(dlg.path.clone(), stream.clone(), ctx);
                                        }
                                    } else {
                                        // Picture subtitles cannot become text; keep the
                                        // explanation to the left of the removal action.
                                        let status = tr(lang, "subs_bitmap_refused");
                                        let status_font = theme::font(11.0);
                                        let status_w = row_painter.layout_no_wrap(status.to_string(), status_font.clone(), Color32::WHITE).size().x;
                                        let status_right = action_left - gap;
                                        row_painter.text(pos2(status_right, row.center().y), Align2::RIGHT_CENTER, status, status_font, if is_removed { p.faint } else { p.muted });
                                        label_max = status_right - status_w - 10.0 - row.left() - 2.0;
                                    }
                                    let shown = self.elide(&row_painter, &label, &label_font, label_max.max(60.0));
                                    row_painter.text(pos2(row.left() + 2.0, row.center().y), Align2::LEFT_CENTER, shown, label_font, label_col);

                                    let remove_label = tr(lang, if is_removed { "subs_restore_track" } else { "subs_remove_track" });
                                    let (remove_resp, remove_clicked) = self.button(ui, remove_rect, Id::new(("p0_remove_subs", stream.ordinal)), remove_label, None, BtnKind::Secondary, true, theme::font_semibold(11.5), 8);
                                    let _ = remove_resp.on_hover_text(tr(lang, "subs_remove_tip"));
                                    if remove_clicked {
                                        if is_removed {
                                            removed.retain(|ordinal| *ordinal != stream.ordinal);
                                        } else if !removed.contains(&stream.ordinal) {
                                            removed.push(stream.ordinal);
                                            removed.sort_unstable();
                                        }
                                        self.extras.entry(dlg.item_id).or_default().removed_subtitles = removed.clone();
                                        ctx.request_repaint();
                                    }
                                }
                            });
                        });
                    }
                } else {
                    painter.text(pos2(emb_area.left() + 2.0, emb_area.center().y), Align2::LEFT_CENTER, tr(lang, "subs_scanning"), theme::font(12.0), p.faint);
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
                if let Some(bad) = &unsupported {
                    let msg = tf(lang, "subs_incompatible", &[("file", &Path::new(bad).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), ("target", container.display())]);
                    let g = painter.layout(msg, theme::font(12.0), p.accent_text, footer.width() - 240.0);
                    painter.galley(pos2(footer.left() + 2.0, footer.center().y - g.size().y / 2.0), g, p.accent_text);
                } else if dlg.error.is_some() {
                    let msg = dlg.error.clone().unwrap_or_default();
                    let g = painter.layout(msg, theme::font(12.0), p.danger, footer.width() - 240.0);
                    painter.galley(pos2(footer.left() + 2.0, footer.center().y - g.size().y / 2.0), g, p.danger);
                }
                if self.button(ui, cancel_rect, Id::new("p0_subs_cancel"), tr(lang, "trim_cancel"), None, BtnKind::Secondary, true, theme::font_semibold(13.0), 10).1 {
                    close = true;
                }
                let can_apply = unsupported.is_none();
                if self.button(ui, apply_rect, Id::new("p0_subs_apply"), tr(lang, "subs_apply"), None, BtnKind::Primary, can_apply, theme::font_semibold(13.5), 10).1 && can_apply {
                    apply = true;
                }
            });

        if add_files {
            if let Some(picked) = rfd::FileDialog::new()
                .set_title(tr(lang, "subs_add_files"))
                .add_filter("Subtitle", &["srt", "ass", "ssa", "vtt"])
                .pick_files()
            {
                for path in picked {
                    let s = clean_path(&path.to_string_lossy());
                    if !dlg.available.iter().any(|a| a.eq_ignore_ascii_case(&s)) {
                        dlg.available.push(s.clone());
                    }
                    let entry = self.extras.entry(dlg.item_id).or_default();
                    if !entry.subtitles.iter().any(|a| a.eq_ignore_ascii_case(&s)) {
                        entry.subtitles.push(s);
                    }
                }
            }
        }
        if apply {
            let chosen = self.extras.get(&dlg.item_id).map(|e| e.subtitles.clone()).unwrap_or_default();
            let entry = self.extras.entry(dlg.item_id).or_default();
            entry.subtitles = chosen.clone();
            let removed_n = entry.removed_subtitles.len();
            if chosen.is_empty() && removed_n == 0 {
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
        assert!((normal.1 - normal.2 - 356.0).abs() < 0.01);
        assert!((maximized.1 - maximized.2 - 356.0).abs() < 0.01);
    }

    #[test]
    fn subtitle_badges_prefer_language_then_extension() {
        assert_eq!(subtitle_badge(r"D:\a\episode.zh.srt"), "中文");
        assert_eq!(subtitle_badge(r"D:\a\episode.en.forced.ass"), "English");
        assert_eq!(subtitle_badge(r"D:\a\episode.ass"), "ASS");
        assert_eq!(subtitle_summary(&[r"a.zh.srt".into(), r"a.eng.srt".into(), r"a.ja.srt".into()]), "中文 / English / +1");
    }
}