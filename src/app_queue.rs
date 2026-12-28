// Included in app.rs: the draft list, the in-place task queue (completed cards stay put), empty state and the floating log window.

/// Compact two-line task card height (badge/name line + parameter summary).
const TASK_CARD_H: f32 = 56.0;

/// One row of a task's expandable per-file detail drawer.
#[derive(Clone, Debug)]
struct TaskInputView {
    id: ItemId,
    name: String,
    status: RowStatus,
    final_path: Option<String>,
    auto_color: Option<crate::hdr2sdr::HdrSource>,
}

/// Shared measured geometry for the inline error panel.
struct ErrorPanelLayout {
    x: f32,
    w: f32,
    file_list_top: f32,
    file_list_h: f32,
    path_y: f32,
    human_y: f32,
    human_galley: std::sync::Arc<egui::Galley>,
    suggestion_y: f32,
    suggestion_galley: std::sync::Arc<egui::Galley>,
    raw_label_y: f32,
    raw_y: f32,
    raw_galley: std::sync::Arc<egui::Galley>,
    total_h: f32,
}

/// Section chrome for the two-zone workspace column.
const STEP1_ROW_H: f32 = 30.0;
const SECTION_HEADER_H: f32 = 32.0;
const TASKS_HEADER_H: f32 = 32.0;
const TASKS_EMPTY_H: f32 = 64.0;
/// Extra breathing room inside the bottom-anchored task trough. One card
/// still costs exactly `TASK_CARD_H`, so every added task lifts the queue
/// block by one card slot until the half-workspace cap starts scrolling it.
const TASK_TROUGH_PAD: f32 = 4.0;

/// Compact draft rows are 42 px tall: 32 px badge, two tight text lines.
const ROW_BADGE: f32 = 32.0;
const ROW_TEXT_X: f32 = 60.0;
#[cfg(test)]
const ROW_STATUS_W: f32 = 184.0;
const ROW_RIGHT_PAD: f32 = 16.0;
/// Two-line optical centres: body-size filename above, caption-size path
/// below. Eighteen points apart keeps the larger pair visibly separated while
/// both remain inside the 42-point compact row.
const ROW_NAME_Y: f32 = 12.0;
const ROW_SUB_Y: f32 = 30.0;
/// Per-file processing markers (trim, subtitles, removed tracks) must be
/// readable without any UI scaling: at least body-text size, on an accent chip.
const ROW_CHIP_FONT: f32 = theme::scale::CAPTION;
const ROW_CHIP_H: f32 = 26.0;
const ROW_CHIP_PAD_X: f32 = 11.0;
const ROW_CHIP_GAP: f32 = 8.0;

/// Vertical top of a draft-row pill. Pills are centred on the whole row, not
/// on the first text line, so they stay inside the selected/hover card and
/// share the row's optical midline with its badge and reorder controls.
fn draft_chip_top(row_top: f32, row_h: f32, chip_h: f32) -> f32 {
    row_top + (row_h - chip_h) / 2.0
}

impl ConverterApp {
    /// Single source of truth for modal input blocking: egui's `ui.disable()`
    /// stops pointer clicks, but raw `ctx.input(|i| i.key_pressed(...))` in
    /// the list views bypasses it. Every modal bool must be listed here.
    fn modal_blocks_list_shortcuts(&self) -> bool {
        self.trim_dialog.is_some()
            || self.subtitle_dialog.is_some()
            || self.close_dialog
            || self.discard_edit_dialog
            || self.confirm_rerun_dialog
            || self.clear_tasks_dialog
            || self.settings_dialog
            || self.tour.is_some()
            || self.is_updating()
    }
}

fn had_modal_overlay(app: &ConverterApp) -> bool {
    app.modal_blocks_list_shortcuts()
}

/// Width available to a draft row's name and path. The old completed-ledger
/// status column is gone; this keeps the compact text-budget measure covered.
#[cfg(test)]
fn row_text_width(row_width: f32, text_x_off: f32, right_w: f32, right_gap: f32) -> f32 {
    (row_width - text_x_off - right_w - right_gap).max(80.0)
}

fn kind_desc_key(kind: TaskKind) -> &'static str {
    match kind {
        TaskKind::Convert => "task_kind_convert_desc",
        TaskKind::Remux => "task_kind_remux_desc",
        TaskKind::AudioOnly => "task_kind_audio_only_desc",
        TaskKind::VideoOnly => "task_kind_video_only_desc",
        TaskKind::Separate => "task_kind_separate_desc",
        TaskKind::Merge => "task_kind_merge_desc",
    }
}

/// Measured parts of a multi-file task name. The first filename may be elided;
/// `extra_w` is always the full width of the additional-file phrase.
#[derive(Debug)]
struct TaskNameFit {
    first: String,
    first_w: f32,
    #[cfg(test)]
    extra_w: f32,
}

/// Split the fixed workspace room into the draft trough (upper zone) and the
/// task trough (bottom-anchored lower zone). `room` includes both section
/// headers and ends where the footer begins.
///
/// The upper half belongs to adding files. While the draft is expanded its
/// trough fills that half and never changes size when draft rows arrive or
/// leave, so adding files cannot move the task queue. The task queue lives in
/// the lower half: its block is anchored to the bottom edge and grows upward
/// by exactly `TASK_CARD_H` per task, capped at half the room; anything past
/// the cap scrolls inside the trough. Collapsing the draft hands the upper
/// zone to the queue cap (its own header still reserves its strip).
#[cfg(test)]
fn workspace_heights(room: f32, draft_expanded: bool, tasks_expanded: bool, task_count: usize) -> (f32, f32) {
    workspace_heights_with_error(room, draft_expanded, tasks_expanded, task_count, 0.0)
}

fn workspace_heights_with_error(
    room: f32,
    draft_expanded: bool,
    tasks_expanded: bool,
    task_count: usize,
    expanded_error_h: f32,
) -> (f32, f32) {
    let room = room.max(0.0);
    let half = room * 0.5;
    let draft_h = if draft_expanded { (half - SECTION_HEADER_H).max(0.0) } else { 0.0 };
    let queue_cap_block = if draft_expanded { half } else { (room - SECTION_HEADER_H).max(TASKS_HEADER_H) };
    let queue_cap_trough = (queue_cap_block - TASKS_HEADER_H).max(0.0);
    let tasks_h = if !tasks_expanded {
        0.0
    } else if task_count == 0 {
        TASKS_EMPTY_H.min(queue_cap_trough)
    } else {
        // Each task owns exactly one card slot. An explicitly opened inline
        // error adds only its measured reveal height, so its reason/suggestion/
        // raw text is never clipped by the trough that contains the card.
        (task_count as f32 * TASK_CARD_H + TASK_TROUGH_PAD + expanded_error_h.max(0.0)).min(queue_cap_trough)
    };
    (draft_h, tasks_h)
}

impl ConverterApp {
    fn selection_click(&mut self, ctx: &egui::Context, idx: usize, mods: egui::Modifiers) {
        let n = self.queue.len();
        if idx >= n {
            return;
        }
        if mods.shift {
            let anchor = self.anchor_idx.unwrap_or(idx).min(n - 1);
            if !mods.ctrl {
                self.selected.clear();
            }
            for i in anchor.min(idx)..=anchor.max(idx) {
                self.selected.insert(i);
            }
            self.focus_idx = Some(idx);
            if self.anchor_idx.is_none() {
                self.anchor_idx = Some(anchor);
            }
        } else if mods.ctrl {
            if self.selected.contains(&idx) {
                self.selected.remove(&idx);
            } else {
                self.selected.insert(idx);
            }
            self.anchor_idx = Some(idx);
            self.focus_idx = Some(idx);
        } else {
            self.selected.clear();
            self.selected.insert(idx);
            self.anchor_idx = Some(idx);
            self.focus_idx = Some(idx);
        }
        ctx.memory_mut(|m| m.request_focus(Id::new("queue_list_focus")));
    }

    /// Second card line. Every frozen setting is named in plain language so a
    /// snapshot reads like `Intel iGPU (QSV) · H.264 MP4 · 质量中 ·
    /// 分辨率跟随源文件 · 保持原文件名` without needing to remember what a
    /// bare “中” or “原文件名” refers to.
    #[cfg(test)]
    fn task_summary(&self, params: &TaskParams) -> String {
        self.task_summary_with_inputs(params, 1)
    }

    fn task_summary_with_inputs(&self, params: &TaskParams, inputs_count: usize) -> String {
        let lang = self.lang;
        let p = params.clone().normalized();
        let kind = p.kind();
        let file_name = match p.file_name_mode {
            FileNameMode::Original => tr(lang, "task_sum_name_keep").to_string(),
            FileNameMode::RandomSuffix => tr(lang, "task_sum_name_random").to_string(),
            FileNameMode::Custom => {
                let shown = if p.custom_name.is_empty() { tr(lang, "file_name_custom") } else { p.custom_name.as_str() };
                tf(lang, "task_sum_name_custom", &[("name", shown)])
            }
        };
        let resolution = if p.resolution == Resolution::Source {
            tr(lang, "task_sum_resolution_source").to_string()
        } else {
            tf(lang, "task_sum_resolution", &[("value", tr(lang, p.resolution.label_key()))])
        };
        match kind {
            // Stream copy has no quality/resolution choice; name the container
            // and how the published file will be named.
            TaskKind::Remux => format!("{} · {}", p.template.label(), file_name),
            // Audio extraction has no quality tier to report: same-codec
            // soundtracks are copied, other targets follow source quality.
            TaskKind::AudioOnly => format!("{} · {}", p.audio_format.display(), file_name),
            // Fresh Separate tasks copy the picture by default. Never claim a
            // backend, quality grade or target resolution for copied video:
            // name the actual fast path, its target container and the audio
            // sidecar (whose format and processing are unchanged).
            TaskKind::Separate if p.copies_video_stream() => format!(
                "{} · {} · {} · {}",
                tr(lang, "task_sum_copy_video"),
                p.template.container.display(),
                tf(lang, "task_sum_sidecar_format", &[("format", p.audio_format.display())]),
                file_name
            ),
            TaskKind::VideoOnly | TaskKind::Separate | TaskKind::Convert => {
                let backend = backend_by_key(&p.backend_key).map(|b| b.label).unwrap_or("?");
                let quality = if p.template.video == VideoCodec::ProRes {
                    tf(lang, "task_sum_profile", &[("profile", p.prores_profile.display())])
                } else if let Some(size) = p.targets_size() {
                    tf(lang, "task_sum_target", &[("size", &size.to_string())])
                } else {
                    tf(lang, "task_sum_quality", &[("grade", tr(lang, p.quality.label_key()))])
                };
                let mode = match kind {
                    TaskKind::VideoOnly => format!(" · {}", tr(lang, "content_video_only")),
                    TaskKind::Separate => format!(" · {}", tr(lang, "content_separate")),
                    _ => String::new(),
                };
                format!("{} · {}{} · {} · {} · {}", backend, p.template.label(), mode, quality, resolution, file_name)
            }
            TaskKind::Merge => {
                let quality = if let Some(size) = p.targets_size() {
                    tf(lang, "task_sum_target", &[("size", &size.to_string())])
                } else {
                    tf(lang, "task_sum_quality", &[("grade", tr(lang, p.quality.label_key()))])
                };
                tf(lang, "task_sum_merge", &[("n", &inputs_count.to_string()), ("template", &p.template.label()), ("quality", &quality)])
            }
        }
    }

    /// Fit a multi-file task's first filename beside its additional-file
    /// count. The count is measured first and reserved in full; only the
    /// filename shortens. On an unusably narrow budget the filename is dropped
    /// instead of stealing space from the count or overflowing its column.
    fn fit_task_name(
        &self,
        painter: &egui::Painter,
        first: &str,
        extra: &str,
        first_font: &egui::FontId,
        extra_font: &egui::FontId,
        gap: f32,
        max_w: f32,
    ) -> TaskNameFit {
        let width = |text: &str, font: &egui::FontId| painter.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x;
        let extra_w = width(extra, extra_font);
        let first_budget = (max_w - extra_w - gap).max(0.0);
        let full_w = width(first, first_font);
        let shown = if full_w <= first_budget {
            first.to_string()
        } else if first_budget >= width("…", first_font) {
            self.elide(painter, first, first_font, first_budget)
        } else {
            String::new()
        };
        let first_w = if shown.is_empty() {
            0.0
        } else if shown == first {
            full_w
        } else {
            width(&shown, first_font)
        };
        TaskNameFit {
            first: shown,
            first_w,
            #[cfg(test)]
            extra_w,
        }
    }

    /// Unified per-file view of a sealed task: input order from the snapshot,
    /// live status from the active batch, archived status from `task_results`.
    fn task_input_views(&self, task: &Task) -> Vec<TaskInputView> {
        let batch_for_task = self.batch.as_ref().map(|b| b.task_id == task.id).unwrap_or(false);
        let live: HashMap<ItemId, &FileItem> = if batch_for_task {
            self.active_items.iter().map(|f| (f.id, f)).collect()
        } else {
            HashMap::new()
        };
        let stored: HashMap<ItemId, &FileItem> = self
            .task_results
            .get(&task.id)
            .map(|files| files.iter().map(|f| (f.id, f)).collect())
            .unwrap_or_default();
        let first_id = task.inputs.first().map(|i| i.id).unwrap_or(0);
        if task.params.merge_sequence {
            // A merge is one atomic deliverable: never present segment-level
            // "done" rows or paths that were never published on their own.
            let item = live.get(&first_id).or_else(|| stored.get(&first_id)).or_else(|| live.values().next()).or_else(|| stored.values().next());
            let status = item.map(|f| f.status.clone()).unwrap_or(RowStatus::Pending);
            let final_path = match &status {
                RowStatus::Done { final_path } if !final_path.is_empty() => Some(final_path.clone()),
                _ => None,
            };
            let name = task
                .inputs
                .first()
                .map(|i| Path::new(&i.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| i.path.clone()))
                .unwrap_or_default();
            return vec![TaskInputView { id: first_id, name, status, final_path, auto_color: item.and_then(|f| f.auto_color) }];
        }
        task.inputs
            .iter()
            .map(|input| {
                let item = live.get(&input.id).filter(|f| !matches!(f.status, RowStatus::Pending))
                    .or_else(|| stored.get(&input.id).filter(|f| !matches!(f.status, RowStatus::Pending)))
                    .or_else(|| live.get(&input.id))
                    .or_else(|| stored.get(&input.id));
                let status = item.map(|f| f.status.clone()).unwrap_or(RowStatus::Pending);
                let final_path = match &status {
                    RowStatus::Done { final_path } if !final_path.is_empty() => Some(final_path.clone()),
                    _ => None,
                };
                TaskInputView {
                    id: input.id,
                    name: Path::new(&input.path).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| input.path.clone()),
                    status,
                    final_path,
                    auto_color: item.and_then(|f| f.auto_color),
                }
            })
            .collect()
    }

    /// Height of the expandable per-file detail drawer (header, summary and
    /// one 34 px row per deliverable). The outer task scroll area owns the
    /// vertical scrollbar, so no nested scroll view is created here.
    fn task_files_drawer_height(&self, task: &Task) -> f32 {
        let views = self.task_input_views(task);
        26.0 + views.len() as f32 * 34.0 + if task.params.merge_sequence { 18.0 } else { 0.0 }
    }

    fn task_chips(&self, task: &Task) -> Vec<String> {
        let lang = self.lang;
        let mut chips = Vec::new();
        let color_count = self.task_input_views(task).iter().filter(|v| v.auto_color.is_some()).count();
        if color_count > 0 {
            chips.push(tf(lang, "task_chip_color_adapted", &[("n", &color_count.to_string())]));
        }
        if task.params.loudness && !task.params.remux_only {
            chips.push(tr(lang, "task_chip_loudness").to_string());
        }
        if let Some(size) = task.params.targets_size() {
            chips.push(tf(lang, "task_chip_target", &[("size", &size.to_string())]));
        }
        if task.params.merge_sequence {
            chips.push(tf(lang, "task_chip_merge", &[("n", &task.inputs.len().to_string())]));
        }
        let mut trim_count = 0usize;
        let mut sub_count = 0usize;
        let mut burn_count = 0usize;
        for input in &task.inputs {
            if input.extras.trim.is_some() {
                trim_count += 1;
            }
            if task.params.output_content != OutputContent::AudioOnly {
                if input.extras.burn_in {
                    if input.extras.burn_subtitle().is_some() {
                        burn_count += 1;
                    }
                } else {
                    sub_count += input.extras.subtitles.len();
                }
            }
        }
        if trim_count > 0 {
            chips.push(tf(lang, "task_chip_trim", &[("n", &trim_count.to_string())]));
        }
        if sub_count > 0 {
            chips.push(tf(lang, "task_chip_subs", &[("n", &sub_count.to_string())]));
        }
        if burn_count > 0 {
            chips.push(tf(lang, "task_chip_burn", &[("n", &burn_count.to_string())]));
        }
        chips
    }

    fn task_error_report(file: &FileItem) -> Option<FailureReport> {
        match &file.status {
            RowStatus::Failed { detail, reason } => Some(FailureReport {
                reason: reason.unwrap_or_else(|| crate::task_model::classify_failure(detail)),
                raw: detail.clone(),
            }),
            _ => None,
        }
    }

    /// All failed files of a task in snapshot order, combining stored outcomes
    /// and live failures of the running batch without duplicates.
    fn task_failed_files(&self, task_id: u64, is_running: bool) -> Vec<FileItem> {
        let mut by_id: HashMap<ItemId, FileItem> = HashMap::new();
        if let Some(stored) = self.task_results.get(&task_id) {
            for f in stored {
                if matches!(f.status, RowStatus::Failed { .. }) {
                    by_id.insert(f.id, f.clone());
                }
            }
        }
        let active_for_task = (is_running && self.batch.as_ref().map(|b| b.task_id == task_id).unwrap_or(false))
            || self.tasks.get(task_id).map(|t| matches!(t.state, TaskState::Running)).unwrap_or(false);
        if active_for_task {
            for f in &self.active_items {
                if matches!(f.status, RowStatus::Failed { .. }) {
                    by_id.insert(f.id, f.clone());
                }
            }
        }
        let Some(task) = self.tasks.get(task_id) else { return by_id.into_values().collect() };
        let order: HashMap<ItemId, usize> = task.inputs.iter().enumerate().map(|(i, input)| (input.id, i)).collect();
        let mut out: Vec<FileItem> = by_id.into_values().collect();
        out.sort_by_key(|f| order.get(&f.id).copied().unwrap_or(usize::MAX));
        out
    }

    /// The first failed file of a task, whether its task is still running or
    /// already finished/interrupted in place. Healthy queued tasks have none.
    fn task_failed_file(&self, task_id: u64) -> Option<FileItem> {
        let running = self.tasks.get(task_id).map(|t| matches!(t.state, TaskState::Running)).unwrap_or(false);
        self.task_failed_files(task_id, running).into_iter().next()
    }

    /// Number of failed files owned by a task: stored outcomes from earlier
    /// portions plus live failures of the running batch for that same task.
    fn task_failed_count(&self, task_id: u64, is_running: bool) -> usize {
        self.task_failed_files(task_id, is_running).len()
    }

    /// One shared measurement for both the reserved trough height and the
    /// painted error panel. Keeping every galley here makes drift impossible.
    fn layout_error_panel(
        &self,
        painter: &egui::Painter,
        rect: Rect,
        file: &FileItem,
        failed_files: &[FileItem],
    ) -> Option<ErrorPanelLayout> {
        let report = Self::task_error_report(file)?;
        let lang = self.lang;
        let x = rect.left() + 12.0;
        let w = (rect.width() - 24.0).max(60.0);
        let mut y = rect.top() + 8.0;
        let file_list_h = if failed_files.len() > 1 { failed_files.len() as f32 * 18.0 + 6.0 } else { 0.0 };
        y += file_list_h;
        if file_list_h > 0.0 {
            y += 2.0;
        }
        let path_y = y;
        y += 16.0;
        y += 18.0; // "Reason" label line
        let human_galley = theme::layout_wrapped(
            painter,
            tr(lang, report.reason.human_key()),
            theme::font_semibold(theme::scale::BODY),
            Color32::WHITE,
            w,
            theme::scale::LINE_BODY,
        );
        let human_y = y;
        y += human_galley.size().y + 4.0;
        let suggestion_galley = theme::layout_wrapped(
            painter,
            format!("• {}", tr(lang, report.reason.suggestion_key())),
            theme::font(theme::scale::CAPTION),
            Color32::WHITE,
            w,
            theme::scale::LINE_CAPTION,
        );
        let suggestion_y = y;
        y += suggestion_galley.size().y + 8.0;
        let raw_label_y = y;
        y += 20.0;
        let raw_galley = theme::layout_wrapped(
            painter,
            report.raw.clone(),
            theme::font_mono(theme::scale::CAPTION),
            Color32::WHITE,
            w,
            theme::scale::LINE_CODE,
        );
        let raw_y = y;
        y += raw_galley.size().y + 18.0;
        Some(ErrorPanelLayout {
            x,
            w,
            file_list_top: rect.top() + 8.0,
            file_list_h,
            path_y,
            human_y,
            human_galley,
            suggestion_y,
            suggestion_galley,
            raw_label_y,
            raw_y,
            raw_galley,
            total_h: y - rect.top(),
        })
    }

    fn task_error_panel_height(&self, painter: &egui::Painter, file: &FileItem, failed_files: &[FileItem], width: f32) -> f32 {
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(width, 1000.0));
        self.layout_error_panel(painter, rect, file, failed_files).map(|l| l.total_h).unwrap_or(0.0)
    }

    fn draw_task_error_panel(
        &self,
        ui: &mut Ui,
        rect: Rect,
        clip: Rect,
        task_id: u64,
        file: &FileItem,
        failed_files: &[FileItem],
        actions: &mut Vec<Action>,
    ) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
        painter.rect_filled(rect, CornerRadius::same(8), p.danger_tint);
        painter.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, with_alpha(p.danger_border, 0.75)), StrokeKind::Inside);
        let Some(layout) = self.layout_error_panel(&painter, rect, file, failed_files) else { return };
        let Some(report) = Self::task_error_report(file) else { return };
        let x = layout.x;
        let w = layout.w;

        // All failed filenames are visible at once; click one to read its
        // exact reason and suggestion without guessing which failed.
        if layout.file_list_h > 0.0 {
            let mut ly = layout.file_list_top;
            for failed in failed_files {
                let row = Rect::from_min_size(pos2(x, ly), vec2(w, 18.0));
                let selected = failed.id == file.id;
                if selected {
                    painter.rect_filled(row, CornerRadius::same(4), with_alpha(p.danger, 0.16));
                }
                let resp = ui.interact(row, Id::new(("err_file_pick", failed.id)), Sense::click());
                a11y::list_item(&resp, ui.is_enabled(), selected, &failed.name);
                if resp.hovered() && !selected {
                    painter.rect_filled(row, CornerRadius::same(4), p.row_hover);
                }
                let name_font = theme::font(theme::scale::CAPTION);
                let shown = self.elide(&painter, &failed.name, &name_font, w - 16.0);
                painter.text(pos2(x + 6.0, ly + 9.0), Align2::LEFT_CENTER, shown, name_font, if selected { p.danger } else { p.muted });
                if resp.clicked() {
                    actions.push(Action::SelectFailedInput(failed.id));
                }
                ly += 18.0;
            }
        }
        let path_font = theme::font(theme::scale::MICRO);
        let shown_path = self.elide(&painter, &file.path, &path_font, w);
        painter.text(pos2(x, layout.path_y + 8.0), Align2::LEFT_CENTER, shown_path, path_font, p.faint);
        painter.text(pos2(x, layout.raw_label_y - 10.0), Align2::LEFT_CENTER, tr(lang, "err_reason_label"), theme::font(theme::scale::MICRO), p.danger);
        painter.galley(pos2(x, layout.human_y), layout.human_galley.clone(), p.text);
        painter.galley(pos2(x, layout.suggestion_y), layout.suggestion_galley.clone(), p.muted);
        painter.text(pos2(x, layout.raw_label_y + 8.0), Align2::LEFT_CENTER, tr(lang, "err_raw_label"), theme::font(theme::scale::MICRO), p.danger);
        let copy_label = tr(lang, "btn_copy_raw");
        let cf = theme::font(theme::scale::MICRO);
        let cw = self.measure_button(ui, copy_label, Some(Icon::Copy), cf.clone(), 9.0);
        let crect = Rect::from_min_size(pos2(rect.right() - 12.0 - cw, layout.raw_label_y - 2.0), vec2(cw, 22.0));
        if self.button(ui, crect, Id::new(("btn_copy_raw", file.id)), copy_label, Some(Icon::Copy), BtnKind::Ghost, true, cf, 6).1 {
            actions.push(Action::CopyPath(report.raw.clone()));
        }
        // Rerun failed files as a fresh task right where the user reads the
        // explanation; the original card and its outcomes stay intact.
        let rerun_label = tr(lang, "menu_rerun_failed_new");
        let rf = theme::font(theme::scale::MICRO);
        let rw = self.measure_button(ui, rerun_label, None, rf.clone(), 9.0);
        let rrect = Rect::from_min_size(pos2(crect.left() - 8.0 - rw, layout.raw_label_y - 2.0), vec2(rw, 22.0));
        let busy = self.is_busy() || self.editing.is_some();
        if self.button(ui, rrect, Id::new(("btn_rerun_failed", task_id)), rerun_label, None, BtnKind::Secondary, !busy, rf, 6).1 && !busy {
            actions.push(Action::RerunFailedAsNewTask(task_id));
        }
        let raw_rect = Rect::from_min_size(pos2(x, layout.raw_y), vec2(w, layout.raw_galley.size().y + 10.0));
        painter.rect_filled(raw_rect, CornerRadius::same(6), p.well);
        painter.rect_stroke(raw_rect, CornerRadius::same(6), Stroke::new(1.0, p.line), StrokeKind::Inside);
        painter.galley(pos2(raw_rect.left() + 8.0, raw_rect.top() + 5.0), layout.raw_galley, p.danger);
    }

    /// Per-file progress, filename and published output path for one task,
    /// drawn inline inside the outer scroll area (no nested scroll view).
    fn draw_task_files_drawer(&self, ui: &mut Ui, rect: Rect, clip: Rect, task: &Task, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
        painter.rect_filled(rect, CornerRadius::same(8), p.well);
        painter.rect_stroke(rect, CornerRadius::same(8), Stroke::new(1.0, p.line), StrokeKind::Inside);
        let views = self.task_input_views(task);
        let done = views.iter().filter(|v| matches!(v.status, RowStatus::Done { .. })).count();
        let failed = views.iter().filter(|v| matches!(v.status, RowStatus::Failed { .. })).count();
        let x = rect.left() + 12.0;
        let w = rect.width() - 24.0;
        let summary = tf(lang, "task_files_summary", &[("done", &done.to_string()), ("failed", &failed.to_string()), ("total", &views.len().to_string())]);
        painter.text(pos2(x, rect.top() + 13.0), Align2::LEFT_CENTER, summary, theme::font(theme::scale::CAPTION), p.muted);
        let mut y = rect.top() + 26.0;
        if task.params.merge_sequence {
            let note = tf(lang, "task_merge_files_note", &[("n", &task.inputs.len().to_string())]);
            let nf = theme::font(theme::scale::MICRO);
            painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, self.elide(&painter, &note, &nf, w), nf, p.faint);
            y += 18.0;
        }
        let name_font = theme::font(theme::scale::CAPTION);
        let status_font = theme::font(theme::scale::CAPTION);
        let locate_font = theme::font(theme::scale::MICRO);
        let locate_w = self.measure_button(ui, tr(lang, "btn_locate"), None, locate_font.clone(), 6.0);
        let status_w = 96.0f32;
        for view in &views {
            let row = Rect::from_min_size(pos2(x, y), vec2(w, 34.0));
            let (dot_col, status_text, status_col) = match &view.status {
                RowStatus::Pending => (p.muted, tr(lang, "row_waiting").to_string(), p.faint),
                RowStatus::Running { pct, finalizing, .. } => {
                    let label = if *finalizing { tr(lang, "row_finalizing_short").to_string() } else { format!("{:.0}%", pct.unwrap_or(0.0) * 100.0) };
                    (p.accent, label, p.accent_text)
                }
                RowStatus::Done { .. } => (p.success, tr(lang, "task_status_done").to_string(), p.success),
                RowStatus::Failed { .. } => (p.danger, tr(lang, "task_status_failed").to_string(), p.danger),
            };
            let row_clickable = matches!(view.status, RowStatus::Failed { .. });
            let resp = ui.interact(row, Id::new(("task_file_row", task.id, view.id)), if row_clickable { Sense::click() } else { Sense::hover() });
            if row_clickable {
                a11y::button(&resp, ui.is_enabled(), format!("{}: {}", view.name, status_text));
            } else {
                a11y::text(&resp, format!("{}: {}", view.name, status_text));
            }
            if row_clickable {
                if resp.hovered() {
                    painter.rect_filled(row, CornerRadius::same(6), p.row_hover);
                }
                if resp.clicked() {
                    actions.push(Action::SelectFailedInput(view.id));
                    actions.push(Action::ToggleTaskError(task.id));
                }
            }
            painter.circle_filled(pos2(row.left() + 7.0, row.center().y), 3.5, dot_col);
            let shown = self.elide(&painter, &view.name, &name_font, w - 22.0 - status_w - locate_w - 12.0);
            painter.text(pos2(row.left() + 18.0, row.center().y), Align2::LEFT_CENTER, shown, name_font.clone(), p.text);
            let status_right = row.right() - if view.final_path.is_some() { locate_w + 8.0 } else { 4.0 };
            painter.text(pos2(status_right, row.center().y), Align2::RIGHT_CENTER, &status_text, status_font.clone(), status_col);
            if let Some(final_path) = &view.final_path {
                let loc_rect = Rect::from_min_size(pos2(row.right() - locate_w, row.center().y - 11.0), vec2(locate_w, 22.0));
                if self.button(ui, loc_rect, Id::new(("task_locate", view.id)), tr(lang, "btn_locate"), None, BtnKind::Ghost, true, locate_font.clone(), 5).1 {
                    actions.push(Action::RevealOutputPath(final_path.clone()));
                }
            }
            y += 34.0;
        }
    }

    fn draw_queue(&mut self, ui: &mut Ui, ctx: &egui::Context, area: Rect, drop_hover: bool, time: f32, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().clone();
        let x0 = area.left() + PAD_X;
        let right = area.right() - PAD_X;
        let w = (right - x0).max(10.0);
        let busy = self.is_busy();
        let single_selected_id: Option<ItemId> = if self.selected.len() == 1 {
            self.selected.iter().next().and_then(|idx| self.queue.get(*idx)).map(|f| f.id)
        } else {
            None
        };

        let mut y = area.top() + 10.0;

        // ------------------------------------------------ step 1: task template
        // The first step lives above the draft header, in the workflow column
        // where the numbered steps are read. The right sidebar only edits the
        // parameters of the chosen task.
        let step1_mid = y + STEP1_ROW_H / 2.0;
        let step1_label = tr(lang, "step_1_pick_template");
        // Both workflow steps start on the same optical indent: the Step 1
        // caption lines up with the Step 2 sentence below (x0 + 16), to the
        // right of the draft's fold chevron.
        let step1_rect = painter.text(pos2(x0 + 16.0, step1_mid), Align2::LEFT_CENTER, step1_label, theme::font(theme::scale::COMPACT), p.muted);
        let kind_btn = Rect::from_min_size(
            pos2(step1_rect.right() + 12.0, y),
            vec2(220.0f32.min((right - (step1_rect.right() + 12.0)).max(120.0)), STEP1_ROW_H),
        );
        self.tour_anchors.task_kind = Some(kind_btn);
        let kind_resp = ui
            .interact(kind_btn, Id::new("task_kind_picker"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        painter.rect_filled(kind_btn, CornerRadius::same(8), if kind_resp.hovered() { p.raised_hover } else { p.raised });
        painter.rect_stroke(
            kind_btn,
            CornerRadius::same(8),
            Stroke::new(1.0, if self.task_menu_open || kind_resp.hovered() { p.accent_border } else { p.line_strong }),
            StrokeKind::Inside,
        );
        if kind_resp.has_focus() {
            painter.rect_stroke(kind_btn.expand(1.0), CornerRadius::same(9), Stroke::new(1.5, p.accent), StrokeKind::Inside);
        }
        let kind = self.now_params().kind();
        let kind_label = tr(lang, kind.label_key());
        a11y::disclosure(&kind_resp, ui.is_enabled(), self.task_menu_open, kind_label);
        a11y::describe(&kind_resp, step1_label);
        painter.text(pos2(kind_btn.left() + 12.0, kind_btn.center().y), Align2::LEFT_CENTER, kind_label, theme::font(theme::scale::COMPACT), p.text);
        let kind_chev = Rect::from_center_size(pos2(kind_btn.right() - 16.0, kind_btn.center().y), Vec2::splat(10.0));
        if self.task_menu_open {
            icons::chevron_up(&painter, kind_chev, p.accent_text, 1.6);
        } else {
            icons::chevron_down(&painter, kind_chev, p.muted, 1.6);
        }
        let task_menu_anchor = Some(kind_btn);
        if kind_resp.clicked() || a11y::disclosure_action(ui, &kind_resp, ui.is_enabled(), self.task_menu_open) {
            actions.push(Action::ToggleTaskMenu);
        }
        if kind_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)) {
            actions.push(Action::ToggleTaskMenu);
        }
        y += STEP1_ROW_H + 8.0;

        // ------------------------------------------------ step 2: draft header
        // The whole workspace below Step 1 is split into fixed zones; the
        // draft owns the upper half and the queue is anchored to its bottom.
        let section_top = y;
        let header_mid = y + SECTION_HEADER_H / 2.0;
        let raw_title = if self.editing.is_some() {
            tr(lang, "editing_inputs_title")
        } else if self.draft_merge {
            tr(lang, "merge_draft_title")
        } else {
            tr(lang, "step_2_add_files")
        };
        // The normal draft header is a quiet sentence, not a bold title.
        // Only the distinct snapshot-edit state keeps a semibold label.
        let title_font = if self.editing.is_some() { theme::font_semibold(theme::scale::BODY) } else { theme::font(theme::scale::BODY) };
        // The normal step-2 sentence uses the exact same muted tone as the
        // step-1 row. Only the distinct snapshot-edit label stays primary.
        let title_color = if self.editing.is_some() { p.text } else { p.muted };
        // Add / folder / list labels use regular weight: they are quiet
        // utilities, not headings competing with the queue title.
        let btn_font = theme::font(theme::scale::COMPACT);
        // Measure the right-hand action row exactly as it is painted below so
        // the quiet draft sentence elides *before* its first button in every
        // language. A fixed percentage of the workspace broke for Japanese:
        // its longer sentence and wider buttons both grow toward the middle.
        let load_w = self.measure_button(ui, tr(lang, "load_list"), Some(Icon::List), btn_font.clone(), 12.0);
        let folder_w = self.measure_button(ui, tr(lang, "add_folder"), Some(Icon::Folder), btn_font.clone(), 12.0);
        let add_w = self.measure_button(ui, tr(lang, "add_files"), Some(Icon::Plus), btn_font.clone(), 13.0);
        let action_row_left = if self.queue.is_empty() {
            // Empty draft: Add Files · Add Folder · Load list.txt, from the right.
            Some(right - (load_w + 8.0 + folder_w + 8.0 + add_w))
        } else if self.selected.is_empty() {
            let labelled = w >= 790.0;
            let clear_w = if labelled {
                self.measure_button(ui, tr(lang, "clear_queue"), Some(Icon::Trash), btn_font.clone(), 11.0)
            } else {
                34.0
            };
            Some(right - (clear_w + 6.0 + load_w + 8.0 + folder_w + 8.0 + add_w))
        } else {
            let mut used = self.measure_button(ui, tr(lang, "clear_selection"), Some(Icon::Close), btn_font.clone(), 11.0) + 6.0;
            used += self.measure_button(ui, tr(lang, "remove_selected"), Some(Icon::Trash), btn_font.clone(), 12.0) + 8.0;
            if single_selected_id.is_some() {
                used += self.measure_button(ui, tr(lang, "action_subtitles"), None, btn_font.clone(), 12.0) + 6.0;
                used += self.measure_button(ui, tr(lang, "action_trim"), None, btn_font.clone(), 12.0) + 10.0;
            }
            let sel_label = tf(lang, "status_selected", &[("n", &self.selected.len().to_string())]);
            used += 4.0 + painter.layout_no_wrap(sel_label, theme::font(theme::scale::CAPTION), Color32::WHITE).size().x;
            Some(right - used)
        };
        let title_max_w = match action_row_left {
            Some(actions_left) => (actions_left - 10.0 - (x0 + 16.0)).max(80.0),
            None => ((right - (x0 + 16.0)) * 0.48).max(150.0),
        };
        let draft_title = self.elide(&painter, raw_title, &title_font, title_max_w);
        let title_truncated = draft_title != raw_title;
        let title_rect = painter.text(pos2(x0 + 16.0, header_mid), Align2::LEFT_CENTER, draft_title, title_font, title_color);
        let draft_toggle_rect = Rect::from_min_max(pos2(x0 - 4.0, y), pos2(title_rect.right() + 8.0, y + SECTION_HEADER_H));
        let draft_toggle = ui
            .interact(draft_toggle_rect, Id::new("draft_toggle"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        a11y::disclosure(&draft_toggle, ui.is_enabled(), !self.draft_collapsed, raw_title);
        let draft_chev = Rect::from_center_size(pos2(x0 + 5.0, header_mid), Vec2::splat(10.0));
        if self.draft_collapsed {
            icons::chevron_down(&painter, draft_chev, if draft_toggle.hovered() { p.text } else { p.muted }, 1.6);
        } else {
            icons::chevron_up(&painter, draft_chev, if draft_toggle.hovered() { p.text } else { p.muted }, 1.6);
        }
        if draft_toggle.clicked() || a11y::disclosure_action(ui, &draft_toggle, ui.is_enabled(), !self.draft_collapsed) {
            actions.push(Action::ToggleDraftCollapsed);
        }
        let draft_tip = if self.draft_collapsed { tr(lang, "expand_section") } else { tr(lang, "collapse_section") };
        let tip_text = if title_truncated { format!("{raw_title}\n{draft_tip}") } else { draft_tip.to_string() };
        let _ = draft_toggle.on_hover_text(tip_text);

        let header_left_after = title_rect.right();

        let stats_max_right;
        if !self.queue.is_empty() {
            let mut rx = right;
            if !self.selected.is_empty() {
                let cancel_label = tr(lang, "clear_selection");
                let w_cancel = self.measure_button(ui, cancel_label, Some(Icon::Close), btn_font.clone(), 11.0);
                let r_cancel = Rect::from_min_size(pos2(rx - w_cancel, header_mid - 15.0), vec2(w_cancel, 30.0));
                rx -= w_cancel + 6.0;
                if self.button(ui, r_cancel, Id::new("btn_clear_sel"), cancel_label, Some(Icon::Close), BtnKind::Ghost, true, btn_font.clone(), 8).1 {
                    actions.push(Action::ClearSelection);
                }
                let rem_label = tr(lang, "remove_selected");
                let w_rem = self.measure_button(ui, rem_label, Some(Icon::Trash), btn_font.clone(), 12.0);
                let r_rem = Rect::from_min_size(pos2(rx - w_rem, header_mid - 15.0), vec2(w_rem, 30.0));
                rx -= w_rem + 8.0;
                if self.button(ui, r_rem, Id::new("btn_remove_sel"), rem_label, Some(Icon::Trash), BtnKind::Secondary, true, btn_font.clone(), 8).1 {
                    actions.push(Action::RemoveSelected);
                }
                if let Some(item_id) = single_selected_id {
                    let subs_label = tr(lang, "action_subtitles");
                    let w_subs = self.measure_button(ui, subs_label, None, btn_font.clone(), 12.0);
                    let r_subs = Rect::from_min_size(pos2(rx - w_subs, header_mid - 15.0), vec2(w_subs, 30.0));
                    rx -= w_subs + 6.0;
                    let (sr, sc) = self.button(ui, r_subs, Id::new("btn_subtitles_sel"), subs_label, None, BtnKind::Secondary, true, btn_font.clone(), 8);
                    let _ = sr.on_hover_text(tr(lang, "tip_action_subtitles"));
                    if sc {
                        actions.push(Action::OpenSubtitles(item_id));
                    }
                    let trim_label = tr(lang, "action_trim");
                    let w_trim = self.measure_button(ui, trim_label, None, btn_font.clone(), 12.0);
                    let r_trim = Rect::from_min_size(pos2(rx - w_trim, header_mid - 15.0), vec2(w_trim, 30.0));
                    rx -= w_trim + 10.0;
                    let (trim_resp, trim_click) = self.button(ui, r_trim, Id::new("btn_trim_sel"), trim_label, None, BtnKind::Secondary, true, btn_font.clone(), 8);
                    let _ = trim_resp.on_hover_text(tr(lang, "tip_action_trim"));
                    if trim_click {
                        actions.push(Action::OpenTrim(item_id));
                    }
                }
                let sel_label = tf(lang, "status_selected", &[("n", &self.selected.len().to_string())]);
                let sel_font = theme::font(theme::scale::CAPTION);
                let sel_w = painter.layout_no_wrap(sel_label.clone(), sel_font.clone(), Color32::WHITE).size().x;
                painter.text(pos2(rx - 4.0, header_mid), Align2::RIGHT_CENTER, sel_label, sel_font, p.muted);
                stats_max_right = rx - 4.0 - sel_w - 18.0;
            } else {
                let labelled = w >= 790.0;
                let clear_label = if labelled { tr(lang, "clear_queue") } else { "" };
                let w_clear = if labelled { self.measure_button(ui, clear_label, Some(Icon::Trash), btn_font.clone(), 11.0) } else { 34.0 };
                let r_clear = Rect::from_min_size(pos2(rx - w_clear, header_mid - 15.0), vec2(w_clear, 30.0));
                rx -= w_clear + 6.0;
                let (cresp, cclick) = self.button(ui, r_clear, Id::new("btn_clear_queue"), clear_label, Some(Icon::Trash), BtnKind::Ghost, true, btn_font.clone(), 8);
                if clear_label.is_empty() {
                    // Compact layout paints only the trash icon; do not leave
                    // the accessible name empty.
                    a11y::button(&cresp, ui.is_enabled(), tr(lang, "clear_queue"));
                }
                if !labelled {
                    let _ = cresp.on_hover_text(tr(lang, "clear_queue"));
                }
                if cclick {
                    actions.push(Action::ClearQueue);
                }
                let load_label = tr(lang, "load_list");
                let w_load = self.measure_button(ui, load_label, Some(Icon::List), btn_font.clone(), 12.0);
                let r_load = Rect::from_min_size(pos2(rx - w_load, header_mid - 15.0), vec2(w_load, 30.0));
                rx -= w_load + 8.0;
                if self.button(ui, r_load, Id::new("btn_load_list"), load_label, Some(Icon::List), BtnKind::Secondary, true, btn_font.clone(), 8).1 {
                    actions.push(Action::LoadList);
                }
                let folder_label = tr(lang, "add_folder");
                let w_folder = self.measure_button(ui, folder_label, Some(Icon::Folder), btn_font.clone(), 12.0);
                let r_folder = Rect::from_min_size(pos2(rx - w_folder, header_mid - 15.0), vec2(w_folder, 30.0));
                rx -= w_folder + 8.0;
                if self.button(ui, r_folder, Id::new("btn_add_folder"), folder_label, Some(Icon::Folder), BtnKind::Secondary, true, btn_font.clone(), 8).1 {
                    actions.push(Action::AddFolder);
                }
                let add_label = tr(lang, "add_files");
                let w_add = self.measure_button(ui, add_label, Some(Icon::Plus), btn_font.clone(), 13.0);
                let r_add = Rect::from_min_size(pos2(rx - w_add, header_mid - 15.0), vec2(w_add, 30.0));
                rx -= w_add;
                if self.button(ui, r_add, Id::new("btn_add_files"), add_label, Some(Icon::Plus), BtnKind::Tonal, true, btn_font.clone(), 8).1 {
                    actions.push(Action::AddFiles);
                }
                self.tour_anchors.add_files = Some(r_add.expand(2.0).union(r_folder.expand(2.0)));
                stats_max_right = rx - 16.0;
            }
            let mut total_bytes: u64 = 0;
            let mut unknown = 0usize;
            for f in &self.queue {
                match f.size {
                    Some(s) => total_bytes += s,
                    None => unknown += 1,
                }
            }
            let mut stats = tf(lang, "list_stats", &[("n", &self.queue.len().to_string()), ("size", &progress::format_size(total_bytes))]);
            if unknown > 0 {
                stats.push_str(&format!("  ({unknown} ?)"));
            }
            let stats_font = theme::font(theme::scale::CAPTION);
            let max_stats_w = stats_max_right - (header_left_after + 12.0);
            // The header sentence is longer than the old two-part title. When
            // the full "N files · size" no longer fits, fall back to the file
            // count instead of cutting a size like "8.4 MB" down to "8…".
            let full_w = painter.layout_no_wrap(stats.clone(), stats_font.clone(), Color32::WHITE).size().x;
            let stats = if full_w <= max_stats_w {
                Some(stats)
            } else {
                let count_only = tf(lang, "list_count", &[("n", &self.queue.len().to_string())]);
                let cw = painter.layout_no_wrap(count_only.clone(), stats_font.clone(), Color32::WHITE).size().x;
                (cw <= max_stats_w).then_some(count_only)
            };
            if let Some(stats) = stats {
                painter.text(pos2(header_left_after + 12.0, header_mid), Align2::LEFT_CENTER, stats, stats_font, p.faint);
            }
        } else {
            // Same left-to-right order as the populated header:
            // Add Files (tonal) · Add Folder · Load list.txt, placed from the right.
            let mut rx = right;
            let load_label = tr(lang, "load_list");
            let w_load = self.measure_button(ui, load_label, Some(Icon::List), btn_font.clone(), 12.0);
            let r_load = Rect::from_min_size(pos2(rx - w_load, header_mid - 15.0), vec2(w_load, 30.0));
            rx -= w_load + 8.0;
            if self.button(ui, r_load, Id::new("btn_load_list"), load_label, Some(Icon::List), BtnKind::Secondary, true, btn_font.clone(), 8).1 {
                actions.push(Action::LoadList);
            }
            let folder_label = tr(lang, "add_folder");
            let w_folder = self.measure_button(ui, folder_label, Some(Icon::Folder), btn_font.clone(), 12.0);
            let r_folder = Rect::from_min_size(pos2(rx - w_folder, header_mid - 15.0), vec2(w_folder, 30.0));
            rx -= w_folder + 8.0;
            if self.button(ui, r_folder, Id::new("btn_add_folder"), folder_label, Some(Icon::Folder), BtnKind::Secondary, true, btn_font.clone(), 8).1 {
                actions.push(Action::AddFolder);
            }
            let add_label = tr(lang, "add_files");
            let w_add = self.measure_button(ui, add_label, Some(Icon::Plus), btn_font.clone(), 13.0);
            let r_add = Rect::from_min_size(pos2(rx - w_add, header_mid - 15.0), vec2(w_add, 30.0));
            if self.button(ui, r_add, Id::new("btn_add_files"), add_label, Some(Icon::Plus), BtnKind::Tonal, true, btn_font.clone(), 8).1 {
                actions.push(Action::AddFiles);
            }
            self.tour_anchors.add_files = Some(r_add.expand(2.0).union(r_folder.expand(2.0)));
        }
        // Add Files is a steady control: no glow, pulse, or continuous
        // repaint while the draft is empty. Feedback comes from hover/press.
        let mut y = y + SECTION_HEADER_H;

        // Optional notice banner.
        if let Some(notice) = self.notice.clone() {
            let banner_w = w;
            let (fill, border, title_col) = match notice.kind {
                NoticeKind::Info => (p.raised, p.line_strong, p.text),
                NoticeKind::Warn => (p.accent_tint, p.accent_border, p.accent_text),
                NoticeKind::Error => (p.danger_tint, p.danger_border, p.danger),
            };
            let pad = 12.0f32;
            let icon_sz = 16.0f32;
            let text_x = x0 + pad + icon_sz + 10.0;
            let close_sz = 24.0f32;
            let body_w = (banner_w - (text_x - x0) - close_sz - pad - 6.0).max(40.0);
            let title_galley = painter.layout_no_wrap(notice.title.clone(), theme::font_semibold(theme::scale::BODY), title_col);
            let body_galley = if notice.body.trim().is_empty() {
                None
            } else {
                Some(theme::layout_wrapped(&painter, notice.body.clone(), theme::font(theme::scale::CAPTION), p.muted, body_w, theme::scale::LINE_CAPTION))
            };
            let mut text_h = title_galley.size().y;
            if let Some(g) = &body_galley {
                text_h += 3.0 + g.size().y;
            }
            let banner_h = (text_h + pad * 2.0).max(42.0);
            let banner = Rect::from_min_size(pos2(x0, y), vec2(banner_w, banner_h));
            painter.rect_filled(banner, CornerRadius::same(10), fill);
            painter.rect_stroke(banner, CornerRadius::same(10), Stroke::new(1.0, border), StrokeKind::Inside);
            let icon_rect = Rect::from_center_size(pos2(x0 + pad + icon_sz / 2.0, banner.center().y), Vec2::splat(icon_sz));
            match notice.kind {
                NoticeKind::Error | NoticeKind::Warn => {
                    icons::alert(&painter, icon_rect, title_col, 1.6);
                }
                NoticeKind::Info => {
                    painter.circle_stroke(icon_rect.center(), icon_sz / 2.0 - 1.0, Stroke::new(1.5, title_col));
                    painter.circle_filled(icon_rect.center(), 2.6, title_col);
                }
            }
            let text_top = banner.center().y - text_h / 2.0;
            let tg = title_galley.size().y;
            painter.galley(pos2(text_x, text_top), title_galley, title_col);
            if let Some(g) = body_galley {
                painter.galley(pos2(text_x, text_top + tg + 3.0), g, p.muted);
            }
            let close_rect = Rect::from_center_size(pos2(banner.right() - pad - 10.0, banner.top() + pad + 2.0), Vec2::splat(24.0));
            let cr = ui.interact(close_rect, Id::new("notice_close"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            a11y::button(&cr, ui.is_enabled(), tr(lang, "dismiss"));
            if cr.hovered() {
                painter.circle_filled(close_rect.center(), 11.0, with_alpha(p.text, 0.08));
            }
            if cr.has_focus() {
                painter.rect_stroke(close_rect.expand(1.5), CornerRadius::same(6), Stroke::new(1.5, p.accent), StrokeKind::Inside);
            }
            icons::close(&painter, Rect::from_center_size(close_rect.center(), Vec2::splat(11.0)), if cr.hovered() { p.text } else { p.muted }, 1.5);
            let cr = cr.on_hover_text(tr(lang, "dismiss"));
            if clicked_or_key(ui, &cr, true) {
                actions.push(Action::DismissNotice);
            }
            y += banner_h + 10.0;
        }

        // ------------------------------------------------ workspace zones
        // Total room below Step 1, including both section headers. The draft
        // owns the upper half; the queue block is anchored to the bottom edge.
        // `y` currently points at the top of the draft trough (below its header
        // and any notice banner).
        let tasks_snapshot: Vec<Task> = self.tasks.tasks().to_vec();
        let footer_bottom = area.bottom() - 10.0;
        let room = (footer_bottom - section_top).max(0.0);
        let notice_h = (y - (section_top + SECTION_HEADER_H)).max(0.0);
        // Advance inline-error reveals before measuring the queue trough. The
        // panel grows inside its card, so the bottom-anchored trough must make
        // room for it frame by frame instead of clipping the explanation.
        let mut expanded_error_h = 0.0f32;
        if !tasks_snapshot.is_empty() {
            let error_w = (w - 2.0 - 36.0).max(80.0);
            for task in &tasks_snapshot {
                let files_open = self.task_files_open == Some(task.id);
                let error_open = self.task_error_open == Some(task.id);
                let failed_files = self.task_failed_files(task.id, false);
                let selected_failed = if error_open {
                    failed_files.iter().find(|f| Some(f.id) == self.selected_failed_input).or_else(|| failed_files.first())
                } else {
                    None
                };
                let target = if error_open && selected_failed.is_some() { 1.0 } else { 0.0 };
                let full = selected_failed.map(|f| self.task_error_panel_height(&painter, f, &failed_files, error_w)).unwrap_or(0.0);
                let mut p = *self.error_reveal.entry(task.id).or_insert(target);
                if full > 0.0 || p > 0.0 {
                    let k = 1.0 - (-self.frame_dt.clamp(0.0, 0.1) * 16.0).exp();
                    p += (target - p) * k;
                    if (target - p).abs() < 0.004 {
                        p = target;
                    }
                    self.error_reveal.insert(task.id, p);
                }
                if p > 0.001 {
                    expanded_error_h += 6.0 + full * p.clamp(0.0, 1.0);
                }
                // Per-file detail drawer is mutually exclusive with the error
                // panel, so both share the same trough expansion budget.
                let files_target = if files_open { 1.0 } else { 0.0 };
                let files_full = if files_open || self.task_files_reveal.get(&task.id).copied().unwrap_or(0.0) > 0.001 {
                    self.task_files_drawer_height(task)
                } else {
                    0.0
                };
                let mut fp = *self.task_files_reveal.entry(task.id).or_insert(files_target);
                if files_full > 0.0 || fp > 0.0 {
                    let k = 1.0 - (-self.frame_dt.clamp(0.0, 0.1) * 16.0).exp();
                    fp += (files_target - fp) * k;
                    if (files_target - fp).abs() < 0.004 {
                        fp = files_target;
                    }
                    self.task_files_reveal.insert(task.id, fp);
                }
                if fp > 0.001 {
                    expanded_error_h += 6.0 + files_full * fp.clamp(0.0, 1.0);
                }
            }
        }
        let (draft_nominal_h, tasks_h) = workspace_heights_with_error(
            room,
            !self.draft_collapsed,
            !self.tasks_collapsed,
            tasks_snapshot.len(),
            expanded_error_h,
        );
        // A notice lives inside the draft's upper zone; it never moves the
        // bottom-anchored task queue.
        let draft_h = (draft_nominal_h - notice_h).max(0.0);
        let draft_rect = Rect::from_min_max(pos2(x0, y), pos2(right, y + draft_h));
        self.tour_anchors.draft_area = Some(draft_rect);

        // ------------------------------------------------ draft trough (upper half)
        if draft_h > 0.0 {
            painter.rect_filled(draft_rect, CornerRadius::same(12), p.surface);
            if self.queue.is_empty() {
                let border_col = if drop_hover { p.accent } else { with_alpha(p.accent_border, if p.dark { 0.9 } else { 0.85 }) };
                draw_dashed_round_rect(&painter, draft_rect.shrink(0.75), 12.0, 6.0, 5.0, Stroke::new(1.2, border_col));
                self.draw_empty_state(ui, ctx, draft_rect, time, actions);
            } else {
                painter.rect_stroke(draft_rect, CornerRadius::same(12), Stroke::new(1.0, p.line), StrokeKind::Inside);
                self.draw_rows(ui, ctx, draft_rect, actions);
            }
        }

        // ------------------------------------------------ task queue header
        // The block grows upward from the footer: with no trough (collapsed)
        // only the 32 px header sits at the bottom. Expanding to show N cards
        // raises the header by exactly N card slots, capped by workspace_heights.
        let tasks_header_y = footer_bottom - (TASKS_HEADER_H + tasks_h);
        let tasks_header_mid = tasks_header_y + TASKS_HEADER_H / 2.0;
        let ttitle = painter.text(pos2(x0 + 16.0, tasks_header_mid), Align2::LEFT_CENTER, tr(lang, "tasks_section_title"), theme::font_semibold(theme::scale::HEADING), p.text);
        let tasks_toggle_rect = Rect::from_min_max(pos2(x0 - 4.0, tasks_header_y), pos2(ttitle.right() + 8.0, tasks_header_y + TASKS_HEADER_H));
        let tasks_toggle = ui
            .interact(tasks_toggle_rect, Id::new("tasks_toggle"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        a11y::disclosure(&tasks_toggle, ui.is_enabled(), !self.tasks_collapsed, tr(lang, "tasks_section_title"));
        let tasks_chev = Rect::from_center_size(pos2(x0 + 5.0, tasks_header_mid), Vec2::splat(10.0));
        if self.tasks_collapsed {
            icons::chevron_down(&painter, tasks_chev, if tasks_toggle.hovered() { p.text } else { p.muted }, 1.6);
        } else {
            icons::chevron_up(&painter, tasks_chev, if tasks_toggle.hovered() { p.text } else { p.muted }, 1.6);
        }
        if tasks_toggle.clicked() || a11y::disclosure_action(ui, &tasks_toggle, ui.is_enabled(), !self.tasks_collapsed) {
            actions.push(Action::ToggleTasksCollapsed);
        }
        let tasks_tip = if self.tasks_collapsed { tr(lang, "expand_section") } else { tr(lang, "collapse_section") };
        let _ = tasks_toggle.on_hover_text(tasks_tip);

        // Master checkbox (tri-state). It only speaks for unfinished tasks;
        // completed cards keep their slot but are no longer selectable work.
        let active_total = tasks_snapshot.iter().filter(|t| !t.state.is_completed()).count();
        let all_checked = active_total > 0 && tasks_snapshot.iter().filter(|t| !t.state.is_completed()).all(|t| t.checked);
        let any_checked = tasks_snapshot.iter().any(|t| !t.state.is_completed() && t.checked);
        let cb = Rect::from_center_size(pos2(ttitle.right() + 22.0, tasks_header_mid), Vec2::splat(16.0));
        let master = ui.interact(cb.expand(5.0), Id::new("tasks_master_check"), if busy || active_total == 0 { Sense::hover() } else { Sense::click() });
        a11y::tri_state_checkbox(
            &master,
            !busy && active_total > 0 && ui.is_enabled(),
            all_checked,
            any_checked && !all_checked,
            tr(lang, "a11y_select_all_tasks"),
        );
        let mc_active = all_checked || any_checked;
        painter.rect_filled(cb, CornerRadius::same(4), if all_checked { p.accent } else if any_checked { p.accent_tint } else { p.well });
        painter.rect_stroke(cb, CornerRadius::same(4), Stroke::new(1.0, if mc_active { p.accent_border } else { p.line_strong }), StrokeKind::Inside);
        if all_checked {
            icons::check(&painter, cb.shrink(2.0), p.on_accent, 1.8);
        } else if any_checked {
            painter.hline(egui::Rangef::new(cb.left() + 4.0, cb.right() - 4.0), cb.center().y, Stroke::new(1.6, p.accent_text));
        }
        if master.has_focus() && !busy && active_total > 0 {
            painter.rect_stroke(cb.expand(2.0), CornerRadius::same(6), Stroke::new(1.5, p.accent), StrokeKind::Inside);
        }
        if clicked_or_key(ui, &master, !busy && active_total > 0) {
            actions.push(Action::SetAllTasksChecked(!all_checked));
        }
        let stats = tf(
            lang,
            "tasks_checked_stats",
            &[("checked", &self.tasks.checked_count().to_string()), ("total", &active_total.to_string())],
        );
        let stats_rect = painter.text(pos2(cb.right() + 8.0, tasks_header_mid), Align2::LEFT_CENTER, stats, theme::font(theme::scale::CAPTION), p.faint);

        // Right side: clear tasks + concurrency stepper.
        let mut rx = right;
        if !tasks_snapshot.is_empty() {
            let clear_label = tr(lang, "clear_tasks");
            let cw = self.measure_button(ui, clear_label, Some(Icon::Trash), btn_font.clone(), 10.0);
            let crect = Rect::from_min_size(pos2(rx - cw, tasks_header_mid - 13.0), vec2(cw, 26.0));
            rx -= cw + 6.0;
            let (cr, cc) = self.button(ui, crect, Id::new("btn_clear_tasks"), clear_label, Some(Icon::Trash), BtnKind::Ghost, !busy, btn_font.clone(), 7);
            let _ = cr.on_hover_text(if busy { tr(lang, "task_locked_tip") } else { tr(lang, "clear_tasks_tip") });
            if cc {
                actions.push(Action::ClearTasks);
            }
        }
        let compact_stepper = w < 720.0;
        let stepper_label = if compact_stepper { tr(lang, "parallel_short") } else { tr(lang, "parallel") };
        let unit = if compact_stepper { "" } else { tr(lang, "parallel_unit") };
        let lf = theme::font(theme::scale::CAPTION);
        let unit_w = if unit.is_empty() { 0.0 } else { painter.layout_no_wrap(unit.to_string(), theme::font(theme::scale::CAPTION), Color32::WHITE).size().x + 8.0 };
        let label_w = painter.layout_no_wrap(stepper_label.to_string(), lf.clone(), Color32::WHITE).size().x;
        let stepper_w = 92.0f32;
        let total_stepper = label_w + 8.0 + stepper_w + unit_w;
        let sx = rx - total_stepper;
        // Invert flips every unfinished task's selection at once (completed
        // cards stay terminal). It sits beside the live selected count and is
        // simply omitted if a very narrow workspace leaves no room for it.
        if active_total > 0 {
            let inv_label = tr(lang, "invert_selection");
            let inv_font = theme::font(theme::scale::CAPTION);
            let inv_w = self.measure_button(ui, inv_label, None, inv_font.clone(), 7.0);
            let inv_rect = Rect::from_min_size(pos2(stats_rect.right() + 10.0, tasks_header_mid - 11.0), vec2(inv_w, 22.0));
            if inv_rect.right() <= sx - 14.0 {
                let (ir, ic) = self.button(ui, inv_rect, Id::new("btn_invert_tasks"), inv_label, None, BtnKind::Ghost, !busy, inv_font, 7);
                let _ = ir.on_hover_text(if busy { tr(lang, "task_locked_tip") } else { tr(lang, "invert_tasks_tip") });
                if ic && !busy {
                    actions.push(Action::InvertTasksChecked);
                }
            }
        }
        painter.text(pos2(sx, tasks_header_mid), Align2::LEFT_CENTER, stepper_label, lf, p.muted);
        let stepper = Rect::from_min_size(pos2(sx + label_w + 8.0, tasks_header_mid - 13.0), vec2(stepper_w, 26.0));
        painter.rect_filled(stepper, CornerRadius::same(8), p.well);
        painter.rect_stroke(stepper, CornerRadius::same(8), Stroke::new(1.0, p.line), StrokeKind::Inside);
        painter.vline(stepper.left() + 29.0, egui::Rangef::new(stepper.top() + 5.0, stepper.bottom() - 5.0), Stroke::new(1.0, p.line));
        painter.vline(stepper.right() - 29.0, egui::Rangef::new(stepper.top() + 5.0, stepper.bottom() - 5.0), Stroke::new(1.0, p.line));
        let minus_r = Rect::from_min_max(stepper.min, pos2(stepper.left() + 29.0, stepper.bottom()));
        let plus_r = Rect::from_min_max(pos2(stepper.right() - 29.0, stepper.top()), stepper.max);
        let can_conc = !busy;
        let can_minus = can_conc && self.concurrency > 1;
        let can_plus = can_conc && self.concurrency < 16;
        let mr = ui.interact(minus_r, Id::new("conc_minus"), if can_minus { Sense::click() } else { Sense::hover() });
        let pr = ui.interact(plus_r, Id::new("conc_plus"), if can_plus { Sense::click() } else { Sense::hover() });
        a11y::button(&mr, can_minus && ui.is_enabled(), tr(lang, "a11y_decrease_concurrency"));
        a11y::button(&pr, can_plus && ui.is_enabled(), tr(lang, "a11y_increase_concurrency"));
        icons::minus(&painter, Rect::from_center_size(minus_r.center(), Vec2::splat(11.0)), if can_minus { if mr.hovered() { p.accent_text } else { p.text } } else { p.disabled }, 1.6);
        icons::plus(&painter, Rect::from_center_size(plus_r.center(), Vec2::splat(11.0)), if can_plus { if pr.hovered() { p.accent_text } else { p.text } } else { p.disabled }, 1.6);
        painter.text(stepper.center(), Align2::CENTER_CENTER, self.concurrency.to_string(), theme::font(theme::scale::BODY), if can_conc { p.text } else { p.muted });
        if mr.has_focus() && can_minus {
            painter.rect_stroke(minus_r.expand(1.0), CornerRadius::same(7), Stroke::new(1.5, p.accent), StrokeKind::Inside);
        }
        if pr.has_focus() && can_plus {
            painter.rect_stroke(plus_r.expand(1.0), CornerRadius::same(7), Stroke::new(1.5, p.accent), StrokeKind::Inside);
        }
        if clicked_or_key(ui, &mr, can_minus) {
            actions.push(Action::StepConcurrency(-1));
        }
        if clicked_or_key(ui, &pr, can_plus) {
            actions.push(Action::StepConcurrency(1));
        }
        if !unit.is_empty() {
            painter.text(pos2(stepper.right() + 8.0, tasks_header_mid), Align2::LEFT_CENTER, unit, theme::font(theme::scale::CAPTION), p.muted);
        }
        // ------------------------------------------------ task trough (lower half, bottom-anchored)
        // There is deliberately no separate completed list: finished tasks
        // keep their cards in this trough and carry their status in place.
        if tasks_h > 0.0 {
            let trough_top = tasks_header_y + TASKS_HEADER_H;
            let tasks_rect = Rect::from_min_max(pos2(x0, trough_top), pos2(right, trough_top + tasks_h));
            painter.rect_filled(tasks_rect, CornerRadius::same(12), p.surface);
            painter.rect_stroke(tasks_rect, CornerRadius::same(12), Stroke::new(1.0, p.line), StrokeKind::Inside);
            if tasks_snapshot.is_empty() {
                painter.text(tasks_rect.center(), Align2::CENTER_CENTER, tr(lang, "tasks_empty"), theme::font(theme::scale::CAPTION), p.faint);
            } else {
                self.draw_task_cards(ui, ctx, tasks_rect, &tasks_snapshot, busy, actions);
            }
        }

        if self.task_menu_open {
            if let Some(anchor) = task_menu_anchor {
                self.draw_task_kind_menu(ctx, anchor, actions);
            }
        }
    }

    fn draw_task_cards(&mut self, ui: &mut Ui, ctx: &egui::Context, list_rect: Rect, tasks: &[Task], busy: bool, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let inner = list_rect.shrink2(vec2(1.0, 2.0));
        let inner_w = inner.width();
        let input_allowed = !self.modal_blocks_list_shortcuts();
        let scroll_to = self.scroll_task_to.take();
        let mut card_rects: Vec<(u64, Rect)> = Vec::new();
        let mut egui_focused_card: Option<u64> = None;
        let dragging = self.drag_task;

        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ScrollArea::vertical().id_salt("task_cards_scroll").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_width(inner_w);
                for task in tasks {
                    let painter = ui.painter().clone();
                    let width = inner_w;
                    let id = task.id;
                    let is_running = matches!(task.state, TaskState::Running) || self.batch.as_ref().map(|b| b.task_id == id).unwrap_or(false);
                    let is_completed = task.state.is_completed();
                    let is_editing = self.editing.as_ref().map(|e| e.task_id == id).unwrap_or(false);
                    let expanding = self.task_enter.filter(|(eid, _)| *eid == id).map(|(_, at)| at.elapsed().as_secs_f32());
                    let enter_progress = match expanding {
                        Some(elapsed) => (elapsed / 0.30).clamp(0.0, 1.0),
                        None => 1.0,
                    };
                    let back = {
                        let x = enter_progress - 1.0;
                        1.0 + 2.70158 * x * x * x + 1.70158 * x * x
                    };
                    let failed_files = self.task_failed_files(id, is_running);
                    let selected_failed = if self.task_error_open == Some(id) {
                        failed_files.iter().find(|f| Some(f.id) == self.selected_failed_input).or_else(|| failed_files.first()).cloned()
                    } else {
                        None
                    };
                    let error_w = (width - 36.0).max(80.0);
                    // Measure the full panel even while it is folded so opening
                    // and closing can glide through intermediate heights.
                    let error_h_full = selected_failed
                        .as_ref()
                        .map(|f| self.task_error_panel_height(&painter, f, &failed_files, error_w))
                        .unwrap_or(0.0);
                    // draw_queue already advanced this task's reveal clock
                    // before it measured the trough for this frame.
                    let error_p = self.error_reveal.get(&id).copied().unwrap_or(0.0);
                    let reveal_h = error_h_full * error_p.clamp(0.0, 1.0);
                    let error_extra = if reveal_h > 0.01 { 6.0 + reveal_h } else { 0.0 };
                    let files_p = self.task_files_reveal.get(&id).copied().unwrap_or(0.0);
                    let files_full = if files_p > 0.001 { self.task_files_drawer_height(task) } else { 0.0 };
                    let files_reveal_h = files_full * files_p.clamp(0.0, 1.0);
                    let files_extra = if files_reveal_h > 0.01 { 6.0 + files_reveal_h } else { 0.0 };
                    let base_h = if enter_progress < 1.0 { (TASK_CARD_H * back.max(0.0)).clamp(8.0, TASK_CARD_H * 1.04) } else { TASK_CARD_H };
                    let card_h = base_h + if enter_progress >= 1.0 { error_extra.max(files_extra) } else { 0.0 };
                    let (rect, resp) = ui.allocate_exact_size(vec2(width, card_h), Sense::click());
                    let task_a11y_name = Self::task_display_name(task, lang);
                    // The right-hand status is painted, so give assistive technology
                    // the same live outcome/progress plus the frozen recipe as the
                    // item's description. It is recomputed every frame from the same
                    // task/batch state that paints the badge.
                    let task_a11y_status = if is_running {
                        let (pct, paused_now) = self
                            .batch
                            .as_ref()
                            .filter(|b| b.task_id == id)
                            .map(|b| {
                                let total = b.total.max(1) as f32;
                                let sum: f32 = b.displayed.iter().map(|v| *v as f32).sum();
                                (((sum / total).clamp(0.0, 1.0) * 100.0).floor() as i64, self.lifecycle == Lifecycle::Paused)
                            })
                            .unwrap_or((0, false));
                        format!("{} · {pct}%", tr(lang, if paused_now { "paused" } else { "a11y_task_running" }))
                    } else if is_editing {
                        tr(lang, "editing_badge").to_string()
                    } else if is_completed {
                        let (done, failed) = task.state.completion_counts().unwrap_or((0, 0));
                        if failed == 0 && done > 0 {
                            tr(lang, "task_status_done").to_string()
                        } else {
                            tr(lang, if done == 0 { "task_status_failed" } else { "task_status_partial" }).to_string()
                        }
                    } else if task.state.is_interrupted() {
                        tr(lang, "task_status_interrupted").to_string()
                    } else if busy && task.checked {
                        tr(lang, "task_status_future").to_string()
                    } else if !task.checked {
                        tr(lang, "task_status_unchecked").to_string()
                    } else {
                        tr(lang, "task_status_queued").to_string()
                    };
                    // Put the live status in the item's own name so it is visible to
                    // every UIA client, not only those that read FullDescription.
                    a11y::list_item(
                        &resp,
                        input_allowed && ui.is_enabled(),
                        self.task_focus == Some(id),
                        format!("{task_a11y_name} — {task_a11y_status}"),
                    );
                    a11y::describe(&resp, self.task_summary_with_inputs(&task.params, task.inputs.len()));
                    if scroll_to == Some(id) {
                        ui.scroll_to_rect(rect, None);
                        self.scroll_task_to = None;
                    }
                    card_rects.push((id, rect));
                    let click_allowed = input_allowed && enter_progress >= 1.0;
                    let resp = if click_allowed { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
                    let hovered = resp.hovered() && enter_progress >= 1.0;
                    let cy = rect.top() + TASK_CARD_H / 2.0;
                    // New rows unfold with a soft overshoot while their content
                    // fades in against the queue surface.
                    let mut painter = painter.clone();
                    if enter_progress < 1.0 {
                        let f = (enter_progress / 0.70).clamp(0.0, 1.0);
                        painter.multiply_opacity(f * f * (3.0 - 2.0 * f));
                    }
                    let alert_dx = self.task_alerts.get(&id).map(|at| failure_shake_dx(at.elapsed().as_secs_f32())).unwrap_or(0.0);
                    let card_has_focus = resp.has_focus() && click_allowed;
                    if card_has_focus {
                        egui_focused_card = Some(id);
                    }

                    // Background and editing / flash borders.
                    let card_bg = Rect::from_min_max(pos2(rect.left() + 5.0, rect.top() + 2.0), pos2(rect.right() - 5.0, rect.top() + TASK_CARD_H - 2.0));
                    if is_editing {
                        painter.rect_filled(card_bg, CornerRadius::same(10), p.accent_tint);
                        painter.rect_stroke(card_bg, CornerRadius::same(10), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    } else if hovered {
                        painter.rect_filled(card_bg, CornerRadius::same(10), p.row_hover);
                    }
                    if card_has_focus {
                        painter.rect_stroke(card_bg.expand(1.0), CornerRadius::same(10), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    if let Some((fid, at)) = self.task_flash {
                        if fid == id {
                            let age = at.elapsed().as_secs_f32();
                            let alpha = (1.0 - (age / 0.7).clamp(0.0, 1.0)) * 0.8;
                            if alpha > 0.01 {
                                painter.rect_stroke(card_bg, CornerRadius::same(10), Stroke::new(1.5, with_alpha(p.accent, alpha)), StrokeKind::Inside);
                            }
                        }
                    }
                    if !is_editing && self.editing.is_some() {
                        // Other cards dim slightly while one snapshot is edited.
                        painter.rect_filled(card_bg, CornerRadius::same(10), with_alpha(p.surface, 0.45));
                    }
                    if id != tasks.last().map(|t| t.id).unwrap_or(0) {
                        let sep = Rect::from_min_max(pos2(rect.left() + 12.0, rect.bottom() - 0.5), pos2(rect.right() - 12.0, rect.bottom() + 0.5));
                        painter.rect_filled(sep, CornerRadius::ZERO, p.line);
                    }

                    // Checkbox. A completed task keeps a success check in place
                    // but is no longer selectable for another Start; editing
                    // its snapshot is the explicit way to run it again.
                    let cb = Rect::from_center_size(pos2(rect.left() + 24.0, cy), Vec2::splat(17.0));
                    let cb_selectable = !busy && click_allowed && !is_completed;
                    let mut cb_resp = ui.interact(cb.expand(5.0), Id::new(("task_cb", id)), if cb_selectable { Sense::click() } else { Sense::hover() });
                    if !is_completed {
                        a11y::checkbox(&cb_resp, cb_selectable && ui.is_enabled(), task.checked, &task_a11y_name);
                    }
                    if cb_selectable {
                        cb_resp = cb_resp.on_hover_cursor(CursorIcon::PointingHand);
                    }
                    if is_completed {
                        // Terminal cards use a static outcome mark; drop any
                        // in-flight selection tick so it cannot hold the clock.
                        self.task_check_anim.remove(&id);
                        let (_, failed) = task.state.completion_counts().unwrap_or((0, 0));
                        if failed == 0 {
                            painter.rect_filled(cb, CornerRadius::same(4), p.success_tint);
                            painter.rect_stroke(cb, CornerRadius::same(4), Stroke::new(1.0, p.success_border), StrokeKind::Inside);
                            icons::check(&painter, cb.shrink(2.5), p.success, 1.9);
                        } else {
                            // Failure keeps the coral signal even though the task is terminal.
                            painter.rect_filled(cb, CornerRadius::same(4), p.danger_tint);
                            painter.rect_stroke(cb, CornerRadius::same(4), Stroke::new(1.0, p.danger_border), StrokeKind::Inside);
                            icons::warning(&painter, cb.shrink(2.0).translate(vec2(alert_dx * 0.55, 0.0)), p.danger, 1.3);
                        }
                    } else {
                        // The fill and drawn tick ease together, and retract in
                        // reverse when the task is unchecked.
                        let check_target = if task.checked { 1.0 } else { 0.0 };
                        let check_p = {
                            let v = self.task_check_anim.entry(id).or_insert(check_target);
                            let k = 1.0 - (-self.frame_dt.clamp(0.0, 0.1) * 20.0).exp();
                            *v += (check_target - *v) * k;
                            if (check_target - *v).abs() < 0.004 {
                                *v = check_target;
                            }
                            *v
                        };
                        let fill = icons::lerp_color(p.well, p.accent, check_p);
                        let border = icons::lerp_color(p.line_strong, p.accent, check_p);
                        painter.rect_filled(cb, CornerRadius::same(4), fill);
                        painter.rect_stroke(cb, CornerRadius::same(4), Stroke::new(1.0, border), StrokeKind::Inside);
                        icons::check_partial(&painter, cb.shrink(2.5), p.on_accent, 1.8, check_p);
                        if cb_resp.has_focus() {
                            painter.rect_stroke(cb.expand(2.0), CornerRadius::same(6), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                        }
                        if clicked_or_key(ui, &cb_resp, cb_selectable) {
                            actions.push(Action::ToggleTaskChecked(id));
                        }
                    }

                    // Drag grip.
                    let grip = Rect::from_center_size(pos2(rect.left() + 46.0, cy), Vec2::splat(14.0));
                    let mut grip_resp = ui.interact(grip.expand(5.0), Id::new(("task_grip", id)), if busy || !click_allowed { Sense::hover() } else { Sense::drag() });
                    // Pointer-only drag handle: do not publish an unnamed drag node.
                    // Reordering keeps its keyboard path on the focused card.
                    a11y::hidden(&grip_resp);
                    if !busy && click_allowed {
                        grip_resp = grip_resp.on_hover_cursor(CursorIcon::Grab);
                    }
                    icons::grip(&painter, grip, if hovered && !busy { p.muted } else { p.faint }, 1.0);
                    if !busy && click_allowed && grip_resp.drag_started() {
                        self.drag_task = Some(id);
                        self.drag_insert = None;
                        self.task_focus = Some(id);
                    }
                    if let Some(drag_id) = dragging {
                        if drag_id == id && ctx.input(|i| i.pointer.primary_down()) {
                            // Draw a subtle lifted outline under the pointer lane.
                            painter.rect_stroke(card_bg, CornerRadius::same(10), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                        }
                    }

                    // Kind badge.
                    let badge_font = theme::font(theme::scale::MICRO);
                    let kind_label = tr(lang, task.kind().label_key());
                    let bw = painter.layout_no_wrap(kind_label.to_string(), badge_font.clone(), Color32::WHITE).size().x + 14.0;
                    let badge = Rect::from_min_size(pos2(rect.left() + 62.0, cy - 10.0), vec2(bw, 20.0));
                    painter.rect_filled(badge, CornerRadius::same(5), p.raised);
                    painter.rect_stroke(badge, CornerRadius::same(5), Stroke::new(1.0, p.line_strong), StrokeKind::Inside);
                    painter.text(badge.center(), Align2::CENTER_CENTER, kind_label, badge_font, p.text);
                    let head_x = badge.right() + 8.0;

                    // Name and right-side status. Extra width reserves a
                    // visible Edit action on non-running cards.
                    let right_w = 176.0f32;
                    let name_font = theme::font_semibold(theme::scale::BODY);
                    let name_w = (rect.right() - 18.0 - right_w - head_x).max(60.0);
                    let name_y = rect.top() + 17.0;
                    let (first_name, extra_files) = Self::task_display_parts(task, lang);
                    match extra_files {
                        Some(extra) => {
                            // Two measured parts, not one concatenated string:
                            // the additional-file count is reserved in full and
                            // never elided. Only the first filename yields to
                            // the width, ending in an ellipsis before the count.
                            let extra_font = theme::font(theme::scale::CAPTION);
                            let extra_gap = 7.0f32;
                            let fit = self.fit_task_name(
                                &painter,
                                &first_name,
                                &extra,
                                &name_font,
                                &extra_font,
                                extra_gap,
                                name_w,
                            );
                            painter.text(pos2(head_x, name_y), Align2::LEFT_CENTER, &fit.first, name_font, p.text);
                            let extra_x = if fit.first.is_empty() { head_x } else { head_x + fit.first_w + extra_gap };
                            painter.text(pos2(extra_x, name_y), Align2::LEFT_CENTER, extra, extra_font, p.muted);
                        }
                        None => {
                            let shown_name = self.elide(&painter, &first_name, &name_font, name_w);
                            painter.text(pos2(head_x, name_y), Align2::LEFT_CENTER, shown_name, name_font, p.text);
                        }
                    }

                    // Second line: parameter summary + modifier chips.
                    let summary_font = theme::font(theme::scale::CAPTION);
                    let chip_font = theme::font(theme::scale::MICRO);
                    let mut chip_boxes: Vec<(String, f32)> = Vec::new();
                    let mut chip_total = 0.0f32;
                    for label in self.task_chips(task) {
                        let cw = painter.layout_no_wrap(label.clone(), chip_font.clone(), Color32::WHITE).size().x + 16.0;
                        let next = chip_total + if chip_boxes.is_empty() { 0.0 } else { 6.0 } + cw;
                        if next <= (name_w - 80.0).max(0.0) {
                            chip_total = next;
                            chip_boxes.push((label, cw));
                        }
                    }
                    let summary = self.task_summary_with_inputs(&task.params, task.inputs.len());
                    let sum_w = name_w - if chip_total > 0.0 { chip_total + 10.0 } else { 0.0 };
                    let shown_sum = self.elide(&painter, &summary, &summary_font, sum_w);
                    painter.text(pos2(head_x, rect.top() + 37.0), Align2::LEFT_CENTER, shown_sum, summary_font, p.faint);
                    let mut chip_x = head_x + name_w - chip_total;
                    for (label, cw) in &chip_boxes {
                        let chip = Rect::from_min_size(pos2(chip_x, rect.top() + 37.0 - 9.5), vec2(*cw, 19.0));
                        painter.rect_filled(chip, CornerRadius::same(10), p.accent_tint);
                        painter.rect_stroke(chip, CornerRadius::same(10), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                        painter.text(chip.center(), Align2::CENTER_CENTER, label, chip_font.clone(), p.accent_text);
                        chip_x += *cw + 6.0;
                    }

                    // Right status column: live progress while running; once a task
                    // finishes, its outcome is marked right here on the same card.
                    let rx_right = rect.right() - 16.0;
                    let show_edit_btn = !is_running && click_allowed;
                    let edit_rect = Rect::from_min_size(pos2(rx_right - 44.0, rect.top() + 4.0), vec2(44.0, 26.0));
                    let status_right = if show_edit_btn { edit_rect.left() - 8.0 } else { rx_right };
                    if show_edit_btn {
                        let edit_label = tr(lang, "btn_edit_short");
                        if self.button(ui, edit_rect, Id::new(("task_edit_btn", id)), edit_label, None, BtnKind::Ghost, true, theme::font(theme::scale::CAPTION), 6).1 {
                            actions.push(Action::BeginEditTask(id));
                        }
                    }
                    let failed_count = self.task_failed_count(id, is_running);
                    if is_running {
                        let (pct, paused_now) = self
                            .batch
                            .as_ref()
                            .filter(|b| b.task_id == id)
                            .map(|b| {
                                let total = b.total.max(1) as f32;
                                let sum: f32 = b.displayed.iter().map(|v| *v as f32).sum();
                                ((sum / total).clamp(0.0, 1.0) * 100.0).floor() as i64
                            })
                            .map(|p| (p, self.lifecycle == Lifecycle::Paused))
                            .unwrap_or((0, false));
                        let pct_text = format!("{pct}%");
                        let pf = theme::font_readout(theme::scale::BODY);
                        painter.text(pos2(status_right, rect.top() + 17.0), Align2::RIGHT_CENTER, pct_text, pf, if paused_now { p.muted } else { p.accent_text });
                        let track = Rect::from_min_size(pos2(status_right - 92.0, rect.top() + 35.0), vec2(92.0, 4.0));
                        painter.rect_filled(track, CornerRadius::same(2), if p.dark { p.well } else { p.line });
                        let frac = (pct as f32 / 100.0).clamp(0.0, 1.0);
                        if frac > 0.0 {
                            let fill = Rect::from_min_size(track.min, vec2(track.width() * frac, track.height()));
                            painter.rect_filled(fill, CornerRadius::same(2), if paused_now { p.muted } else { p.accent });
                        }
                    } else if is_editing {
                        let sf = theme::font(theme::scale::CAPTION);
                        let y_status = if failed_count > 0 { rect.top() + 17.0 } else { cy };
                        let shown = self.elide(&painter, tr(lang, "editing_badge"), &sf, 108.0);
                        painter.text(pos2(status_right, y_status), Align2::RIGHT_CENTER, shown, sf, p.accent_text);
                    } else if is_completed {
                        let (done, failed) = task.state.completion_counts().unwrap_or((0, 0));
                        let sf = theme::font(theme::scale::CAPTION);
                        if failed == 0 && done > 0 {
                            // Green check + word: kept work reads as completed at a glance.
                            let label = tr(lang, "task_status_done");
                            let tw = painter.layout_no_wrap(label.to_string(), sf.clone(), Color32::WHITE).size().x;
                            let left = status_right - (13.0 + 5.0 + tw);
                            icons::check(&painter, Rect::from_center_size(pos2(left + 6.0, cy), Vec2::splat(12.0)), p.success, 1.9);
                            painter.text(pos2(status_right, cy), Align2::RIGHT_CENTER, label, sf, p.success);
                        } else {
                            // Failure stays coral; the count chip below opens the reason.
                            let label = if done == 0 { tr(lang, "task_status_failed") } else { tr(lang, "task_status_partial") };
                            painter.text(pos2(status_right, rect.top() + 17.0), Align2::RIGHT_CENTER, label, sf, p.danger);
                        }
                    } else {
                        let (label, col) = if task.state.is_interrupted() {
                            (tr(lang, "task_status_interrupted"), p.text)
                        } else if busy && task.checked {
                            (tr(lang, "task_status_future"), p.accent_text)
                        } else if !task.checked {
                            (tr(lang, "task_status_unchecked"), p.faint)
                        } else {
                            (tr(lang, "task_status_queued"), p.muted)
                        };
                        let sf = theme::font(theme::scale::CAPTION);
                        let shown = self.elide(&painter, label, &sf, 108.0);
                        let y_status = if failed_count > 0 { rect.top() + 17.0 } else { cy };
                        painter.text(pos2(status_right, y_status), Align2::RIGHT_CENTER, shown, sf, col);
                    }
                    // Visible per-file detail toggle: every task exposes its
                    // file-by-file progress and published paths without logs.
                    let files_label = tr(lang, "btn_task_files");
                    let flf = theme::font(theme::scale::MICRO);
                    let flw = self.measure_button(ui, files_label, None, flf.clone(), 6.0);
                    let files_btn_right = if failed_count > 0 {
                        let flabel = tf(lang, "task_failed_count", &[("n", &failed_count.to_string())]);
                        let cw = painter.layout_no_wrap(flabel, flf.clone(), Color32::WHITE).size().x + 26.0;
                        rx_right - cw - 6.0
                    } else {
                        rx_right
                    };
                    let files_btn = Rect::from_min_size(pos2(files_btn_right - flw, rect.top() + TASK_CARD_H - 24.0), vec2(flw, 20.0));
                    if self
                        .button_ex(
                            ui,
                            files_btn,
                            Id::new(("task_files_btn", id)),
                            files_label,
                            None,
                            BtnKind::Ghost,
                            true,
                            flf,
                            5,
                            ButtonSemantic::Disclosure(self.task_files_open == Some(id)),
                        )
                        .1
                    {
                        actions.push(Action::ToggleTaskFiles(id));
                    }
                    // Failures stay actionable in place: running, interrupted and
                    // completed cards all expose the count chip when they own one.
                    if failed_count > 0 {
                        let label = tf(lang, "task_failed_count", &[("n", &failed_count.to_string())]);
                        let ff = theme::font(theme::scale::MICRO);
                        let fw = painter.layout_no_wrap(label.clone(), ff.clone(), Color32::WHITE).size().x + 26.0;
                        let fr = Rect::from_min_size(pos2(rx_right - fw, rect.top() + TASK_CARD_H - 24.0), vec2(fw, 20.0))
                            .translate(vec2(alert_dx, 0.0));
                        let cr = ui.interact(fr, Id::new(("task_err_chip", id)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                        a11y::button(&cr, ui.is_enabled(), &label);
                        if cr.hovered() {
                            painter.rect_filled(fr.expand(1.0), CornerRadius::same(6), with_alpha(p.danger, 0.12));
                        }
                        painter.rect_filled(fr, CornerRadius::same(5), p.danger_tint);
                        painter.rect_stroke(fr, CornerRadius::same(5), Stroke::new(1.0, p.danger_border), StrokeKind::Inside);
                        icons::warning(&painter, Rect::from_center_size(pos2(fr.left() + 11.0, fr.center().y), Vec2::splat(11.0)), p.danger, 1.3);
                        painter.text(pos2(fr.left() + 20.0, fr.center().y), Align2::LEFT_CENTER, label, ff, p.danger);
                        if cr.clicked() {
                            actions.push(Action::ToggleTaskError(id));
                        }
                        let _ = cr.on_hover_text(tr(lang, "failed_detail"));
                    }

                    // Card interaction: single click focuses only. Double-click
                    // opens this task's own output folder; it never enters
                    // snapshot editing. Editing is entered explicitly via the
                    // right-click menu, F2, or while already editing the
                    // sidebar update/cancel controls remain available.
                    if resp.double_clicked() && click_allowed {
                        actions.push(Action::TaskCardDoubleClicked(id));
                    } else if resp.clicked() && click_allowed {
                        self.task_focus = Some(id);
                    }
                    if resp.secondary_clicked() && click_allowed {
                        self.task_focus = Some(id);
                    }
                    let l_edit = tr(lang, "menu_edit_snapshot").to_string();
                    let l_front = tr(lang, "menu_move_front").to_string();
                    let l_back = tr(lang, "menu_move_back").to_string();
                    let l_remove = tr(lang, "menu_remove_task").to_string();
                    let l_err = tr(lang, "failed_detail").to_string();
                    let l_output = tr(lang, "show_output").to_string();
                    let l_rerun_failed = tr(lang, "menu_rerun_failed_new").to_string();
                    let has_output = self
                        .task_results
                        .get(&id)
                        .map(|files| {
                            files.iter().any(|f| matches!(&f.status, RowStatus::Done { final_path } if !final_path.is_empty()))
                        })
                        .unwrap_or(false);
                    let _ = resp.context_menu(|ui| {
                        ui.set_min_width(200.0);
                        if ui.add_enabled(!busy, egui::Button::new(&l_edit)).clicked() {
                            actions.push(Action::BeginEditTask(id));
                            ui.close();
                        }
                        // Error details only exist for a failed file. Healthy
                        // tasks omit the entry entirely instead of offering a
                        // dead click target that looks like a normal action.
                        if !failed_files.is_empty() && ui.button(&l_err).clicked() {
                            actions.push(Action::ToggleTaskError(id));
                            ui.close();
                        }
                        if !failed_files.is_empty() && !busy && ui.add_enabled(!busy, egui::Button::new(&l_rerun_failed)).clicked() {
                            actions.push(Action::RerunFailedAsNewTask(id));
                            ui.close();
                        }
                        if has_output && ui.button(&l_output).clicked() {
                            actions.push(Action::RevealTaskOutput(id));
                            ui.close();
                        }
                        ui.separator();
                        if ui.add_enabled(!busy, egui::Button::new(&l_front)).clicked() {
                            actions.push(Action::MoveTask(id, 0));
                            ui.close();
                        }
                        if ui.add_enabled(!busy, egui::Button::new(&l_back)).clicked() {
                            actions.push(Action::MoveTask(id, usize::MAX));
                            ui.close();
                        }
                        ui.separator();
                        // A sealed task may combine unrelated folders. There is
                        // deliberately no "open source folder" here; the draft
                        // list and output-menu entries keep their explicit nouns.
                        if ui.add_enabled(!busy, egui::Button::new(&l_remove)).clicked() {
                            actions.push(Action::RemoveTask(id));
                            ui.close();
                        }
                    });

                    if reveal_h > 0.01 {
                        if let Some(file) = selected_failed.as_ref() {
                            let panel = Rect::from_min_size(pos2(rect.left() + 18.0, rect.top() + TASK_CARD_H + 2.0), vec2(error_w, error_h_full));
                            let clip = Rect::from_min_max(panel.min, pos2(panel.max.x, panel.min.y + reveal_h));
                            self.draw_task_error_panel(ui, panel, clip, id, file, &failed_files, actions);
                        }
                    } else if files_reveal_h > 0.01 {
                        let panel = Rect::from_min_size(pos2(rect.left() + 18.0, rect.top() + TASK_CARD_H + 2.0), vec2(error_w, files_full));
                        let clip = Rect::from_min_max(panel.min, pos2(panel.max.x, panel.min.y + files_reveal_h));
                        self.draw_task_files_drawer(ui, panel, clip, task, actions);
                    }
                }
                ui.add_space(6.0);
            });
        });

        // Drag reorder: compute the insertion gap from pointer position and
        // commit once on release. Insertion line is drawn in amber.
        if let Some(drag_id) = self.drag_task {
            if let Some(pointer) = ctx.input(|i| i.pointer.interact_pos()) {
                let mut insert = card_rects.len();
                for (i, (_, r)) in card_rects.iter().enumerate() {
                    if pointer.y < r.center().y {
                        insert = i;
                        break;
                    }
                }
                self.drag_insert = Some(insert);
                let painter = ui.painter();
                let line_y = if insert < card_rects.len() {
                    card_rects[insert].1.top() - 1.0
                } else {
                    card_rects.last().map(|(_, r)| r.bottom() + 1.0).unwrap_or(list_rect.top())
                };
                painter.hline(egui::Rangef::new(list_rect.left() + 16.0, list_rect.right() - 16.0), line_y, Stroke::new(2.0, p.accent));
            }
            if ctx.input(|i| i.pointer.any_released()) {
                if let Some(insert) = self.drag_insert.take() {
                    let len = card_rects.len();
                    let from = card_rects.iter().position(|(tid, _)| *tid == drag_id).unwrap_or(0);
                    let mut to = insert.min(len.saturating_sub(1));
                    if to > from {
                        // Removing the dragged card shifts the target down by one.
                        to = to.saturating_sub(1);
                    }
                    if to != from {
                        actions.push(Action::MoveTask(drag_id, to));
                    }
                }
                self.drag_task = None;
            }
        }

        // Keyboard support for the focused task card: Space toggles checked,
        // Alt+Up/Down reorders, F2 explicitly opens snapshot editing.
        if input_allowed {
            let focus_target = egui_focused_card.or(self.task_focus);
            if let Some(focus_id) = focus_target {
                if let Some(focused_task) = tasks.iter().find(|t| t.id == focus_id) {
                    let focused_completed = focused_task.state.is_completed();
                    let (space, f2, alt_up, alt_down) = ctx.input(|i| {
                        (
                            i.key_pressed(Key::Space) && !i.modifiers.alt && !i.modifiers.ctrl && !i.modifiers.command,
                            i.key_pressed(Key::F2),
                            i.modifiers.alt && i.key_pressed(Key::ArrowUp),
                            i.modifiers.alt && i.key_pressed(Key::ArrowDown),
                        )
                    });
                    if space && !busy && !focused_completed {
                        actions.push(Action::ToggleTaskChecked(focus_id));
                    }
                    if alt_up && !busy {
                        actions.push(Action::MoveTaskBy(focus_id, -1));
                    }
                    if alt_down && !busy {
                        actions.push(Action::MoveTaskBy(focus_id, 1));
                    }
                    if f2 {
                        actions.push(Action::BeginEditTask(focus_id));
                    }
                }
            }
        }
    }

    fn draw_empty_state(&mut self, ui: &mut Ui, _ctx: &egui::Context, list_rect: Rect, time: f32, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().clone();
        let center = list_rect.center();
        let l_add = tr(lang, "add_files");
        let l_folder = tr(lang, "add_folder");
        let l_list = tr(lang, "load_list");
        let empty_title = if self.draft_merge { tr(lang, "merge_draft_empty_title") } else { tr(lang, "empty_title") };
        let empty_body = if self.draft_merge { tr(lang, "merge_empty") } else { tr(lang, "empty_body") };

        // Short troughs (small window or a short upper half) keep the whole
        // call to action but drop the illustration.
        if list_rect.height() < 248.0 {
            painter.text(pos2(center.x, center.y - 27.0), Align2::CENTER_CENTER, empty_title, theme::font_semibold(theme::scale::HEADING), p.text);
            painter.text(pos2(center.x, center.y - 4.0), Align2::CENTER_CENTER, empty_body, theme::font(theme::scale::COMPACT), p.muted);
            let f_primary = theme::font(theme::scale::COMPACT);
            let f_secondary = theme::font(theme::scale::COMPACT);
            let f_ghost = theme::font(theme::scale::COMPACT);
            let w_add = self.measure_button(ui, l_add, Some(Icon::Plus), f_primary.clone(), 14.0);
            let w_folder = self.measure_button(ui, l_folder, Some(Icon::Folder), f_secondary.clone(), 12.0);
            let w_list = self.measure_button(ui, l_list, Some(Icon::List), f_ghost.clone(), 11.0);
            let gap = 8.0;
            let total = w_add + w_folder + w_list + gap * 2.0;
            let mut bx = center.x - total / 2.0;
            let by = center.y + 18.0;
            let h = 34.0;
            let r_add = Rect::from_min_size(pos2(bx, by), vec2(w_add, h));
            bx += w_add + gap;
            let r_folder = Rect::from_min_size(pos2(bx, by), vec2(w_folder, h));
            bx += w_folder + gap;
            let r_list = Rect::from_min_size(pos2(bx, by), vec2(w_list, h));
            self.tour_anchors.add_files = Some(r_add.expand(2.0).union(r_folder.expand(2.0)));
            if self.button(ui, r_add, Id::new("empty_add_files"), l_add, Some(Icon::Plus), BtnKind::Primary, true, f_primary, 10).1 {
                actions.push(Action::AddFiles);
            }
            if self.button(ui, r_folder, Id::new("empty_add_folder"), l_folder, Some(Icon::Folder), BtnKind::Secondary, true, f_secondary, 10).1 {
                actions.push(Action::AddFolder);
            }
            if self.button(ui, r_list, Id::new("empty_load_list"), l_list, Some(Icon::List), BtnKind::Ghost, true, f_ghost, 10).1 {
                actions.push(Action::LoadList);
            }
            return;
        }

        let compact = list_rect.height() < 380.0;
        let scale = if compact { 0.72 } else { 0.86 };
        let shift = if compact { 14.0 } else { 0.0 };
        icons::drop_plate(&painter, pos2(center.x, center.y - 84.0 + shift), scale, &p, time);

        painter.text(pos2(center.x, center.y - 6.0 + shift), Align2::CENTER_CENTER, empty_title, theme::font_semibold(theme::scale::TITLE), p.text);
        painter.text(pos2(center.x, center.y + 20.0 + shift), Align2::CENTER_CENTER, empty_body, theme::font(theme::scale::COMPACT), p.muted);

        // Call to action row. The three utility labels stay regular weight;
        // only the tonal fill marks the primary action.
        let f_primary = theme::font(theme::scale::BODY);
        let f_secondary = theme::font(theme::scale::BODY);
        let f_ghost = theme::font(theme::scale::BODY);
        let w_add = self.measure_button(ui, l_add, Some(Icon::Plus), f_primary.clone(), 18.0);
        let w_folder = self.measure_button(ui, l_folder, Some(Icon::Folder), f_secondary.clone(), 15.0);
        let w_list = self.measure_button(ui, l_list, Some(Icon::List), f_ghost.clone(), 13.0);
        let gap = 10.0;
        let total = w_add + w_folder + w_list + gap * 2.0;
        let mut bx = center.x - total / 2.0;
        let by = center.y + 52.0 + shift;
        let h = 40.0;
        let r_add = Rect::from_min_size(pos2(bx, by), vec2(w_add, h));
        bx += w_add + gap;
        let r_folder = Rect::from_min_size(pos2(bx, by), vec2(w_folder, h));
        bx += w_folder + gap;
        let r_list = Rect::from_min_size(pos2(bx, by), vec2(w_list, h));
        self.tour_anchors.add_files = Some(r_add.expand(2.0).union(r_folder.expand(2.0)));
        if self.button(ui, r_add, Id::new("empty_add_files"), l_add, Some(Icon::Plus), BtnKind::Primary, true, f_primary, 11).1 {
            actions.push(Action::AddFiles);
        }
        if self.button(ui, r_folder, Id::new("empty_add_folder"), l_folder, Some(Icon::Folder), BtnKind::Secondary, true, f_secondary, 11).1 {
            actions.push(Action::AddFolder);
        }
        if self.button(ui, r_list, Id::new("empty_load_list"), l_list, Some(Icon::List), BtnKind::Ghost, true, f_ghost, 11).1 {
            actions.push(Action::LoadList);
        }
        let formats_y = by + h + 26.0;
        if formats_y + 7.0 <= list_rect.bottom() {
            painter.text(
                pos2(center.x, formats_y),
                Align2::CENTER_CENTER,
                crate::naming::VIDEO_EXTS_DISPLAY,
                theme::font(theme::scale::CAPTION),
                p.faint,
            );
        }
    }

    /// The pending queue. Rows here are only ever waiting or running; a file
    /// leaves this trough the moment its outcome is known.
    fn draw_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, list_rect: Rect, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let inner = list_rect.shrink2(vec2(1.0, 2.0));
        let inner_w = inner.width();
        let n = self.queue.len();

        // Keyboard focus target for the list as a whole.
        let list_focus_id = Id::new("queue_list_focus");
        // Focus may still point at the list when a per-file dialog opens. Raw
        // keyboard handlers below must ignore it until the dialog closes.
        let input_allowed = !self.modal_blocks_list_shortcuts();
        let bg_resp = ui.interact(Rect::from_min_max(inner.min, inner.max), list_focus_id, Sense::click());
        a11y::list_box(&bg_resp, input_allowed && ui.is_enabled(), tr(lang, "a11y_file_list"));

        let scroll_to = self.scroll_to_idx.take();
        let mut row_rects: Vec<(ItemId, Rect)> = Vec::new();

        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ScrollArea::vertical().id_salt("queue_rows_scroll").auto_shrink([false, false]).show(ui, |ui| {
                // Rows butt against each other at exactly ROW_H; the global
                // 6 px item spacing would otherwise leak into the list pitch.
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_width(inner_w);
                for idx in 0..n {
                    let painter = ui.painter().clone();
                    let width = inner_w;
                    let text_x_off = ROW_TEXT_X;
                    let right_pad = ROW_RIGHT_PAD;

                    // Draft rows are plain, compact input rows. Their lifecycle
                    // badge belongs to the sealed task card below, never here.
                    let row_sense = if self.draft_merge { Sense::click_and_drag() } else { Sense::click() };
                    let (rect, row_resp) = ui.allocate_exact_size(vec2(width, ROW_H), row_sense);
                    if scroll_to == Some(idx) {
                        ui.scroll_to_rect(rect, None);
                    }
                    let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
                    let selected = self.selected.contains(&idx);
                    a11y::list_item(&row_resp, input_allowed && ui.is_enabled(), selected, &self.queue[idx].name);
                    a11y::describe(&row_resp, self.queue[idx].path.clone());
                    let hovered = row_resp.hovered();
                    let cy = rect.top() + ROW_H / 2.0;

                    // Separator first so hover / selection fills cover it.
                    if idx + 1 < n {
                        let sep = Rect::from_min_max(pos2(rect.left() + text_x_off, rect.bottom() - 0.5), pos2(rect.right() - right_pad, rect.bottom() + 0.5));
                        painter.rect_filled(sep, CornerRadius::ZERO, p.line);
                    }
                    let bg_rect = Rect::from_min_max(pos2(rect.left() + 6.0, rect.top() + 2.0), pos2(rect.right() - 6.0, rect.bottom() - 2.0));
                    if selected {
                        painter.rect_filled(bg_rect, CornerRadius::same(9), p.row_selected);
                        painter.rect_stroke(bg_rect, CornerRadius::same(9), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                    } else if hovered {
                        painter.rect_filled(bg_rect, CornerRadius::same(9), p.row_hover);
                    }

                    // Status-dependent badge colour. A claimed row is live amber only
                    // while the batch runs; freezing the encoder turns it neutral
                    // without touching the row's underlying Running state.
                    let status_snapshot = self.queue[idx].status.clone();
                    let paused_row = matches!(status_snapshot, RowStatus::Running { .. })
                        && self.batch.as_ref().map(|b| b.phase == BatchPhase::Paused).unwrap_or(false);
                    let (badge_fill, badge_border, badge_fg) = match &status_snapshot {
                        _ if paused_row => (p.raised, p.line, p.muted),
                        RowStatus::Pending => (p.raised, p.line, p.muted),
                        RowStatus::Running { .. } => (p.accent_tint, p.accent_border, p.accent_text),
                        RowStatus::Done { .. } => (p.success_tint, p.success_border, p.success),
                        RowStatus::Failed { .. } => (p.danger_tint, p.danger_border, p.danger),
                    };
                    let badge = Rect::from_min_size(pos2(rect.left() + 16.0, cy - ROW_BADGE / 2.0), Vec2::splat(ROW_BADGE));
                    // In ordered-merge mode the badge becomes the clip's
                    // playback ordinal: 01 is always cut first, 02 next.
                    let (badge_fill, badge_border, badge_fg) = if self.draft_merge {
                        (p.accent_tint, p.accent_border, p.accent_text)
                    } else {
                        (badge_fill, badge_border, badge_fg)
                    };
                    painter.rect_filled(badge, CornerRadius::same(9), badge_fill);
                    painter.rect_stroke(badge, CornerRadius::same(9), Stroke::new(1.0, badge_border), StrokeKind::Inside);
                    let ext: String = if self.draft_merge {
                        format!("{:02}", idx + 1)
                    } else {
                        self.queue[idx].ext.chars().take(4).collect()
                    };
                    let ext_font = if self.draft_merge { theme::font_readout(theme::scale::COMPACT) } else { theme::font(theme::scale::MICRO) };
                    painter.text(badge.center(), Align2::CENTER_CENTER, ext, ext_font, badge_fg);

                    // File name and source path use the full compact row width;
                    // no status column is reserved in the draft.
                    let item_id = self.queue[idx].id;
                    if self.draft_merge {
                        row_rects.push((item_id, rect));
                    }
                    let name_font = theme::font(theme::scale::BODY);
                    let text_w_full = (width - text_x_off - right_pad - 4.0).max(80.0);
                    // Merge mode reserves room at the far right for explicit
                    // reorder buttons; drag reorder works on the row itself.
                    let reorder_w = if self.draft_merge { 60.0 } else { 0.0 };
                    let content_w_full = (text_w_full - reorder_w).max(80.0);
                    // Per-file processing chips ride at the right end of the first line
                    // in accent ink on a tinted pill: they are operational settings,
                    // not faint metadata. The name keeps a usable minimum before
                    // any chip is admitted; the trim chip has first priority.
                    let chip_font = theme::font(ROW_CHIP_FONT);
                    let chip_h = ROW_CHIP_H;
                    let chip_pad = ROW_CHIP_PAD_X;
                    let chip_gap = ROW_CHIP_GAP;
                    let mut chip_boxes: Vec<(String, f32)> = Vec::new();
                    let mut chip_total = 0.0f32;
                    for label in self.p0_row_chips(item_id) {
                        let cw = painter.layout_no_wrap(label.clone(), chip_font.clone(), Color32::WHITE).size().x + chip_pad * 2.0;
                        let next_total = chip_total + if chip_boxes.is_empty() { 0.0 } else { chip_gap } + cw;
                        if next_total <= (content_w_full - 96.0).max(0.0) {
                            chip_total = next_total;
                            chip_boxes.push((label, cw));
                        }
                    }
                    let text_w = content_w_full - if chip_total > 0.0 { chip_total + 12.0 } else { 0.0 };
                    let shown_name = self.elide(&painter, &self.queue[idx].name, &name_font, text_w);
                    let name_truncated = shown_name.ends_with('…') && shown_name != self.queue[idx].name;
                    painter.text(pos2(rect.left() + text_x_off, rect.top() + ROW_NAME_Y), Align2::LEFT_CENTER, shown_name, name_font, p.text);
                    let mut chip_x = rect.left() + text_x_off + content_w_full - chip_total;
                    let chip_top = draft_chip_top(rect.top(), ROW_H, chip_h);
                    for (label, cw) in &chip_boxes {
                        let chip = Rect::from_min_size(pos2(chip_x, chip_top), vec2(*cw, chip_h));
                        painter.rect_filled(chip, CornerRadius::same(13), p.accent_tint);
                        painter.rect_stroke(chip, CornerRadius::same(13), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                        painter.text(chip.center(), Align2::CENTER_CENTER, label, chip_font.clone(), p.accent_text);
                        chip_x += *cw + chip_gap;
                    }
                    if self.draft_merge {
                        let gap = 4.0;
                        let arrow_w = 24.0;
                        let arrow_h = 24.0;
                        let controls_left = rect.right() - right_pad - arrow_w * 2.0 - gap;
                        let arrow_font = theme::font(theme::scale::BODY);
                        for (dir, enabled) in [(false, idx > 0), (true, idx + 1 < n)] {
                            let ar = Rect::from_center_size(
                                pos2(controls_left + arrow_w / 2.0 + if dir { arrow_w + gap } else { 0.0 }, cy),
                                vec2(arrow_w, arrow_h),
                            );
                            let resp = ui
                                .interact(ar, Id::new(("draft_reorder", item_id, dir)), if enabled { Sense::click() } else { Sense::hover() })
                                .on_hover_cursor(if enabled { CursorIcon::PointingHand } else { CursorIcon::Default });
                            a11y::button(&resp, enabled && ui.is_enabled(), tr(lang, if dir { "merge_move_down" } else { "merge_move_up" }));
                            let fill = if !enabled { p.well } else if resp.hovered() { p.raised_hover } else { p.raised };
                            let fg = if enabled { p.text } else { p.disabled };
                            painter.rect_filled(ar, CornerRadius::same(7), fill);
                            let focus_ring = resp.has_focus() && enabled;
                            painter.rect_stroke(ar, CornerRadius::same(7), Stroke::new(if focus_ring { 1.5 } else { 1.0 }, if focus_ring || (resp.hovered() && enabled) { p.accent_border } else { p.line }), StrokeKind::Inside);
                            painter.text(ar.center(), Align2::CENTER_CENTER, if dir { "↓" } else { "↑" }, arrow_font.clone(), fg);
                            let resp = resp.on_hover_text(tr(lang, if dir { "merge_move_down" } else { "merge_move_up" }));
                            if clicked_or_key(ui, &resp, enabled) {
                                actions.push(Action::MoveDraftItem(item_id, if dir { idx + 1 } else { idx - 1 }));
                            }
                        }
                    }

                    // Second line: the source file path itself, plain and direct.
                    // It fits in full when there is room; an overlong path is
                    // middle-elided to keep the drive and file name in view, and
                    // hovering the row reveals the complete path.
                    let path_font = theme::font(theme::scale::CAPTION);
                    let source_path = self.queue[idx].path.clone();
                    let path_shown = self.elide_middle(&painter, &source_path, &path_font, text_w);
                    let path_truncated = path_shown != source_path;
                    painter.text(pos2(rect.left() + text_x_off, rect.top() + ROW_SUB_Y), Align2::LEFT_CENTER, path_shown, path_font, p.faint);

                    // Interaction: selection and reveal. Reveal carries the stable id so a
                    // popup opened while rows are still finishing cannot drift.
                    // In merge mode a drag on the row itself starts reordering;
                    // the list order is the eventual hard-cut playback order.
                    if self.draft_merge && row_resp.drag_started() {
                        self.drag_draft = Some(item_id);
                        self.drag_draft_insert = None;
                    }
                    if row_resp.double_clicked() {
                        actions.push(Action::RevealSource(item_id));
                    } else if row_resp.clicked() {
                        let mods = ctx.input(|i| i.modifiers);
                        self.selection_click(ctx, idx, mods);
                    }
                    if row_resp.secondary_clicked() && !self.selected.contains(&idx) {
                        self.selected.clear();
                        self.selected.insert(idx);
                        self.anchor_idx = Some(idx);
                        self.focus_idx = Some(idx);
                    }

                    let row_resp = if paused_row {
                        let displayed = self
                            .batch
                            .as_ref()
                            .and_then(|b| b.item_ids.iter().position(|id| *id == self.queue[idx].id).and_then(|slot| b.displayed.get(slot).copied()))
                            .unwrap_or(0.0) as f32;
                        let pct = (displayed.clamp(0.0, 1.0) * 100.0).floor() as i64;
                        let tip = tf(lang, "paused_tooltip", &[("pct", &pct.to_string())]);
                        let full = if name_truncated || path_truncated { format!("{tip}\n{source_path}") } else { tip };
                        row_resp.on_hover_text(full)
                    } else if name_truncated || path_truncated {
                        row_resp.on_hover_text(source_path.clone())
                    } else {
                        row_resp
                    };

                    // Right-click menu: everything the pending queue answers to.
                    let l_remove = tr(lang, "menu_remove").to_string();
                    let l_clear = tr(lang, "clear_queue").to_string();
                    let l_reveal = tr(lang, "menu_reveal").to_string();
                    let l_copy = tr(lang, "menu_copy").to_string();
                    let l_open = tr(lang, "menu_open_output").to_string();
                    let has_output_dir = !self.output_text.trim().is_empty();
                    let l_trim = tr(lang, "action_trim").to_string();
                    let l_subs = tr(lang, "action_subtitles").to_string();
                    let can_trim_menu = !self.remux_only;
                    let can_subs_menu = self.output_content != OutputContent::AudioOnly;
                    let _ = row_resp.context_menu(|ui| {
                        ui.set_min_width(200.0);
                        let trim_click = ui.add_enabled(can_trim_menu, egui::Button::new(&l_trim)).on_hover_text(tr(lang, "tip_action_trim")).clicked();
                        if can_trim_menu && trim_click {
                            actions.push(Action::OpenTrim(item_id));
                            ui.close();
                        }
                        let subs_click = ui.add_enabled(can_subs_menu, egui::Button::new(&l_subs)).on_hover_text(tr(lang, "tip_action_subtitles")).clicked();
                        if can_subs_menu && subs_click {
                            actions.push(Action::OpenSubtitles(item_id));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(&l_remove).clicked() {
                            actions.push(Action::RemoveSelected);
                            ui.close();
                        }
                        if ui.button(&l_reveal).clicked() {
                            actions.push(Action::RevealSource(item_id));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(&l_copy).clicked() {
                            actions.push(Action::CopyPath(source_path.clone()));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(&l_clear).clicked() {
                            actions.push(Action::ClearQueue);
                            ui.close();
                        }
                        if has_output_dir && ui.button(&l_open).clicked() {
                            actions.push(Action::OpenOutputFolder);
                            ui.close();
                        }
                    });
                }
                // A little breathing room below the last row.
                ui.add_space(6.0);
            });
        });

        // Draft drag reorder (merge mode only): commit once on release, with an
        // amber insertion line between rows while dragging.
        if self.draft_merge {
            if let Some(drag_id) = self.drag_draft {
                if let Some(pointer) = ctx.input(|i| i.pointer.interact_pos()) {
                    let mut insert = row_rects.len();
                    for (i, (_, r)) in row_rects.iter().enumerate() {
                        if pointer.y < r.center().y {
                            insert = i;
                            break;
                        }
                    }
                    self.drag_draft_insert = Some(insert);
                    let overlay = ui.painter();
                    overlay.rect_filled(inner, CornerRadius::same(9), with_alpha(p.accent, 0.035));
                    let line_y = if insert < row_rects.len() {
                        row_rects[insert].1.top() - 0.5
                    } else {
                        row_rects.last().map(|(_, r)| r.bottom() + 0.5).unwrap_or(inner.top())
                    };
                    let ins = Rect::from_min_max(pos2(inner.left() + 12.0, line_y - 1.0), pos2(inner.right() - 12.0, line_y + 1.0));
                    overlay.rect_filled(ins, CornerRadius::same(1), p.accent);
                    overlay.circle_filled(pos2(inner.left() + 12.0, line_y), 3.0, p.accent);
                    overlay.circle_filled(pos2(inner.right() - 12.0, line_y), 3.0, p.accent);
                }
                if ctx.input(|i| i.pointer.any_released()) {
                    if let Some(insert) = self.drag_draft_insert.take() {
                        let len = row_rects.len();
                        let from = row_rects.iter().position(|(id, _)| *id == drag_id).unwrap_or(0);
                        let mut to = insert.min(len.saturating_sub(1));
                        if to > from {
                            to = to.saturating_sub(1);
                        }
                        if to != from {
                            actions.push(Action::MoveDraftItem(drag_id, to));
                        }
                    }
                    self.drag_draft = None;
                }
            } else {
                self.drag_draft_insert = None;
            }
        }

        // The queue trough's own background senses clicks underneath the
        // rows. A click that reaches it landed on blank space inside the list
        // (including below the last row), so dismiss any pending selection.
        if input_allowed && bg_resp.clicked() && !self.selected.is_empty() {
            self.selected.clear();
            self.anchor_idx = None;
            self.focus_idx = None;
            ctx.request_repaint();
        }

        // Keyboard navigation while the list holds focus.
        let list_focused = ctx.memory(|m| m.has_focus(list_focus_id)) || bg_resp.has_focus();
        if input_allowed && list_focused && n > 0 {
            let (up, down, home, end, del, select_all, esc, space, ctrl, shift) = ctx.input(|i| {
                (
                    i.key_pressed(Key::ArrowUp),
                    i.key_pressed(Key::ArrowDown),
                    i.key_pressed(Key::Home),
                    i.key_pressed(Key::End),
                    i.key_pressed(Key::Delete),
                    i.modifiers.command && i.key_pressed(Key::A),
                    i.key_pressed(Key::Escape),
                    i.key_pressed(Key::Space),
                    i.modifiers.ctrl,
                    i.modifiers.shift,
                )
            });
            if select_all {
                for i in 0..n {
                    self.selected.insert(i);
                }
                self.focus_idx = Some(0);
                self.anchor_idx = Some(0);
            } else if esc {
                self.selected.clear();
            } else if del {
                self.remove_selected();
            } else if space {
                if let Some(cur) = self.focus_idx.or(self.selected.iter().next().copied()) {
                    let mut mods = egui::Modifiers::NONE;
                    mods.ctrl = true;
                    self.selection_click(ctx, cur, mods);
                }
            } else if up || down || home || end {
                let cur = self.focus_idx.or_else(|| self.selected.iter().next().copied()).unwrap_or(0);
                let next = if home {
                    0
                } else if end {
                    n - 1
                } else if down {
                    (cur + 1).min(n - 1)
                } else {
                    cur.saturating_sub(1)
                };
                if shift {
                    if self.anchor_idx.is_none() {
                        self.anchor_idx = Some(cur);
                    }
                    let anchor = self.anchor_idx.unwrap_or(next).min(n - 1);
                    if !ctrl {
                        self.selected.clear();
                    }
                    for i in anchor.min(next)..=anchor.max(next) {
                        self.selected.insert(i);
                    }
                    self.focus_idx = Some(next);
                } else {
                    self.selected.clear();
                    self.selected.insert(next);
                    self.anchor_idx = Some(next);
                    self.focus_idx = Some(next);
                }
                self.scroll_to_idx = Some(next);
                ctx.memory_mut(|m| m.request_focus(list_focus_id));
                ctx.request_repaint();
            }
        }
    }

    fn draw_log_window(&mut self, ui: &mut Ui, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let full = ui.max_rect();
        let painter = ui.painter().clone();

        // Keep the secondary HWND's native title bar in step with the app's
        // light/dark choice. Fonts and palette are already global to egui.
        if self.log_native_theme != Some(self.theme) {
            let native = match self.theme {
                ThemeKind::Dark => egui::SystemTheme::Dark,
                ThemeKind::Light => egui::SystemTheme::Light,
            };
            ui.ctx().send_viewport_cmd(ViewportCommand::SetTheme(native));
            self.log_native_theme = Some(self.theme);
        }

        painter.rect_filled(full, CornerRadius::ZERO, p.well);

        // Window toolbar: count on the left, the two log actions on the right.
        let header = Rect::from_min_max(full.min, pos2(full.right(), full.top() + 52.0));
        painter.rect_filled(header, CornerRadius::ZERO, p.bar);
        painter.hline(header.x_range(), header.bottom() - 0.5, Stroke::new(1.0, p.line));
        painter.hline(header.x_range(), header.top() + 0.5, Stroke::new(1.0, with_alpha(p.accent, if p.dark { 0.10 } else { 0.0 })));
        let hcy = header.center().y;
        let hx = header.left() + 22.0;
        icons::list(&painter, Rect::from_center_size(pos2(hx + 7.0, hcy), Vec2::splat(15.0)), p.muted, 1.5);
        let count = self.log.len();
        let title = format!("{}  ·  {}", tr(lang, "log_title"), count);
        painter.text(pos2(hx + 25.0, hcy), Align2::LEFT_CENTER, title, theme::font_semibold(theme::scale::HEADING), p.text);

        let small_font = theme::font(theme::scale::COMPACT);
        let mut rx = header.right() - 16.0;
        let copy_label = if self.copied_at.is_some() { tr(lang, "copied") } else { tr(lang, "copy_log") };
        let cw = self.measure_button(ui, copy_label, Some(Icon::Copy), small_font.clone(), 11.0);
        let copy_r = Rect::from_min_size(pos2(rx - cw, hcy - 15.0), vec2(cw, 30.0));
        rx -= cw + 4.0;
        if self.button(ui, copy_r, Id::new("log_window_copy"), copy_label, Some(Icon::Copy), BtnKind::Ghost, !self.log.is_empty(), small_font.clone(), 8).1 {
            actions.push(Action::CopyLog);
        }
        let clear_label = tr(lang, "clear_log");
        let clw = self.measure_button(ui, clear_label, None, small_font.clone(), 11.0);
        let clear_r = Rect::from_min_size(pos2(rx - clw, hcy - 15.0), vec2(clw, 30.0));
        if self.button(ui, clear_r, Id::new("log_window_clear"), clear_label, None, BtnKind::Ghost, !self.log.is_empty(), small_font, 8).1 {
            actions.push(Action::ClearLog);
        }

        // Monospace selectable log paper. The whole buffer is an egui read-only
        // multiline TextEdit, so one drag can select a word, part of a line or
        // several entries across lines, Ctrl+C copies exactly that selection,
        // and Ctrl+A selects the whole log. A custom layouter keeps the
        // timestamp tint and per-entry message tones while the buffer itself
        // is plain text (`[HH:MM:SS] message`), the same text Copy all exports.
        let body = Rect::from_min_max(pos2(full.left(), header.bottom() + 1.0), full.max);
        let stick = self.log_stick;
        let font = theme::font_mono(theme::scale::CAPTION);
        let plain: String = self.log.iter().map(LogLine::plain).collect::<Vec<_>>().join("\n");
        let mut text_ref: &str = plain.as_str();
        let lines = &self.log;
        let txt_palette = &p;
        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
            let mut sa = ScrollArea::vertical().id_salt("log_window_scroll").auto_shrink([false, false]);
            if stick {
                sa = sa.stick_to_bottom(true);
            }
            sa.show(ui, |ui| {
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| {
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = wrap_width;
                    job.keep_trailing_whitespace = true;
                    let last = lines.len().saturating_sub(1);
                    // Pin the log leading from the shared type scale instead of
                    // inheriting Cascadia's tight default row height.
                    let row_format = |color| {
                        let mut format = egui::text::TextFormat::simple(font.clone(), color);
                        format.line_height = Some(theme::scale::LINE_CODE);
                        format
                    };
                    for (i, line) in lines.iter().enumerate() {
                        let stamp_col = txt_palette.faint;
                        let msg_col = match line.tone {
                            LogTone::Normal => txt_palette.muted,
                            LogTone::Dim => txt_palette.faint,
                            LogTone::Good => txt_palette.success,
                            LogTone::Bad => txt_palette.danger,
                            LogTone::Accent => txt_palette.accent_text,
                        };
                        job.append(&format!("[{}] ", line.stamp), 0.0, row_format(stamp_col));
                        job.append(&line.text, 0.0, row_format(msg_col));
                        if i != last {
                            job.append("\n", 0.0, row_format(stamp_col));
                        }
                    }
                    debug_assert_eq!(job.text, buf.as_str(), "layout text must match selectable buffer");
                    let _ = buf;
                    ui.fonts_mut(|f| f.layout_job(job))
                };
                let editor = egui::TextEdit::multiline(&mut text_ref)
                    .id(Id::new("log_window_selectable_text"))
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(22, 14)))
                    .desired_width(f32::INFINITY)
                    .font(font.clone())
                    .text_color(p.muted)
                    .cursor_at_end(false)
                    .layouter(&mut layouter);
                let _ = a11y::name_widget(ui.add(editor), tr(lang, "log_title"));
            });
        });
    }
}

#[cfg(test)]
mod row_layout_tests {
    use super::{
        draft_chip_top, row_text_width, workspace_heights, workspace_heights_with_error, ROW_CHIP_FONT, ROW_CHIP_H, ROW_H, ROW_NAME_Y, ROW_RIGHT_PAD, ROW_STATUS_W, ROW_TEXT_X,
        SECTION_HEADER_H, TASK_CARD_H, TASKS_EMPTY_H, TASKS_HEADER_H, TASK_TROUGH_PAD,
    };

    fn rows_that_fit(outer_h: f32) -> usize {
        ((outer_h - 4.0) / ROW_H).floor().max(0.0) as usize
    }

    /// The destination line once ran under a running row's progress track.
    /// Both text lines must end before the compact 184 px status column begins.
    #[test]
    fn long_paths_stop_before_the_status_column() {
        let right_gap = 24.0f32;
        // Default 1220 px window, minimum 1040 px window, and a wide 1600 px window.
        for row_width in [646.0f32, 826.0, 1206.0] {
            let text_right = ROW_TEXT_X + row_text_width(row_width, ROW_TEXT_X, ROW_STATUS_W, right_gap);
            let status_left = row_width - ROW_RIGHT_PAD - ROW_STATUS_W;
            assert!(text_right <= status_left - 8.0, "row {row_width}: text ends at {text_right}, status column starts at {status_left}");
        }
        // Very narrow rows never collapse the text budget below a usable ellipsis.
        assert_eq!(row_text_width(200.0, ROW_TEXT_X, ROW_STATUS_W, right_gap), 80.0);
    }

    /// Processing chips must stay readable at 100%: no UI scale control exists.
    #[test]
    fn draft_rows_and_chips_stay_compact_and_readable() {
        assert!(ROW_H <= 46.0);
        assert!(ROW_CHIP_FONT >= 12.0 && ROW_CHIP_H >= 26.0, "chip readability must not regress to tiny metadata");
        // Selected/hover cards span [top+2, bottom-2] and the badge/grip centre
        // is the whole-row midline. Chips must share that midline and sit
        // fully inside the card, rather than hanging above its top border.
        let top = 100.0f32;
        let chip_top = draft_chip_top(top, ROW_H, ROW_CHIP_H);
        let chip_center = chip_top + ROW_CHIP_H / 2.0;
        let row_center = top + ROW_H / 2.0;
        let card_top = top + 2.0;
        let card_bottom = top + ROW_H - 2.0;
        assert!((chip_center - row_center).abs() < 1e-4, "chips share the row optical midline: chip {chip_center}, row {row_center}");
        assert!(chip_top >= card_top && chip_top + ROW_CHIP_H <= card_bottom, "chips [{chip_top}, {}] stay inside selected card [{card_top}, {card_bottom}]", chip_top + ROW_CHIP_H);
        assert!(chip_top > top + ROW_NAME_Y - ROW_CHIP_H / 2.0, "regression guard: the old first-line anchor sat above the card");
    }

    /// The upper half belongs to adding files. Its trough fills that half
    /// from the first frame and never changes height when draft rows arrive,
    /// so the task queue cannot be pushed around by Add Files.
    #[test]
    fn draft_trough_fills_the_upper_half_regardless_of_tasks() {
        let room = 800.0;
        let (draft_a, _) = workspace_heights(room, true, true, 0);
        let (draft_b, _) = workspace_heights(room, true, true, 1);
        let (draft_c, _) = workspace_heights(room, true, true, 7);
        assert_eq!(draft_a, room * 0.5 - SECTION_HEADER_H);
        assert_eq!(draft_a, draft_b);
        assert_eq!(draft_a, draft_c);
        // One draft row or eight, the trough is the same fixed rectangle.
        assert!(rows_that_fit(draft_a + 4.0) >= 8, "upper half should hold the working draft without scrolling");
    }

    /// The queue block is bottom-anchored: every added task raises its header
    /// and preceding cards by exactly one card slot. There is no ledger and
    /// nothing below the queue, so the bottom edge never moves.
    #[test]
    fn each_enqueued_task_lifts_the_queue_by_exactly_one_card_slot() {
        let room = 1000.0;
        let bottom = 900.0f32;
        let mut prev_header_y: Option<f32> = None;
        for n in 1..=8usize {
            let (_, trough_h) = workspace_heights(room, true, true, n);
            assert_eq!(trough_h, n as f32 * TASK_CARD_H + TASK_TROUGH_PAD, "n={n}: each task owns exactly one slot");
            // The trough bottom is fixed just above the footer; its header sits above it.
            let trough_bottom = bottom - TASKS_HEADER_H;
            let trough_top = trough_bottom - trough_h;
            let header_y = trough_top - TASKS_HEADER_H;
            if let Some(prev) = prev_header_y {
                assert!((prev - header_y - TASK_CARD_H).abs() < 1e-3, "n={n}: header moved {} px for one task", prev - header_y);
            }
            // Trough always ends on the same bottom edge above the footer.
            assert!((trough_top + trough_h - trough_bottom).abs() < 1e-3);
            prev_header_y = Some(header_y);
        }
    }

    /// The queue never grows past half of the workspace while the draft is
    /// open; further tasks scroll inside the fixed lower-half trough. The
    /// upper half stays fully reserved for adding files.
    #[test]
    fn queue_is_capped_at_half_the_workspace_and_scrolls_beyond_it() {
        let room = 900.0;
        let cap_block = room * 0.5;
        let cap_trough = cap_block - TASKS_HEADER_H;
        let (draft_h, small) = workspace_heights(room, true, true, 1);
        let (_, huge) = workspace_heights(room, true, true, 80);
        assert_eq!(huge, cap_trough);
        assert!(huge >= small);
        assert!(TASKS_HEADER_H + huge <= cap_block + 1e-3, "queue block must fit its half");
        assert_eq!(draft_h, room * 0.5 - SECTION_HEADER_H, "upper half stays reserved for the draft");
        let visible_cards = ((huge - TASK_TROUGH_PAD) / TASK_CARD_H).floor() as usize;
        assert!(visible_cards >= 6, "capped trough should still show a useful stack, got {visible_cards}");
        assert!(80 > visible_cards, "overflowing cards scroll inside the trough");
    }

    /// Opening an inline error expands that card by the measured panel height
    /// and lifts the bottom-anchored trough just enough to show all of it.
    #[test]
    fn expanded_error_panel_grows_the_trough_without_changing_card_slots() {
        let room = 1000.0;
        let (_, one) = workspace_heights(room, true, true, 1);
        let panel = 180.0f32;
        let (_, opened) = workspace_heights_with_error(room, true, true, 1, 6.0 + panel);
        assert!((opened - (one + 6.0 + panel)).abs() < 1e-3, "single card rises to reveal the full panel");
        let (_, two_open) = workspace_heights_with_error(room, true, true, 2, 6.0 + panel);
        assert!((two_open - (one + TASK_CARD_H + 6.0 + panel)).abs() < 1e-3, "the second task still owns exactly one slot");
        // The half-workspace cap still wins for a long queue; the extra panel
        // height is then reached by scrolling rather than growing over the draft.
        let cap = room * 0.5 - TASKS_HEADER_H;
        let (_, capped) = workspace_heights_with_error(room, true, true, 40, 6.0 + panel);
        assert_eq!(capped, cap);
        assert!(capped.is_finite() && capped >= 0.0);
    }

    #[test]
    fn fresh_collapsed_queue_rests_on_the_bottom_edge_and_expands_upward() {
        let room = 800.0;
        // Fresh: draft open (upper half), queue collapsed -> no trough.
        let (draft, collapsed) = workspace_heights(room, true, false, 0);
        assert_eq!(draft, room * 0.5 - SECTION_HEADER_H);
        assert_eq!(collapsed, 0.0);
        // Manual expand of an empty queue reveals only the compact placeholder.
        let (_, empty_open) = workspace_heights(room, true, true, 0);
        assert_eq!(empty_open, TASKS_EMPTY_H.min(room * 0.5 - TASKS_HEADER_H));
        // First enqueued task opens the queue automatically (app state), and
        // the block owns exactly one card slot.
        let (_, one) = workspace_heights(room, true, true, 1);
        assert_eq!(one, TASK_CARD_H + TASK_TROUGH_PAD);
    }

    #[test]
    fn collapsing_the_draft_hands_its_zone_to_the_queue_cap_without_overflow() {
        let room = 800.0;
        // Draft collapsed: its 32 px header stays at the top; the queue may use
        // the rest, still anchored to the bottom and scrolling past the cap.
        let (draft, queue_live) = workspace_heights(room, false, true, 80);
        assert_eq!(draft, 0.0);
        assert_eq!(queue_live, room - SECTION_HEADER_H - TASKS_HEADER_H);
        // Tasks collapsed: no trough, and the draft keeps its half.
        let (draft2, tasks2) = workspace_heights(room, true, false, 12);
        assert_eq!(tasks2, 0.0);
        assert_eq!(draft2, room * 0.5 - SECTION_HEADER_H);
        // Both collapsed: only the two fixed headers remain.
        assert_eq!(workspace_heights(room, false, false, 5), (0.0, 0.0));
    }

    #[test]
    fn zones_never_overflow_the_workspace_at_any_supported_room() {
        for room in [80.0f32, 180.0, 320.0, 520.0, 1400.0] {
            for draft_expanded in [true, false] {
                for tasks_expanded in [true, false] {
                    for task_count in [0usize, 1, 5, 40] {
                        let (draft_trough, task_trough) = workspace_heights(room, draft_expanded, tasks_expanded, task_count);
                        assert!(draft_trough >= 0.0 && task_trough >= 0.0);
                        let used = if draft_expanded { SECTION_HEADER_H + draft_trough } else { SECTION_HEADER_H }
                            + if tasks_expanded { TASKS_HEADER_H + task_trough } else { TASKS_HEADER_H };
                        if room >= 2.0 * SECTION_HEADER_H {
                            assert!(used <= room + 1e-3, "room {room}: used {used} (draft {draft_trough}, tasks {task_trough})");
                        }
                        if draft_expanded && tasks_expanded {
                            // The upper half is draft-only and the lower half is the queue cap.
                            assert!(SECTION_HEADER_H + draft_trough <= room * 0.5 + 1e-3);
                            assert!(TASKS_HEADER_H + task_trough <= room * 0.5 + 1e-3);
                        }
                    }
                }
            }
        }
    }
}
