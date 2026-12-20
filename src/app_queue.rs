// Included in app.rs: the conversion queue, list rows, empty state and log drawer.

impl ConverterApp {
    fn selection_click(&mut self, ctx: &egui::Context, idx: usize, mods: egui::Modifiers) {
        let n = self.files.len();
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
        let top = area.top() + 16.0;
        let header_mid = top + 17.0;
        let row_top = top + 34.0;
        let busy = self.is_busy();

        // Title and live collection stats.
        let title_font = theme::font_semibold(16.0);
        let title_rect = painter.text(pos2(x0, header_mid), Align2::LEFT_CENTER, tr(lang, "sec_queue"), title_font, p.text);
        let stats_max_right;
        let btn_font = theme::font_semibold(12.5);

        if !self.files.is_empty() {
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
                rx -= w_rem + 10.0;
                if self.button(ui, r_rem, Id::new("btn_remove_sel"), rem_label, Some(Icon::Trash), BtnKind::Secondary, !busy, btn_font.clone(), 8).1 {
                    actions.push(Action::RemoveSelected);
                }
                let sel_label = tf(lang, "status_selected", &[("n", &self.selected.len().to_string())]);
                let sel_font = theme::font(12.5);
                let sel_w = painter.layout_no_wrap(sel_label.clone(), sel_font.clone(), Color32::WHITE).size().x;
                painter.text(pos2(rx - 4.0, header_mid), Align2::RIGHT_CENTER, sel_label, sel_font, p.muted);
                stats_max_right = rx - 4.0 - sel_w - 18.0;
            } else {
                // Clear list: labelled normally, icon-only when space is tight.
                let labelled = w >= 790.0;
                let clear_label = if labelled { tr(lang, "clear_list") } else { "" };
                let w_clear = if labelled { self.measure_button(ui, clear_label, Some(Icon::Trash), btn_font.clone(), 11.0) } else { 36.0 };
                let r_clear = Rect::from_min_size(pos2(rx - w_clear, header_mid - 16.0), vec2(w_clear, 32.0));
                rx -= w_clear + 6.0;
                let (cresp, cclick) = self.button(ui, r_clear, Id::new("btn_clear_list"), clear_label, Some(Icon::Trash), BtnKind::Ghost, !busy, btn_font.clone(), 8);
                if !labelled {
                    let _ = cresp.on_hover_text(tr(lang, "clear_list"));
                }
                if cclick {
                    actions.push(Action::ClearList);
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
            for f in &self.files {
                match f.size {
                    Some(s) => total_bytes += s,
                    None => unknown += 1,
                }
            }
            let mut stats = tf(lang, "list_stats", &[("n", &self.files.len().to_string()), ("size", &progress::format_size(total_bytes))]);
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

        // Bottom region: queue list, plus the log drawer when open.
        let bottom = area.bottom() - 16.0;
        let avail_h = (bottom - y).max(80.0);
        let log_h = if self.show_log { (avail_h * 0.32).clamp(108.0, 184.0) } else { 0.0 };
        let list_bottom = if self.show_log { bottom - log_h - 12.0 } else { bottom };
        let list_rect = Rect::from_min_max(pos2(x0, y), pos2(right, list_bottom.max(y + 60.0)));

        painter.rect_filled(list_rect, CornerRadius::same(14), p.surface);
        if self.files.is_empty() {
            let border_col = if drop_hover { p.accent } else { with_alpha(p.accent_border, if p.dark { 0.9 } else { 0.85 }) };
            draw_dashed_round_rect(&painter, list_rect.shrink(0.75), 14.0, 6.0, 5.0, Stroke::new(1.2, border_col));
            self.draw_empty_state(ui, ctx, list_rect, time, actions);
        } else {
            painter.rect_stroke(list_rect, CornerRadius::same(14), Stroke::new(1.0, p.line), StrokeKind::Inside);
            self.draw_rows(ui, ctx, list_rect, actions);
        }

        if self.show_log {
            let log_rect = Rect::from_min_max(pos2(x0, list_bottom + 12.0), pos2(right, bottom));
            self.draw_log(ui, ctx, log_rect, actions);
        }
    }

    fn draw_empty_state(&mut self, ui: &mut Ui, _ctx: &egui::Context, list_rect: Rect, time: f32, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().clone();
        let center = list_rect.center();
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
        let l_add = tr(lang, "add_files");
        let l_folder = tr(lang, "add_folder");
        let l_list = tr(lang, "load_list");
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

    fn draw_rows(&mut self, ui: &mut Ui, ctx: &egui::Context, list_rect: Rect, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let inner = list_rect.shrink2(vec2(1.0, 2.0));
        let inner_w = inner.width();
        let n = self.files.len();

        // Keyboard focus target for the list as a whole.
        let list_focus_id = Id::new("queue_list_focus");
        let bg_resp = ui.interact(Rect::from_min_max(inner.min, inner.max), list_focus_id, Sense::click());

        let scroll_to = self.scroll_to_idx.take();

        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ScrollArea::vertical().id_salt("queue_rows_scroll").auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(inner_w);
                for idx in 0..n {
                    let painter = ui.painter().clone();
                    let width = inner_w;
                    let text_x_off = 70.0f32;
                    let right_w = 196.0f32;
                    let right_pad = 16.0f32;

                    // Pre-lay-out any expanded error so the row can grow.
                    let max_detail_w = (width - text_x_off - right_pad).max(80.0);
                    let detail_galley = match &self.files[idx].status {
                        RowStatus::Failed { detail } if self.files[idx].expanded => {
                            Some(painter.layout(detail.clone(), theme::font_mono(11.0), p.danger, max_detail_w - 20.0))
                        }
                        _ => None,
                    };
                    let detail_h = detail_galley.as_ref().map(|g| g.size().y + 12.0).unwrap_or(0.0);
                    let row_h = ROW_H + if detail_galley.is_some() { detail_h + 10.0 } else { 0.0 };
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

                    // Status-dependent badge colour.
                    let status_snapshot = self.files[idx].status.clone();
                    let (badge_fill, badge_border, badge_fg) = match &status_snapshot {
                        RowStatus::Pending => (p.raised, p.line, p.muted),
                        RowStatus::Running { .. } => (p.accent_tint, p.accent_border, p.accent_text),
                        RowStatus::Done { .. } => (p.success_tint, p.success_border, p.success),
                        RowStatus::Failed { .. } => (p.danger_tint, p.danger_border, p.danger),
                    };
                    let badge = Rect::from_min_size(pos2(rect.left() + 16.0, cy - 20.0), Vec2::splat(40.0));
                    painter.rect_filled(badge, CornerRadius::same(10), badge_fill);
                    painter.rect_stroke(badge, CornerRadius::same(10), Stroke::new(1.0, badge_border), StrokeKind::Inside);
                    let ext: String = self.files[idx].ext.chars().take(4).collect();
                    let ext_font = theme::font_display(if ext.len() >= 4 { 10.0 } else { 11.0 });
                    painter.text(badge.center(), Align2::CENTER_CENTER, ext, ext_font, badge_fg);

                    // File name and destination line.
                    let name_font = theme::font_semibold(14.0);
                    let avail_text_w = (width - text_x_off - right_w - 24.0).max(80.0);
                    let shown_name = self.elide(&painter, &self.files[idx].name, &name_font, avail_text_w);
                    let name_truncated = shown_name.ends_with('…') && shown_name != self.files[idx].name;
                    painter.text(pos2(rect.left() + text_x_off, rect.top() + 21.0), Align2::LEFT_CENTER, shown_name, name_font, p.text);

                    let folder_font = theme::font(12.0);
                    let folder = self.files[idx].folder.clone();
                    let output_name: Option<String> = match &status_snapshot {
                        RowStatus::Done { final_path } => Path::new(final_path).file_name().map(|s| s.to_string_lossy().into_owned()),
                        _ => self.preview_finals.get(idx).map(|fp| Path::new(fp).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
                    };
                    let line_y = rect.top() + 42.5;
                    let full_line_w = (width - text_x_off - right_pad).max(80.0);
                    let arrow_w = 11.0f32;
                    let arrow_gap = 6.0f32;
                    if let Some(out_name) = output_name.filter(|s| !s.is_empty()) {
                        let out_shown = self.elide(&painter, &out_name, &folder_font, full_line_w * 0.52);
                        let out_w = painter.layout_no_wrap(out_shown.clone(), folder_font.clone(), Color32::WHITE).size().x;
                        let folder_max = (full_line_w - out_w - arrow_w - arrow_gap * 2.0 - 2.0).max(24.0);
                        let folder_shown = self.elide_middle(&painter, &folder, &folder_font, folder_max);
                        let fr = painter.text(pos2(rect.left() + text_x_off, line_y), Align2::LEFT_CENTER, folder_shown, folder_font.clone(), p.faint);
                        let arrow_col = match &status_snapshot {
                            RowStatus::Done { .. } => p.success,
                            RowStatus::Running { .. } => p.accent_border,
                            _ => p.faint,
                        };
                        let arrow_rect = Rect::from_center_size(pos2(fr.right() + arrow_gap + arrow_w / 2.0, line_y), Vec2::splat(arrow_w));
                        icons::arrow_right(&painter, arrow_rect, arrow_col, 1.4);
                        let out_col = match &status_snapshot {
                            RowStatus::Done { .. } => p.success,
                            _ => p.muted,
                        };
                        painter.text(pos2(arrow_rect.right() + arrow_gap, line_y), Align2::LEFT_CENTER, out_shown, folder_font, out_col);
                    } else {
                        let folder_shown = self.elide_middle(&painter, &folder, &folder_font, full_line_w);
                        painter.text(pos2(rect.left() + text_x_off, line_y), Align2::LEFT_CENTER, folder_shown, folder_font, p.faint);
                    }

                    // Right-hand status column.
                    let rx_right = rect.right() - right_pad;
                    let rx0 = rx_right - right_w;
                    let mut chip_rect: Option<Rect> = None;
                    match &status_snapshot {
                        RowStatus::Pending => {
                            let label = tr(lang, "list_pending");
                            let font = theme::font(12.0);
                            let lw = painter.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x;
                            painter.text(pos2(rx_right, cy), Align2::RIGHT_CENTER, label, font, p.muted);
                            painter.circle_stroke(pos2(rx_right - lw - 10.0, cy), 4.0, Stroke::new(1.3, p.faint));
                        }
                        RowStatus::Running { pct, eta } => {
                            let displayed = self.batch.as_ref().and_then(|b| b.displayed.get(idx).copied()).unwrap_or(0.0) as f32;
                            let frac = if pct.is_some() { displayed.clamp(0.0, 1.0) } else { 0.0 };
                            let pct_text = format!("{}%", (frac * 100.0).floor() as i64);
                            let eta_text = match eta {
                                Some(e) => tf(lang, "eta_left", &[("eta", &progress::format_seconds(*e))]),
                                None => tr(lang, "measuring").to_string(),
                            };
                            let pct_font = theme::font_display(17.0);
                            let pct_w = painter.layout_no_wrap(pct_text.clone(), pct_font.clone(), Color32::WHITE).size().x;
                            painter.text(pos2(rx0, rect.top() + 21.5), Align2::LEFT_CENTER, pct_text, pct_font, p.accent_text);
                            let eta_font = theme::font(11.5);
                            let eta_shown = self.elide(&painter, &eta_text, &eta_font, right_w - pct_w - 10.0);
                            painter.text(pos2(rx_right, rect.top() + 22.0), Align2::RIGHT_CENTER, eta_shown, eta_font, p.muted);
                            let track = Rect::from_min_size(pos2(rx0, rect.top() + 36.0), vec2(right_w, 5.0));
                            let rr = CornerRadius::same(3);
                            painter.rect_filled(track, rr, if p.dark { p.well } else { p.line });
                            if frac > 0.0 {
                                let fw = (track.width() * frac).min(track.width());
                                let fill = Rect::from_min_size(track.min, vec2(fw, track.height()));
                                painter.rect_filled(fill, rr, p.accent);
                            }
                        }
                        RowStatus::Done { .. } => {
                            let label = tr(lang, "done");
                            let font = theme::font_semibold(12.5);
                            let tw = painter.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x;
                            let cw = 13.0 + 6.0 + tw;
                            let chip = Rect::from_min_size(pos2(rx_right - cw - 6.0, cy - 13.0), vec2(cw + 12.0, 26.0));
                            chip_rect = Some(chip);
                            let cr = ui.interact(chip, Id::new(("chip_done", idx)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            if cr.hovered() {
                                painter.rect_filled(chip, CornerRadius::same(7), p.success_tint);
                            }
                            icons::check(&painter, Rect::from_center_size(pos2(chip.left() + 12.5, cy), Vec2::splat(13.0)), p.success, 1.9);
                            painter.text(pos2(chip.right() - 12.0, cy), Align2::RIGHT_CENTER, label, font, p.success);
                            let _ = cr.on_hover_text(tr(lang, "show_output"));
                        }
                        RowStatus::Failed { .. } => {
                            let label = tr(lang, "list_failed");
                            let font = theme::font_semibold(12.5);
                            let tw = painter.layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE).size().x;
                            let cw = 14.0 + 6.0 + tw + 13.0;
                            let chip = Rect::from_min_size(pos2(rx_right - cw - 6.0, cy - 13.0), vec2(cw + 12.0, 26.0));
                            chip_rect = Some(chip);
                            let cr = ui.interact(chip, Id::new(("chip_failed", idx)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                            if cr.hovered() {
                                painter.rect_filled(chip, CornerRadius::same(7), p.danger_tint);
                            }
                            icons::alert(&painter, Rect::from_center_size(pos2(chip.left() + 13.0, cy), Vec2::splat(14.0)), p.danger, 1.5);
                            painter.text(pos2(chip.left() + 24.0, cy), Align2::LEFT_CENTER, label, font, p.danger);
                            let chev = Rect::from_center_size(pos2(chip.right() - 13.0, cy), Vec2::splat(10.0));
                            if self.files[idx].expanded {
                                icons::chevron_up(&painter, chev, p.danger, 1.6);
                            } else {
                                icons::chevron_down(&painter, chev, p.danger, 1.6);
                            }
                            let _ = cr.on_hover_text(tr(lang, "failed_detail"));
                        }
                    }

                    // Expanded error details.
                    if let Some(g) = detail_galley {
                        let box_rect = Rect::from_min_size(pos2(rect.left() + text_x_off, rect.top() + ROW_H), vec2(max_detail_w, detail_h));
                        painter.rect_filled(box_rect, CornerRadius::same(7), p.danger_tint);
                        painter.rect_stroke(box_rect, CornerRadius::same(7), Stroke::new(1.0, with_alpha(p.danger_border, 0.7)), StrokeKind::Inside);
                        painter.galley(pos2(box_rect.left() + 10.0, box_rect.top() + 6.0), g, p.danger);
                    }

                    // Interaction: selection, reveal, error toggle.
                    let pointer_in_chip = chip_rect
                        .map(|c| ctx.input(|i| i.pointer.interact_pos().map(|pos| c.contains(pos)).unwrap_or(false)))
                        .unwrap_or(false);
                    if row_resp.double_clicked() && !pointer_in_chip {
                        actions.push(Action::RevealSource(idx));
                    } else if row_resp.clicked() && !pointer_in_chip {
                        let mods = ctx.input(|i| i.modifiers);
                        self.selection_click(ctx, idx, mods);
                    }
                    if let Some(chip) = chip_rect {
                        let clicked_now = ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().map(|pos| chip.contains(pos)).unwrap_or(false));
                        if clicked_now {
                            match &status_snapshot {
                                RowStatus::Done { .. } => actions.push(Action::RevealOutput(idx)),
                                RowStatus::Failed { .. } => actions.push(Action::ToggleError(idx)),
                                _ => {}
                            }
                        }
                    }
                    if row_resp.secondary_clicked() && !self.selected.contains(&idx) {
                        self.selected.clear();
                        self.selected.insert(idx);
                        self.anchor_idx = Some(idx);
                        self.focus_idx = Some(idx);
                    }

                    let source_path = self.files[idx].path.clone();
                    let row_resp = if name_truncated { row_resp.on_hover_text(source_path.clone()) } else { row_resp };

                    // Right-click menu: everything the list is expected to answer to.
                    let busy = self.is_busy();
                    let l_remove = tr(lang, "menu_remove").to_string();
                    let l_clear = tr(lang, "menu_clear").to_string();
                    let l_reveal = tr(lang, "menu_reveal").to_string();
                    let l_copy = tr(lang, "menu_copy").to_string();
                    let l_open = tr(lang, "menu_open_output").to_string();
                    let l_output = tr(lang, "show_output").to_string();
                    let has_output_dir = !self.output_text.trim().is_empty();
                    let is_done = matches!(status_snapshot, RowStatus::Done { .. });
                    let _ = row_resp.context_menu(|ui| {
                        ui.set_min_width(200.0);
                        if is_done {
                            if ui.button(&l_output).clicked() {
                                actions.push(Action::RevealOutput(idx));
                                ui.close();
                            }
                            ui.separator();
                        }
                        if ui.add_enabled(!busy, egui::Button::new(&l_remove)).clicked() {
                            actions.push(Action::RemoveSelected);
                            ui.close();
                        }
                        if ui.button(&l_reveal).clicked() {
                            actions.push(Action::RevealSource(idx));
                            ui.close();
                        }
                        ui.separator();
                        if ui.button(&l_copy).clicked() {
                            actions.push(Action::CopyPath(source_path.clone()));
                            ui.close();
                        }
                        ui.separator();
                        if ui.add_enabled(!busy, egui::Button::new(&l_clear)).clicked() {
                            actions.push(Action::ClearList);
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

        // Keyboard navigation while the list holds focus.
        let list_focused = ctx.memory(|m| m.has_focus(list_focus_id)) || bg_resp.has_focus();
        if list_focused && n > 0 {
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

    fn draw_log(&mut self, ui: &mut Ui, ctx: &egui::Context, rect: Rect, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let painter = ui.painter().clone();
        painter.rect_filled(rect, CornerRadius::same(12), p.well);
        painter.rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, p.line), StrokeKind::Inside);

        // Drawer header.
        let header = Rect::from_min_max(rect.min, pos2(rect.right(), rect.top() + 34.0));
        painter.hline(header.x_range().shrink(1.0), header.bottom() - 0.5, Stroke::new(1.0, p.line));
        let hcy = header.center().y;
        let hx = header.left() + 14.0;
        icons::list(&painter, Rect::from_center_size(pos2(hx + 7.0, hcy), Vec2::splat(13.0)), p.muted, 1.4);
        let count = self.log.len();
        let title = format!("{}  ·  {}", tr(lang, "log_title"), count);
        painter.text(pos2(hx + 20.0, hcy), Align2::LEFT_CENTER, title, theme::font_semibold(12.0), p.muted);

        let small_font = theme::font_semibold(11.5);
        let mut rx = header.right() - 8.0;
        let close_r = Rect::from_center_size(pos2(rx - 15.0, hcy), vec2(30.0, 24.0));
        rx -= 34.0;
        let cr = ui.interact(close_r, Id::new("log_hide"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if cr.hovered() {
            painter.rect_filled(close_r, CornerRadius::same(6), p.raised);
        }
        icons::chevron_down(&painter, Rect::from_center_size(close_r.center(), Vec2::splat(11.0)), if cr.hovered() { p.text } else { p.muted }, 1.6);
        let cr = cr.on_hover_text(tr(lang, "hide_log"));
        if cr.clicked() {
            actions.push(Action::ToggleLog);
        }

        // Copy log.
        let copy_label = if self.copied_at.is_some() { tr(lang, "copied") } else { tr(lang, "copy_log") };
        let cw = self.measure_button(ui, copy_label, Some(Icon::Copy), small_font.clone(), 9.0);
        let copy_r = Rect::from_min_size(pos2(rx - cw, hcy - 12.0), vec2(cw, 24.0));
        rx -= cw + 4.0;
        if self.button(ui, copy_r, Id::new("log_copy"), copy_label, Some(Icon::Copy), BtnKind::Ghost, !self.log.is_empty(), small_font.clone(), 6).1 {
            actions.push(Action::CopyLog);
        }

        // Clear log.
        let clear_label = tr(lang, "clear_log");
        let clw = self.measure_button(ui, clear_label, None, small_font.clone(), 9.0);
        let clear_r = Rect::from_min_size(pos2(rx - clw, hcy - 12.0), vec2(clw, 24.0));
        if self.button(ui, clear_r, Id::new("log_clear"), clear_label, None, BtnKind::Ghost, !self.log.is_empty(), small_font, 6).1 {
            actions.push(Action::ClearLog);
        }

        // Scrollable monospace paper.
        let body = Rect::from_min_max(pos2(rect.left() + 1.0, header.bottom() + 1.0), pos2(rect.right() - 1.0, rect.bottom() - 1.0));
        let stick = self.log_stick;
        let lines: Vec<LogLine> = self.log.clone();
        let wrap_w = (body.width() - 28.0).max(80.0);
        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
            let mut sa = ScrollArea::vertical().id_salt("log_scroll").auto_shrink([false, false]);
            if stick {
                sa = sa.stick_to_bottom(true);
            }
            sa.show(ui, |ui| {
                ui.add_space(6.0);
                for line in &lines {
                    let col = match line.tone {
                        LogTone::Normal => p.muted,
                        LogTone::Dim => p.faint,
                        LogTone::Good => p.success,
                        LogTone::Bad => p.danger,
                        LogTone::Accent => p.accent_text,
                    };
                    let g = ui.painter().layout(line.text.clone(), theme::font_mono(11.5), col, wrap_w);
                    let (r, _) = ui.allocate_exact_size(vec2(body.width(), g.size().y + 1.0), Sense::hover());
                    ui.painter().galley(pos2(r.left() + 14.0, r.top()), g, col);
                }
                ui.add_space(6.0);
            });
        });
        // Soft top edge: when the log is scrolled to the newest line, the
        // half-visible oldest line fades into the drawer instead of being cut.
        let fade_h = 10.0f32;
        let mut fade = egui::Mesh::default();
        fade.colored_vertex(pos2(body.left(), body.top()), p.well);
        fade.colored_vertex(pos2(body.right(), body.top()), p.well);
        fade.colored_vertex(pos2(body.left(), body.top() + fade_h), with_alpha(p.well, 0.0));
        fade.colored_vertex(pos2(body.right(), body.top() + fade_h), with_alpha(p.well, 0.0));
        fade.add_triangle(0, 1, 2);
        fade.add_triangle(2, 1, 3);
        painter.add(egui::Shape::mesh(fade));
        let _ = ctx;
    }
}