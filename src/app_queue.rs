// Included in app.rs: the pending queue, the completed list, empty state and the floating log window.

/// Height of the slim section bar above the completed list.
const COMPLETED_HEADER_H: f32 = 28.0;
/// Breathing room between the pending trough and the completed section bar.
const SECTION_GAP: f32 = 8.0;
/// Quiet placeholder strip shown while nothing has finished yet.
const COMPLETED_EMPTY_H: f32 = 40.0;
/// With an empty pending queue and finished history below, the call to action
/// shrinks to this slim strip so the completed rows can use the freed space.
const EMPTY_QUEUE_MIN_H: f32 = 128.0;
/// When both lists hold more than fits, history keeps at least this share of
/// the shared room; the pending queue gets everything it needs first.
const COMPLETED_MIN_SHARE: f32 = 0.30;
/// Compact rows are 46 px tall: 36 px badge, two tight text lines.
const ROW_BADGE: f32 = 36.0;
const ROW_TEXT_X: f32 = 64.0;
const ROW_STATUS_W: f32 = 184.0;
const ROW_RIGHT_PAD: f32 = 16.0;
const ROW_NAME_Y: f32 = 14.0;
const ROW_SUB_Y: f32 = 32.0;
/// Vertical padding inside the expanded error box, and the gap between that
/// box and the row above / the next row below.
const DETAIL_PAD_Y: f32 = 10.0;
const DETAIL_GAP: f32 = 8.0;
/// Per-file processing markers (trim, subtitles, removed tracks) must be
/// readable without any UI scaling: at least body-text size, on an accent chip.
const ROW_CHIP_FONT: f32 = 12.0;
const ROW_CHIP_H: f32 = 26.0;
const ROW_CHIP_PAD_X: f32 = 11.0;
const ROW_CHIP_GAP: f32 = 8.0;

/// Width available to a row's name and secondary lines (the source path in
/// the pending queue, the output location in completed history). The
/// right-hand status column (percentage, ETA and progress track while
/// running; the status chip otherwise) is reserved for both lines, with
/// `right_gap` of breathing room before it. Lines longer than this are elided.
fn row_text_width(row_width: f32, text_x_off: f32, right_w: f32, right_gap: f32) -> f32 {
    (row_width - text_x_off - right_w - right_gap).max(80.0)
}

/// Split the column between the pending trough and the completed trough.
/// `region_h` is everything below the section toolbar and above the footer;
/// the returned pair excludes the gap and the completed section bar.
///
/// Content-aware, so neither trough wastes space on an empty half:
///   - the pending queue gets the room its rows need first (when it is
///     empty, its call to action shrinks to a slim strip if history needs
///     the space);
///   - finished history asks for exactly its rows, but when both lists
///     overflow it keeps at least `COMPLETED_MIN_SHARE` of the room;
///   - leftover height stays with the pending trough, so the layout still
///     reads as two troughs ending at the footer.
/// Each list scrolls independently when it holds more rows than fit.
fn split_troughs(region_h: f32, queue_len: usize, completed_empty: bool, completed_desired: f32) -> (f32, f32) {
    if completed_empty {
        let reserved = SECTION_GAP + COMPLETED_HEADER_H + COMPLETED_EMPTY_H;
        return ((region_h - reserved).max(ROW_H + 4.0), COMPLETED_EMPTY_H);
    }
    let room = (region_h - SECTION_GAP - COMPLETED_HEADER_H).max(ROW_H + 4.0);
    if queue_len == 0 {
        let cap = (room - EMPTY_QUEUE_MIN_H).max(ROW_H + 10.0);
        let completed_h = completed_desired.min(cap);
        return ((room - completed_h).max(ROW_H + 4.0), completed_h);
    }
    let queue_desired = queue_len as f32 * ROW_H + 10.0;
    // History keeps at least 30% of a tight column, and never fewer
    // than two rows when the room allows it.
    let completed_floor = completed_desired.min((room * COMPLETED_MIN_SHARE).max(ROW_H * 2.0 + 10.0));
    let queue_target = queue_desired.min(room - completed_floor);
    let completed_h = completed_desired.min(room - queue_target);
    let queue_h = room - completed_h;
    (queue_h.max(ROW_H + 4.0), completed_h.max(ROW_H))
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

    fn draw_queue(&mut self, ui: &mut Ui, ctx: &egui::Context, area: Rect, drop_hover: bool, time: f32, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().clone();
        let x0 = area.left() + PAD_X;
        let right = area.right() - PAD_X;
        let w = (right - x0).max(10.0);
        // Compact chrome: the section toolbar sits closer to the top edge and
        // the troughs run almost to the footer, so both lists get the pixels.
        let top = area.top() + 12.0;
        let header_mid = top + 16.0;
        let row_top = top + 34.0;
        let busy = self.is_busy();
        let single_selected_id: Option<ItemId> = if self.selected.len() == 1 {
            self.selected.iter().next().and_then(|idx| self.queue.get(*idx)).map(|f| f.id)
        } else {
            None
        };

        // Title and live collection stats. The title keeps its size and ink
        // weight at regular so it sits calmly above the dense toolbar beside it.
        let title_font = theme::font(16.0);
        let title_rect = painter.text(pos2(x0, header_mid), Align2::LEFT_CENTER, tr(lang, "sec_queue"), title_font, p.text);
        let stats_max_right;
        let btn_font = theme::font_semibold(12.5);

        if !self.queue.is_empty() {
            let mut rx = right;
            if !self.selected.is_empty() {
                // Contextual selection toolbar replaces the add controls.
                let cancel_label = tr(lang, "clear_selection");
                let w_cancel = self.measure_button(ui, cancel_label, Some(Icon::Close), btn_font.clone(), 11.0);
                let r_cancel = Rect::from_min_size(pos2(rx - w_cancel, header_mid - 16.0), vec2(w_cancel, 32.0));
                rx -= w_cancel + 6.0;
                if self.button(ui, r_cancel, Id::new("btn_clear_sel"), cancel_label, Some(Icon::Close), BtnKind::Ghost, true, btn_font.clone(), 8).1 {
                    actions.push(Action::ClearSelection);
                }
                let rem_label = tr(lang, "remove_selected");
                let w_rem = self.measure_button(ui, rem_label, Some(Icon::Trash), btn_font.clone(), 12.0);
                let r_rem = Rect::from_min_size(pos2(rx - w_rem, header_mid - 16.0), vec2(w_rem, 32.0));
                rx -= w_rem + 8.0;
                if self.button(ui, r_rem, Id::new("btn_remove_sel"), rem_label, Some(Icon::Trash), BtnKind::Secondary, !busy, btn_font.clone(), 8).1 {
                    actions.push(Action::RemoveSelected);
                }
                // P0 per-file tools act on exactly one selected row; multi-row
                // selections keep the existing bulk remove/clear behavior.
                if let Some(item_id) = single_selected_id {
                    let subs_label = tr(lang, "action_subtitles");
                    let w_subs = self.measure_button(ui, subs_label, None, btn_font.clone(), 12.0);
                    let r_subs = Rect::from_min_size(pos2(rx - w_subs, header_mid - 16.0), vec2(w_subs, 32.0));
                    rx -= w_subs + 6.0;
                    let (sr, sc) = self.button(ui, r_subs, Id::new("btn_subtitles_sel"), subs_label, None, BtnKind::Secondary, !busy, btn_font.clone(), 8);
                    let _ = sr.on_hover_text(tr(lang, "tip_action_subtitles"));
                    if sc {
                        actions.push(Action::OpenSubtitles(item_id));
                    }
                    let trim_label = tr(lang, "action_trim");
                    let w_trim = self.measure_button(ui, trim_label, None, btn_font.clone(), 12.0);
                    let r_trim = Rect::from_min_size(pos2(rx - w_trim, header_mid - 16.0), vec2(w_trim, 32.0));
                    rx -= w_trim + 10.0;
                    let (trim_resp, trim_click) = self.button(ui, r_trim, Id::new("btn_trim_sel"), trim_label, None, BtnKind::Secondary, !busy, btn_font.clone(), 8);
                    let _ = trim_resp.on_hover_text(tr(lang, "tip_action_trim"));
                    if trim_click {
                        actions.push(Action::OpenTrim(item_id));
                    }
                }
                let sel_label = tf(lang, "status_selected", &[("n", &self.selected.len().to_string())]);
                let sel_font = theme::font(12.5);
                let sel_w = painter.layout_no_wrap(sel_label.clone(), sel_font.clone(), Color32::WHITE).size().x;
                painter.text(pos2(rx - 4.0, header_mid), Align2::RIGHT_CENTER, sel_label, sel_font, p.muted);
                stats_max_right = rx - 4.0 - sel_w - 18.0;
            } else {
                // Clear queue: labelled normally, icon-only when space is tight.
                let labelled = w >= 790.0;
                let clear_label = if labelled { tr(lang, "clear_queue") } else { "" };
                let w_clear = if labelled { self.measure_button(ui, clear_label, Some(Icon::Trash), btn_font.clone(), 11.0) } else { 36.0 };
                let r_clear = Rect::from_min_size(pos2(rx - w_clear, header_mid - 16.0), vec2(w_clear, 32.0));
                rx -= w_clear + 6.0;
                let (cresp, cclick) = self.button(ui, r_clear, Id::new("btn_clear_queue"), clear_label, Some(Icon::Trash), BtnKind::Ghost, !busy, btn_font.clone(), 8);
                if !labelled {
                    let _ = cresp.on_hover_text(tr(lang, "clear_queue"));
                }
                if cclick {
                    actions.push(Action::ClearQueue);
                }
                let load_label = tr(lang, "load_list");
                let w_load = self.measure_button(ui, load_label, Some(Icon::List), btn_font.clone(), 12.0);
                let r_load = Rect::from_min_size(pos2(rx - w_load, header_mid - 16.0), vec2(w_load, 32.0));
                rx -= w_load + 8.0;
                if self.button(ui, r_load, Id::new("btn_load_list"), load_label, Some(Icon::List), BtnKind::Secondary, !busy, btn_font.clone(), 8).1 {
                    actions.push(Action::LoadList);
                }
                let folder_label = tr(lang, "add_folder");
                let w_folder = self.measure_button(ui, folder_label, Some(Icon::Folder), btn_font.clone(), 12.0);
                let r_folder = Rect::from_min_size(pos2(rx - w_folder, header_mid - 16.0), vec2(w_folder, 32.0));
                rx -= w_folder + 8.0;
                if self.button(ui, r_folder, Id::new("btn_add_folder"), folder_label, Some(Icon::Folder), BtnKind::Secondary, !busy, btn_font.clone(), 8).1 {
                    actions.push(Action::AddFolder);
                }
                let add_label = tr(lang, "add_files");
                let w_add = self.measure_button(ui, add_label, Some(Icon::Plus), btn_font.clone(), 13.0);
                let r_add = Rect::from_min_size(pos2(rx - w_add, header_mid - 16.0), vec2(w_add, 32.0));
                rx -= w_add;
                if self.button(ui, r_add, Id::new("btn_add_files"), add_label, Some(Icon::Plus), BtnKind::Tonal, !busy, btn_font.clone(), 8).1 {
                    actions.push(Action::AddFiles);
                }
                stats_max_right = rx - 16.0;
            }

            // Collection stats: count, size, and any unreadable entries.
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
            let stats_font = theme::font(12.5);
            let max_stats_w = stats_max_right - (title_rect.right() + 12.0);
            let stats = self.elide(&painter, &stats, &stats_font, max_stats_w);
            painter.text(pos2(title_rect.right() + 12.0, header_mid), Align2::LEFT_CENTER, stats, stats_font, p.faint);
        }

        let mut y = row_top;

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
            let title_galley = painter.layout_no_wrap(notice.title.clone(), theme::font_semibold(13.0), title_col);
            let body_galley = if notice.body.trim().is_empty() {
                None
            } else {
                Some(painter.layout(notice.body.clone(), theme::font(12.5), p.muted, body_w))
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
            if cr.hovered() {
                painter.circle_filled(close_rect.center(), 11.0, with_alpha(p.text, 0.08));
            }
            icons::close(&painter, Rect::from_center_size(close_rect.center(), Vec2::splat(11.0)), if cr.hovered() { p.text } else { p.muted }, 1.5);
            let cr = cr.on_hover_text(tr(lang, "dismiss"));
            if cr.clicked() {
                actions.push(Action::DismissNotice);
            }
            y += banner_h + 12.0;
        }

        // The queue column belongs to the queue and history alone. The log is
        // a separate native window, so neither trough ever loses height to it.
        let bottom = area.bottom() - 12.0;
        let region_bottom = bottom.max(y + 60.0);
        let region_h = (region_bottom - y).max(60.0);
        let inner_w = (w - 2.0).max(10.0);

        // Two separate troughs sharing the column; heights follow content.
        let completed_desired = if self.completed.is_empty() { 0.0 } else { self.completed_desired_height(&painter, inner_w) };
        let (queue_h, completed_h) = split_troughs(region_h, self.queue.len(), self.completed.is_empty(), completed_desired);

        let queue_rect = Rect::from_min_max(pos2(x0, y), pos2(right, y + queue_h));
        painter.rect_filled(queue_rect, CornerRadius::same(14), p.surface);
        if self.queue.is_empty() {
            let border_col = if drop_hover { p.accent } else { with_alpha(p.accent_border, if p.dark { 0.9 } else { 0.85 }) };
            draw_dashed_round_rect(&painter, queue_rect.shrink(0.75), 14.0, 6.0, 5.0, Stroke::new(1.2, border_col));
            self.draw_empty_state(ui, ctx, queue_rect, time, actions);
        } else {
            painter.rect_stroke(queue_rect, CornerRadius::same(14), Stroke::new(1.0, p.line), StrokeKind::Inside);
            self.draw_rows(ui, ctx, queue_rect, actions);
        }

        let header_top = queue_rect.bottom() + SECTION_GAP;
        let completed_header = Rect::from_min_max(pos2(x0, header_top), pos2(right, header_top + COMPLETED_HEADER_H));
        self.draw_completed_header(ui, &painter, completed_header, actions);

        let completed_rect = Rect::from_min_max(
            pos2(x0, completed_header.bottom()),
            pos2(right, completed_header.bottom() + completed_h),
        );
        painter.rect_filled(completed_rect, CornerRadius::same(14), p.surface);
        painter.rect_stroke(completed_rect, CornerRadius::same(14), Stroke::new(1.0, p.line), StrokeKind::Inside);
        if self.completed.is_empty() {
            painter.text(completed_rect.center(), Align2::CENTER_CENTER, tr(lang, "completed_empty"), theme::font(12.0), p.faint);
        } else {
            self.draw_completed_rows(ui, ctx, completed_rect, actions);
        }
    }

    /// Section bar above the completed trough: title, counts, and the one
    /// action that belongs to history alone.
    fn draw_completed_header(&self, ui: &mut Ui, painter: &egui::Painter, rect: Rect, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let mid = rect.center().y;
        let title = painter.text(
            pos2(rect.left(), mid),
            Align2::LEFT_CENTER,
            tr(lang, "sec_completed"),
            theme::font_semibold(13.5),
            p.text,
        );
        if self.completed.is_empty() {
            return;
        }
        let n = self.completed.len();
        let failed = self.completed.iter().filter(|f| matches!(f.status, RowStatus::Failed { .. })).count();
        let stats = if failed > 0 {
            tf(lang, "completed_stats_failed", &[("n", &n.to_string()), ("failed", &failed.to_string())])
        } else {
            tf(lang, "completed_stats", &[("n", &n.to_string())])
        };
        let btn_font = theme::font_semibold(12.0);
        let label = tr(lang, "clear_completed");
        let w_btn = self.measure_button(ui, label, Some(Icon::Trash), btn_font.clone(), 10.0);
        let btn_rect = Rect::from_min_size(pos2(rect.right() - w_btn, mid - 13.0), vec2(w_btn, 26.0));
        if self.button(ui, btn_rect, Id::new("btn_clear_completed"), label, Some(Icon::Trash), BtnKind::Ghost, true, btn_font, 7).1 {
            actions.push(Action::ClearCompleted);
        }
        let stats_max_right = btn_rect.left() - 12.0;
        let stats_font = theme::font(12.0);
        let max_stats_w = (stats_max_right - (title.right() + 12.0)).max(0.0);
        if max_stats_w > 0.0 {
            let stats = self.elide(painter, &stats, &stats_font, max_stats_w);
            painter.text(pos2(title.right() + 12.0, mid), Align2::LEFT_CENTER, stats, stats_font, p.faint);
        }
    }

    /// Natural height of the completed rows, including an expanded failure.
    fn completed_desired_height(&self, painter: &egui::Painter, inner_w: f32) -> f32 {
        let max_detail_w = (inner_w - ROW_TEXT_X - ROW_RIGHT_PAD).max(80.0);
        // Rows plus the 6 px tail spacer, plus the trough's 2 px top/bottom
        // inset, so a short history never spawns a scrollbar for its last row.
        let mut h = 10.0f32;
        for item in &self.completed {
            h += ROW_H;
            if let RowStatus::Failed { detail } = &item.status {
                if item.expanded {
                    let g = painter.layout(detail.clone(), theme::font_mono(11.0), Color32::WHITE, max_detail_w - 20.0);
                    h += g.size().y + DETAIL_PAD_Y + DETAIL_GAP;
                }
            }
        }
        h
    }

    fn draw_empty_state(&mut self, ui: &mut Ui, _ctx: &egui::Context, list_rect: Rect, time: f32, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().clone();
        let center = list_rect.center();
        let l_add = tr(lang, "add_files");
        let l_folder = tr(lang, "add_folder");
        let l_list = tr(lang, "load_list");

        // Short troughs (small window with the log open, or a long completed
        // list beneath) keep the whole call to action but drop the illustration.
        if list_rect.height() < 248.0 {
            painter.text(pos2(center.x, center.y - 27.0), Align2::CENTER_CENTER, tr(lang, "empty_title"), theme::font_semibold(15.5), p.text);
            painter.text(pos2(center.x, center.y - 4.0), Align2::CENTER_CENTER, tr(lang, "empty_body"), theme::font(12.5), p.muted);
            let f_primary = theme::font_semibold(12.5);
            let f_secondary = theme::font_semibold(12.0);
            let f_ghost = theme::font(12.0);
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

        painter.text(pos2(center.x, center.y - 6.0 + shift), Align2::CENTER_CENTER, tr(lang, "empty_title"), theme::font_semibold(18.0), p.text);
        painter.text(pos2(center.x, center.y + 20.0 + shift), Align2::CENTER_CENTER, tr(lang, "empty_body"), theme::font(13.0), p.muted);

        // Call to action row.
        let f_primary = theme::font_semibold(13.5);
        let f_secondary = theme::font_semibold(12.5);
        let f_ghost = theme::font(12.5);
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
        if self.button(ui, r_add, Id::new("empty_add_files"), l_add, Some(Icon::Plus), BtnKind::Primary, true, f_primary, 11).1 {
            actions.push(Action::AddFiles);
        }
        if self.button(ui, r_folder, Id::new("empty_add_folder"), l_folder, Some(Icon::Folder), BtnKind::Secondary, true, f_secondary, 11).1 {
            actions.push(Action::AddFolder);
        }
        if self.button(ui, r_list, Id::new("empty_load_list"), l_list, Some(Icon::List), BtnKind::Ghost, true, f_ghost, 11).1 {
            actions.push(Action::LoadList);
        }
        painter.text(
            pos2(center.x, by + h + 26.0),
            Align2::CENTER_CENTER,
            "MP4 · MOV · MKV · AVI · WMV · FLV · WEBM · M4V · MTS · M2TS",
            theme::font_mono(10.0),
            p.faint,
        );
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
        let input_allowed = self.trim_dialog.is_none() && self.subtitle_dialog.is_none() && !self.close_dialog && !self.update_needs_poll();
        let bg_resp = ui.interact(Rect::from_min_max(inner.min, inner.max), list_focus_id, Sense::click());

        let scroll_to = self.scroll_to_idx.take();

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
                    let right_w = ROW_STATUS_W;
                    let right_pad = ROW_RIGHT_PAD;

                    // Defensive: a pending-queue item should never carry an
                    // expanded error (failures move to the completed list),
                    // but keep the row growth logic harmless if one does.
                    let max_detail_w = (width - text_x_off - right_pad).max(80.0);
                    let detail_galley = match &self.queue[idx].status {
                        RowStatus::Failed { detail } if self.queue[idx].expanded => {
                            Some(painter.layout(detail.clone(), theme::font_mono(11.0), p.danger, max_detail_w - 20.0))
                        }
                        _ => None,
                    };
                    let detail_h = detail_galley.as_ref().map(|g| g.size().y + DETAIL_PAD_Y).unwrap_or(0.0);
                    let row_h = ROW_H + if detail_galley.is_some() { detail_h + DETAIL_GAP } else { 0.0 };
                    let (rect, row_resp) = ui.allocate_exact_size(vec2(width, row_h), Sense::click());
                    if scroll_to == Some(idx) {
                        ui.scroll_to_rect(rect, None);
                    }
                    let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
                    let selected = self.selected.contains(&idx);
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
                    painter.rect_filled(badge, CornerRadius::same(9), badge_fill);
                    painter.rect_stroke(badge, CornerRadius::same(9), Stroke::new(1.0, badge_border), StrokeKind::Inside);
                    let ext: String = self.queue[idx].ext.chars().take(4).collect();
                    let ext_font = theme::font_display(if ext.len() >= 4 { 9.5 } else { 10.5 });
                    painter.text(badge.center(), Align2::CENTER_CENTER, ext, ext_font, badge_fg);

                    // File name and source path. Both lines stop short of the
                    // right-hand status column: while a file is running that column
                    // holds the percentage, ETA and progress track, so a long path
                    // must elide here instead of running underneath the bar.
                    // Names stay regular weight in both troughs so the list reads
                    // as calm rows, not a wall of bold titles.
                    let item_id = self.queue[idx].id;
                    let name_font = theme::font(13.0);
                    let text_w_full = row_text_width(width, text_x_off, right_w, 24.0);
                    // Per-file processing chips ride at the right end of the first line
                    // in accent ink on a tinted pill: they are operational settings,
                    // not faint metadata. The name keeps a usable minimum before
                    // any chip is admitted; the trim chip has first priority.
                    let chip_font = theme::font_semibold(ROW_CHIP_FONT);
                    let chip_h = ROW_CHIP_H;
                    let chip_pad = ROW_CHIP_PAD_X;
                    let chip_gap = ROW_CHIP_GAP;
                    let mut chip_boxes: Vec<(String, f32)> = Vec::new();
                    let mut chip_total = 0.0f32;
                    for label in self.p0_row_chips(item_id) {
                        let cw = painter.layout_no_wrap(label.clone(), chip_font.clone(), Color32::WHITE).size().x + chip_pad * 2.0;
                        let next_total = chip_total + if chip_boxes.is_empty() { 0.0 } else { chip_gap } + cw;
                        if next_total <= (text_w_full - 96.0).max(0.0) {
                            chip_total = next_total;
                            chip_boxes.push((label, cw));
                        }
                    }
                    let text_w = text_w_full - if chip_total > 0.0 { chip_total + 12.0 } else { 0.0 };
                    let shown_name = self.elide(&painter, &self.queue[idx].name, &name_font, text_w);
                    let name_truncated = shown_name.ends_with('…') && shown_name != self.queue[idx].name;
                    painter.text(pos2(rect.left() + text_x_off, rect.top() + ROW_NAME_Y), Align2::LEFT_CENTER, shown_name, name_font, p.text);
                    let mut chip_x = rect.left() + text_x_off + text_w_full - chip_total;
                    for (label, cw) in &chip_boxes {
                        let chip = Rect::from_min_size(pos2(chip_x, rect.top() + ROW_NAME_Y - chip_h / 2.0), vec2(*cw, chip_h));
                        painter.rect_filled(chip, CornerRadius::same(13), p.accent_tint);
                        painter.rect_stroke(chip, CornerRadius::same(13), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                        painter.text(chip.center(), Align2::CENTER_CENTER, label, chip_font.clone(), p.accent_text);
                        chip_x += *cw + chip_gap;
                    }

                    // Second line: the source file path itself, plain and direct.
                    // It fits in full when there is room; an overlong path is
                    // middle-elided to keep the drive and file name in view, and
                    // hovering the row reveals the complete path.
                    let path_font = theme::font(11.5);
                    let source_path = self.queue[idx].path.clone();
                    let path_shown = self.elide_middle(&painter, &source_path, &path_font, text_w);
                    let path_truncated = path_shown != source_path;
                    painter.text(pos2(rect.left() + text_x_off, rect.top() + ROW_SUB_Y), Align2::LEFT_CENTER, path_shown, path_font, p.muted);

                    // Right-hand status column.
                    let rx_right = rect.right() - right_pad;
                    let rx0 = rx_right - right_w;
                    match &status_snapshot {
                        RowStatus::Pending => {
                            // Not started yet: a quiet waiting mark, never the word "done"
                            // and never the amber of active work.
                            let label = tr(lang, "list_pending");
                            let font = theme::font(11.5);
                            let lw = painter.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x;
                            painter.text(pos2(rx_right, cy), Align2::RIGHT_CENTER, label, font, p.muted);
                            painter.circle_stroke(pos2(rx_right - lw - 9.0, cy), 3.5, Stroke::new(1.25, p.faint));
                        }
                        RowStatus::Running { .. } if paused_row => {
                            // Frozen in place, not saved to disk and not running:
                            // no amber, animation or ETA. Show the position the
                            // user saw when pause took effect, in neutral tones.
                            let displayed = self
                                .batch
                                .as_ref()
                                .and_then(|b| b.item_ids.iter().position(|id| *id == self.queue[idx].id).and_then(|slot| b.displayed.get(slot).copied()))
                                .unwrap_or(0.0) as f32;
                            let frac = displayed.clamp(0.0, 1.0);
                            let pct_text = format!("{}%", (frac * 100.0).floor() as i64);
                            let pct_font = theme::font_display(15.5);
                            let pct_w = painter.layout_no_wrap(pct_text.clone(), pct_font.clone(), Color32::WHITE).size().x;
                            painter.text(pos2(rx0, rect.top() + 16.0), Align2::LEFT_CENTER, pct_text, pct_font, p.text);
                            let label = tr(lang, "paused");
                            let label_font = theme::font(11.0);
                            let lw = painter.layout_no_wrap(label.to_string(), label_font.clone(), Color32::WHITE).size().x;
                            let label_room = right_w - pct_w - 10.0;
                            if lw + 15.0 <= label_room {
                                painter.text(pos2(rx_right, rect.top() + 16.5), Align2::RIGHT_CENTER, label, label_font, p.muted);
                                let glyph = Rect::from_center_size(pos2(rx_right - lw - 10.0, rect.top() + 16.5), Vec2::splat(10.0));
                                icons::pause(&painter, glyph, p.muted, 1.0);
                            }
                            let track = Rect::from_min_size(pos2(rx0, rect.top() + 30.0), vec2(right_w, 4.0));
                            let rr = CornerRadius::same(2);
                            painter.rect_filled(track, rr, if p.dark { p.well } else { p.line });
                            if frac > 0.0 {
                                let fw = (track.width() * frac).min(track.width());
                                let fill = Rect::from_min_size(track.min, vec2(fw, track.height()));
                                painter.rect_filled(fill, rr, p.muted);
                            }
                        }
                        RowStatus::Running { pct, eta, finalizing } => {
                            let displayed = self
                                .batch
                                .as_ref()
                                .and_then(|b| b.item_ids.iter().position(|id| *id == self.queue[idx].id).and_then(|slot| b.displayed.get(slot).copied()))
                                .unwrap_or(0.0) as f32;
                            let frac = if pct.is_some() { displayed.clamp(0.0, 1.0) } else { 0.0 };
                            let pct_text = format!("{}%", (frac * 100.0).floor() as i64);
                            let eta_text = if *finalizing {
                                // The latched batch template names the real target
                                // container (MP4, MKV, WebM, MOV).
                                let container = self
                                    .batch
                                    .as_ref()
                                    .map(|b| b.template.container.display())
                                    .unwrap_or("");
                                tf(lang, "finalizing_container", &[("container", container)])
                            } else {
                                match eta {
                                    Some(e) => tf(lang, "eta_left", &[("eta", &progress::format_seconds(*e))]),
                                    None => tr(lang, "measuring").to_string(),
                                }
                            };
                            let pct_font = theme::font_display(15.5);
                            let pct_w = painter.layout_no_wrap(pct_text.clone(), pct_font.clone(), Color32::WHITE).size().x;
                            painter.text(pos2(rx0, rect.top() + 16.0), Align2::LEFT_CENTER, pct_text, pct_font, p.accent_text);
                            let eta_font = theme::font(11.0);
                            let eta_shown = self.elide(&painter, &eta_text, &eta_font, right_w - pct_w - 10.0);
                            painter.text(pos2(rx_right, rect.top() + 16.5), Align2::RIGHT_CENTER, eta_shown, eta_font, p.muted);
                            let track = Rect::from_min_size(pos2(rx0, rect.top() + 30.0), vec2(right_w, 4.0));
                            let rr = CornerRadius::same(2);
                            painter.rect_filled(track, rr, if p.dark { p.well } else { p.line });
                            if frac > 0.0 {
                                let fw = (track.width() * frac).min(track.width());
                                let fill = Rect::from_min_size(track.min, vec2(fw, track.height()));
                                painter.rect_filled(fill, rr, p.accent);
                            }
                        }
                        // Finished rows live in the completed list below.
                        RowStatus::Done { .. } | RowStatus::Failed { .. } => {}
                    }

                    // Expanded error details (pending rows never carry one).
                    if let Some(g) = detail_galley {
                        let box_rect = Rect::from_min_size(pos2(rect.left() + text_x_off, rect.top() + ROW_H), vec2(max_detail_w, detail_h));
                        painter.rect_filled(box_rect, CornerRadius::same(7), p.danger_tint);
                        painter.rect_stroke(box_rect, CornerRadius::same(7), Stroke::new(1.0, with_alpha(p.danger_border, 0.7)), StrokeKind::Inside);
                        painter.galley(pos2(box_rect.left() + 10.0, box_rect.top() + DETAIL_PAD_Y / 2.0), g, p.danger);
                    }

                    // Interaction: selection and reveal. Reveal carries the stable id so a
                    // popup opened while rows are still finishing cannot drift.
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
                    let busy = self.is_busy();
                    let l_remove = tr(lang, "menu_remove").to_string();
                    let l_clear = tr(lang, "clear_queue").to_string();
                    let l_reveal = tr(lang, "menu_reveal").to_string();
                    let l_copy = tr(lang, "menu_copy").to_string();
                    let l_open = tr(lang, "menu_open_output").to_string();
                    let has_output_dir = !self.output_text.trim().is_empty();
                    let l_trim = tr(lang, "action_trim").to_string();
                    let l_subs = tr(lang, "action_subtitles").to_string();
                    let can_trim_menu = !busy && !self.remux_only;
                    let can_subs_menu = !busy && self.output_content != OutputContent::AudioOnly;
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
                        if ui.add_enabled(!busy, egui::Button::new(&l_remove)).clicked() {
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
                        if ui.add_enabled(!busy, egui::Button::new(&l_clear)).clicked() {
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
            } else if del && !self.is_busy() {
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

    /// Finished attempts, newest first. These rows are history: hovering
    /// highlights them, the status chip reveals output or expands a failure,
    /// and nothing here is ever submitted again by pressing Start.
    fn draw_completed_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, list_rect: Rect, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let inner = list_rect.shrink2(vec2(1.0, 2.0));
        let inner_w = inner.width();
        let n = self.completed.len();
        let busy = self.is_busy();
        // Raw pointer checks for status chips bypass Response.clicked(), so
        // explicitly ignore them while a per-file modal owns the input.
        let input_allowed = self.trim_dialog.is_none() && self.subtitle_dialog.is_none() && !self.close_dialog && !self.update_needs_poll();

        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ScrollArea::vertical().id_salt("completed_rows_scroll").auto_shrink([false, false]).show(ui, |ui| {
                // Same zero-gap pitch as the pending queue.
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_width(inner_w);
                for idx in 0..n {
                    let painter = ui.painter().clone();
                    let width = inner_w;
                    let text_x_off = ROW_TEXT_X;
                    let right_w = ROW_STATUS_W;
                    let right_pad = ROW_RIGHT_PAD;

                    let max_detail_w = (width - text_x_off - right_pad).max(80.0);
                    let detail_galley = match &self.completed[idx].status {
                        RowStatus::Failed { detail } if self.completed[idx].expanded => {
                            Some(painter.layout(detail.clone(), theme::font_mono(11.0), p.danger, max_detail_w - 20.0))
                        }
                        _ => None,
                    };
                    let detail_h = detail_galley.as_ref().map(|g| g.size().y + DETAIL_PAD_Y).unwrap_or(0.0);
                    let row_h = ROW_H + if detail_galley.is_some() { detail_h + DETAIL_GAP } else { 0.0 };
                    let (rect, row_resp) = ui.allocate_exact_size(vec2(width, row_h), Sense::click());
                    let row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
                    let hovered = row_resp.hovered();
                    let cy = rect.top() + ROW_H / 2.0;

                    if idx + 1 < n {
                        let sep = Rect::from_min_max(pos2(rect.left() + text_x_off, rect.bottom() - 0.5), pos2(rect.right() - right_pad, rect.bottom() + 0.5));
                        painter.rect_filled(sep, CornerRadius::ZERO, p.line);
                    }
                    let bg_rect = Rect::from_min_max(pos2(rect.left() + 6.0, rect.top() + 2.0), pos2(rect.right() - 6.0, rect.bottom() - 2.0));
                    if hovered {
                        painter.rect_filled(bg_rect, CornerRadius::same(9), p.row_hover);
                    }

                    let status_snapshot = self.completed[idx].status.clone();
                    let item_id = self.completed[idx].id;
                    let (badge_fill, badge_border, badge_fg) = match &status_snapshot {
                        RowStatus::Done { .. } => (p.success_tint, p.success_border, p.success),
                        RowStatus::Failed { .. } => (p.danger_tint, p.danger_border, p.danger),
                        _ => (p.raised, p.line, p.muted),
                    };
                    let badge = Rect::from_min_size(pos2(rect.left() + 16.0, cy - ROW_BADGE / 2.0), Vec2::splat(ROW_BADGE));
                    painter.rect_filled(badge, CornerRadius::same(9), badge_fill);
                    painter.rect_stroke(badge, CornerRadius::same(9), Stroke::new(1.0, badge_border), StrokeKind::Inside);
                    let ext: String = self.completed[idx].ext.chars().take(4).collect();
                    let ext_font = theme::font_display(if ext.len() >= 4 { 9.5 } else { 10.5 });
                    painter.text(badge.center(), Align2::CENTER_CENTER, ext, ext_font, badge_fg);

                    // Same regular 13 px name as the pending trough; status chips keep
                    // their semibold weight, the file name does not compete with them.
                    let name_font = theme::font(13.0);
                    let text_w = row_text_width(width, text_x_off, right_w, 24.0);
                    let shown_name = self.elide(&painter, &self.completed[idx].name, &name_font, text_w);
                    let name_truncated = shown_name.ends_with('…') && shown_name != self.completed[idx].name;
                    painter.text(pos2(rect.left() + text_x_off, rect.top() + ROW_NAME_Y), Align2::LEFT_CENTER, shown_name, name_font, p.text);

                    // Destination line. A success shows where the finished file
                    // was actually written (green); a failure shows the output
                    // that was planned for that attempt, in neutral ink.
                    let folder_font = theme::font(11.5);
                    let (dest_folder, out_name, arrow_col, out_col) = match &status_snapshot {
                        RowStatus::Done { final_path } => {
                            let fp = Path::new(final_path);
                            (
                                fp.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
                                fp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                                p.success,
                                p.success,
                            )
                        }
                        _ => match self.completed[idx].planned.as_deref().filter(|s| !s.is_empty()) {
                            Some(planned) => {
                                let pp = Path::new(planned);
                                (
                                    pp.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
                                    pp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                                    p.faint,
                                    p.muted,
                                )
                            }
                            None => (self.completed[idx].folder.clone(), String::new(), p.faint, p.muted),
                        },
                    };
                    let line_y = rect.top() + ROW_SUB_Y;
                    let arrow_w = 11.0f32;
                    let arrow_gap = 6.0f32;
                    if !out_name.is_empty() {
                        let out_shown = self.elide(&painter, &out_name, &folder_font, text_w * 0.52);
                        let out_w = painter.layout_no_wrap(out_shown.clone(), folder_font.clone(), Color32::WHITE).size().x;
                        let folder_max = (text_w - out_w - arrow_w - arrow_gap * 2.0 - 2.0).max(24.0);
                        let folder_shown = self.elide_middle(&painter, &dest_folder, &folder_font, folder_max);
                        let fr = painter.text(pos2(rect.left() + text_x_off, line_y), Align2::LEFT_CENTER, folder_shown, folder_font.clone(), p.faint);
                        let arrow_rect = Rect::from_center_size(pos2(fr.right() + arrow_gap + arrow_w / 2.0, line_y), Vec2::splat(arrow_w));
                        icons::arrow_right(&painter, arrow_rect, arrow_col, 1.4);
                        painter.text(pos2(arrow_rect.right() + arrow_gap, line_y), Align2::LEFT_CENTER, out_shown, folder_font, out_col);
                    } else {
                        let folder_shown = self.elide_middle(&painter, &dest_folder, &folder_font, text_w);
                        painter.text(pos2(rect.left() + text_x_off, line_y), Align2::LEFT_CENTER, folder_shown, folder_font, p.faint);
                    }

                    // Right-hand status column: a worded chip, never colour alone.
                    let rx_right = rect.right() - right_pad;
                    let mut chip_rect: Option<Rect> = None;
                    match &status_snapshot {
                        RowStatus::Done { .. } => {
                            let label = tr(lang, "list_completed");
                            let font = theme::font_semibold(12.0);
                            let tw = painter.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x;
                            let cw = 13.0 + 5.5 + tw;
                            let chip = Rect::from_min_size(pos2(rx_right - cw - 6.0, cy - 12.0), vec2(cw + 12.0, 24.0));
                            chip_rect = Some(chip);
                            let cr = ui.interact(chip, Id::new(("completed_chip_done", idx)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            if cr.hovered() {
                                painter.rect_filled(chip, CornerRadius::same(7), p.success_tint);
                            }
                            icons::check(&painter, Rect::from_center_size(pos2(chip.left() + 12.5, cy), Vec2::splat(12.5)), p.success, 1.9);
                            painter.text(pos2(chip.right() - 12.0, cy), Align2::RIGHT_CENTER, label, font, p.success);
                            let _ = cr.on_hover_text(tr(lang, "show_output"));
                        }
                        RowStatus::Failed { .. } => {
                            let label = tr(lang, "list_failed");
                            let font = theme::font_semibold(12.0);
                            let tw = painter.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x;
                            let cw = 14.0 + 5.5 + tw + 12.5;
                            let chip = Rect::from_min_size(pos2(rx_right - cw - 6.0, cy - 12.0), vec2(cw + 12.0, 24.0));
                            chip_rect = Some(chip);
                            let cr = ui.interact(chip, Id::new(("completed_chip_failed", idx)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            if cr.hovered() {
                                painter.rect_filled(chip, CornerRadius::same(7), p.danger_tint);
                            }
                            icons::alert(&painter, Rect::from_center_size(pos2(chip.left() + 13.0, cy), Vec2::splat(13.0)), p.danger, 1.5);
                            painter.text(pos2(chip.left() + 23.5, cy), Align2::LEFT_CENTER, label, font, p.danger);
                            let chev = Rect::from_center_size(pos2(chip.right() - 12.5, cy), Vec2::splat(9.5));
                            if self.completed[idx].expanded {
                                icons::chevron_up(&painter, chev, p.danger, 1.6);
                            } else {
                                icons::chevron_down(&painter, chev, p.danger, 1.6);
                            }
                            let _ = cr.on_hover_text(tr(lang, "failed_detail"));
                        }
                        _ => {}
                    }

                    // Expanded error details, in place below the row.
                    if let Some(g) = detail_galley {
                        let box_rect = Rect::from_min_size(pos2(rect.left() + text_x_off, rect.top() + ROW_H), vec2(max_detail_w, detail_h));
                        painter.rect_filled(box_rect, CornerRadius::same(7), p.danger_tint);
                        painter.rect_stroke(box_rect, CornerRadius::same(7), Stroke::new(1.0, with_alpha(p.danger_border, 0.7)), StrokeKind::Inside);
                        painter.galley(pos2(box_rect.left() + 10.0, box_rect.top() + DETAIL_PAD_Y / 2.0), g, p.danger);
                    }

                    let pointer_in_chip = chip_rect
                        .map(|c| ctx.input(|i| i.pointer.interact_pos().map(|pos| c.contains(pos)).unwrap_or(false)))
                        .unwrap_or(false);
                    if input_allowed && row_resp.double_clicked() && !pointer_in_chip {
                        match &status_snapshot {
                            RowStatus::Done { .. } => actions.push(Action::RevealCompletedOutput(item_id)),
                            RowStatus::Failed { .. } => actions.push(Action::ToggleCompletedError(item_id)),
                            _ => {}
                        }
                    }
                    if let Some(chip) = chip_rect {
                        let clicked_now = input_allowed && ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().map(|pos| chip.contains(pos)).unwrap_or(false));
                        if clicked_now {
                            match &status_snapshot {
                                RowStatus::Done { .. } => actions.push(Action::RevealCompletedOutput(item_id)),
                                RowStatus::Failed { .. } => actions.push(Action::ToggleCompletedError(item_id)),
                                _ => {}
                            }
                        }
                    }

                    let source_path = self.completed[idx].path.clone();
                    let row_resp = if name_truncated { row_resp.on_hover_text(source_path.clone()) } else { row_resp };
                    let l_output = tr(lang, "show_output").to_string();
                    let l_retry = tr(lang, "menu_retry").to_string();
                    let l_reveal = tr(lang, "menu_reveal").to_string();
                    let l_copy = tr(lang, "menu_copy").to_string();
                    let l_remove = tr(lang, "menu_remove_completed").to_string();
                    let l_clear = tr(lang, "clear_completed").to_string();
                    let l_open = tr(lang, "menu_open_output").to_string();
                    let has_output_dir = !self.output_text.trim().is_empty();
                    let _ = row_resp.context_menu(|ui| {
                        ui.set_min_width(210.0);
                        match &status_snapshot {
                            RowStatus::Done { .. } => {
                                if ui.button(&l_output).clicked() {
                                    actions.push(Action::RevealCompletedOutput(item_id));
                                    ui.close();
                                }
                                ui.separator();
                            }
                            RowStatus::Failed { .. } => {
                                if ui.add_enabled(!busy, egui::Button::new(&l_retry)).clicked() {
                                    actions.push(Action::RequeueCompleted(item_id));
                                    ui.close();
                                }
                                ui.separator();
                            }
                            _ => {}
                        }
                        if ui.button(&l_reveal).clicked() {
                            actions.push(Action::RevealCompletedSource(item_id));
                            ui.close();
                        }
                        if ui.button(&l_copy).clicked() {
                            actions.push(Action::CopyPath(source_path.clone()));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(&l_remove).clicked() {
                            actions.push(Action::RemoveCompleted(item_id));
                            ui.close();
                        }
                        if ui.button(&l_clear).clicked() {
                            actions.push(Action::ClearCompleted);
                            ui.close();
                        }
                        if has_output_dir && ui.button(&l_open).clicked() {
                            actions.push(Action::OpenOutputFolder);
                            ui.close();
                        }
                    });
                }
                ui.add_space(6.0);
            });
        });
        let _ = ctx;
    }

    /// The conversion log as a complete native window: a quiet toolbar over
    /// scrollable lamp-black paper, every entry led by its local wall-clock
    /// time. Rendered through egui's immediate viewport (a real top-level
    /// window with its own focus, taskbar slot and close button), never into
    /// the main window's queue column.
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
        painter.text(pos2(hx + 25.0, hcy), Align2::LEFT_CENTER, title, theme::font_semibold(13.5), p.text);

        let small_font = theme::font_semibold(12.0);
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
        let font = theme::font_mono(12.0);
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
                    for (i, line) in lines.iter().enumerate() {
                        let stamp_col = txt_palette.faint;
                        let msg_col = match line.tone {
                            LogTone::Normal => txt_palette.muted,
                            LogTone::Dim => txt_palette.faint,
                            LogTone::Good => txt_palette.success,
                            LogTone::Bad => txt_palette.danger,
                            LogTone::Accent => txt_palette.accent_text,
                        };
                        job.append(&format!("[{}] ", line.stamp), 0.0, egui::text::TextFormat::simple(font.clone(), stamp_col));
                        job.append(&line.text, 0.0, egui::text::TextFormat::simple(font.clone(), msg_col));
                        if i != last {
                            job.append("\n", 0.0, egui::text::TextFormat::simple(font.clone(), stamp_col));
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
                let _ = ui.add(editor);
            });
        });
    }
}

#[cfg(test)]
mod row_layout_tests {
    use super::{
        row_text_width, split_troughs, COMPLETED_EMPTY_H, COMPLETED_HEADER_H, EMPTY_QUEUE_MIN_H, ROW_CHIP_FONT, ROW_CHIP_H,
        ROW_H, ROW_RIGHT_PAD, ROW_STATUS_W, ROW_TEXT_X, SECTION_GAP,
    };

    fn rows_that_fit(outer_h: f32) -> usize {
        ((outer_h - 4.0) / ROW_H).floor().max(0.0) as usize
    }

    fn completed_height_for(n: usize) -> f32 {
        10.0 + n as f32 * ROW_H
    }

    /// The destination line once ran under the running row's progress track.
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

    /// Region height available to the two troughs in the default 1220x820
    /// window (header 62, footer 88, toolbar/padding chrome 46) without the log.
    const DEFAULT_REGION_H: f32 = 820.0 - 62.0 - 88.0 - 46.0;

    /// Two troughs share one column now, so rows stay compact: at least ten
    /// pending rows fit in the default window even while the completed
    /// placeholder is present.
    #[test]
    fn compact_rows_fit_at_least_ten_tasks() {
        assert!(ROW_H <= 46.0);
        // The app has no UI scale control: processing chips must be readable at 100%.
        assert!(ROW_CHIP_FONT >= 12.0 && ROW_CHIP_H >= 26.0, "chip readability must not regress to tiny metadata");
        let (queue_h, completed_h) = split_troughs(DEFAULT_REGION_H, 12, true, 0.0);
        assert_eq!(completed_h, COMPLETED_EMPTY_H);
        assert_eq!(queue_h + SECTION_GAP + COMPLETED_HEADER_H + completed_h, DEFAULT_REGION_H);
        let visible_pending = rows_that_fit(queue_h);
        assert!(visible_pending >= 10, "only {visible_pending} pending rows visible");
    }

    /// Finished history is not starved by an empty pending trough: once the
    /// queue is empty, the slim call to action yields the column to history.
    #[test]
    fn completed_history_takes_the_free_space_when_queue_is_empty() {
        for n in [1usize, 4, 12, 60] {
            let desired = completed_height_for(n);
            let (queue_h, completed_h) = split_troughs(DEFAULT_REGION_H, 0, false, desired);
            assert_eq!(queue_h + SECTION_GAP + COMPLETED_HEADER_H + completed_h, DEFAULT_REGION_H);
            assert!(queue_h >= EMPTY_QUEUE_MIN_H || n < 6, "n={n}: queue {queue_h}");
            if desired <= DEFAULT_REGION_H - SECTION_GAP - COMPLETED_HEADER_H - EMPTY_QUEUE_MIN_H {
                assert_eq!(completed_h, desired, "n={n}: history should get all its rows without scrolling");
            } else {
                assert!(rows_that_fit(completed_h) >= 9, "n={n}: only {} completed rows visible", rows_that_fit(completed_h));
            }
        }
    }

    /// A short pending queue is never padded out at the expense of history.
    #[test]
    fn small_pending_queue_gives_the_rest_to_completed() {
        let desired = completed_height_for(12);
        let (queue_h, completed_h) = split_troughs(DEFAULT_REGION_H, 1, false, desired);
        assert_eq!(queue_h, ROW_H + 10.0, "one pending row takes only its own height");
        assert!(rows_that_fit(completed_h) >= 10, "only {} completed rows visible", rows_that_fit(completed_h));

        let (queue_h, completed_h) = split_troughs(DEFAULT_REGION_H, 6, false, desired);
        assert_eq!(queue_h, 6.0 * ROW_H + 10.0);
        assert!(rows_that_fit(queue_h) >= 6);
        assert!(rows_that_fit(completed_h) >= 6);
    }

    /// When both lists are full, the active queue keeps the larger share and
    /// history still shows several rows.
    #[test]
    fn full_lists_split_without_gaps_and_queue_keeps_priority() {
        for region_h in [DEFAULT_REGION_H, 416.0, 290.0] {
            let desired = completed_height_for(40);
            let (queue_h, completed_h) = split_troughs(region_h, 40, false, desired);
            let room = region_h - SECTION_GAP - COMPLETED_HEADER_H;
            assert!((queue_h + completed_h - room).abs() < 1e-3, "region {region_h}: {queue_h} + {completed_h} != {room}");
            assert!(queue_h >= completed_h, "queue should keep priority at region {region_h}");
            assert!(rows_that_fit(completed_h) >= 1, "history vanished at region {region_h}");
        }
    }
}