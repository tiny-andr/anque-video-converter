// Included in app.rs: the output-settings sidebar.

impl ConverterApp {
    fn output_path_valid(&self) -> bool {
        let t = self.output_text.trim();
        !t.is_empty() && Path::new(t).is_dir()
    }

    fn sidebar_content_height(&self) -> f32 {
        let mut y = 0.0f32;
        y += 20.0 + 12.0; // title row
        y += 68.0 + 16.0; // target format card
        y += 18.0 + 6.0 + 26.0 * 5.0 + 12.0; // encoder header + five rows + gap
        y += 18.0 + 6.0 + 32.0 + 6.0 + 16.0 + 14.0; // quality
        y += 18.0 + 6.0 + 32.0 + 6.0 + 16.0 + 14.0; // resolution
        y += 18.0 + 6.0 + 32.0 + 6.0 + 16.0 + 14.0; // file name
        y += 32.0 + 14.0; // parallel files
        y += 18.0 + 6.0 + 34.0; // save-to header + path well
        y += if self.output_path_valid() { 6.0 } else { 6.0 + 16.0 };
        y += 28.0 + 7.0 + 15.0 + 2.0; // buttons + naming note
        y
    }

    fn draw_sidebar(&mut self, ui: &mut Ui, _ctx: &egui::Context, rect: Rect, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let time = ui.input(|i| i.time) as f32;
        let painter = ui.painter().clone();
        painter.rect_filled(rect, CornerRadius::ZERO, p.panel);
        painter.vline(rect.left() + 0.5, rect.y_range(), Stroke::new(1.0, p.line));

        let pad_x = 22.0f32;
        let inner = Rect::from_min_max(pos2(rect.left() + pad_x, rect.top() + 14.0), pos2(rect.right() - pad_x, rect.bottom() - 8.0));
        let content_h = self.sidebar_content_height();
        // When the panel overflows (small windows), leave a gutter on the right
        // for the floating scroll bar so it never sits on top of a status label.
        let gutter = if content_h > inner.height() { 16.0 } else { 0.0 };
        let content_w = (inner.width() - gutter).max(120.0);
        let busy = self.is_busy();
        let active = self.batch.as_ref().map(|b| (b.backend_key, b.quality, b.resolution, b.file_name_mode));

        ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
            ScrollArea::vertical().id_salt("settings_scroll").auto_shrink([false, false]).show(ui, |ui| {
                // Paint with the scroll area's own painter: its clip rectangle keeps
                // scrolled content inside the panel instead of over the header/footer.
                let painter = ui.painter().clone();
                ui.set_width(content_w);
                let (area, _) = ui.allocate_exact_size(vec2(content_w, content_h), Sense::hover());
                let x = area.left();
                let w = area.width();
                let mut y = area.top();

                // ---------------------------------------------------------- title
                painter.text(pos2(x, y + 10.0), Align2::LEFT_CENTER, tr(lang, "sec_output"), theme::font_semibold(15.5), p.text);
                painter.text(pos2(x + w, y + 10.0), Align2::RIGHT_CENTER, format!("v{}", update::CURRENT_VERSION), theme::font_mono(10.0), p.faint);
                y += 20.0 + 12.0;

                // ---------------------------------------------------------- target format label card
                let card = Rect::from_min_size(pos2(x, y), vec2(w, 68.0));
                let card_fill = icons::lerp_color(p.label_bg_top, p.label_bg_bottom, 0.45);
                painter.rect_filled(card, CornerRadius::same(12), card_fill);
                painter.rect_stroke(card, CornerRadius::same(12), Stroke::new(1.0, p.label_border), StrokeKind::Inside);
                // Lighter upper lip, like light catching the top of a film label.
                painter.hline(egui::Rangef::new(card.left() + 14.0, card.right() - 14.0), card.top() + 1.5, Stroke::new(1.0, with_alpha(p.label_text, if p.dark { 0.22 } else { 0.18 })));
                painter.text(pos2(x + w - 16.0, y + 21.0), Align2::RIGHT_CENTER, tr(lang, "target_format"), theme::font_semibold(11.0), p.label_dim);
                let r_av1 = painter.text(pos2(x + 16.0, y + 27.0), Align2::LEFT_CENTER, "AV1", theme::font_display(28.0), p.label_text);
                let arrow = Rect::from_center_size(pos2(r_av1.right() + 17.0, y + 28.0), Vec2::splat(14.0));
                icons::arrow_right(&painter, arrow, p.label_dim, 1.8);
                painter.text(pos2(arrow.right() + 9.0, y + 28.0), Align2::LEFT_CENTER, "MP4", theme::font_display(17.0), p.label_dim);
                let desc_font = theme::font(11.0);
                let desc = tf(lang, "target_codec_desc", &[("kbps", audio_kbps(self.quality))]);
                let desc = self.elide(&painter, &desc, &desc_font, w - 32.0);
                painter.text(pos2(x + 16.0, y + 53.0), Align2::LEFT_CENTER, desc, desc_font, p.label_dim);
                y += 68.0 + 16.0;

                // ---------------------------------------------------------- acceleration
                let sec_font = theme::font_semibold(12.5);
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, "encoder_section"), sec_font.clone(), p.muted);
                if !self.probing_done {
                    let a = 0.55 + 0.45 * (0.5 + 0.5 * (time * 4.5).sin());
                    painter.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, tr(lang, "probing"), theme::font(11.5), with_alpha(p.accent_text, a));
                } else if let Some((bk, _, _, _)) = active {
                    if Some(bk) != self.selected_backend {
                        let badge = tr(lang, "next_batch_badge");
                        painter.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, badge, theme::font_semibold(11.0), p.accent_text);
                    }
                }
                y += 18.0 + 6.0;
                let keys: Vec<&'static str> = ENCODER_BACKENDS.iter().map(|b| b.key).collect();
                for backend in ENCODER_BACKENDS {
                    let row = Rect::from_min_size(pos2(x, y), vec2(w, 26.0));
                    let state = self.probe_state(backend.key);
                    let available = state == ProbeState::Available;
                    let selected = self.selected_backend == Some(backend.key);
                    let mut r = ui.interact(row, Id::new(("backend_row", backend.key)), if available { Sense::click() } else { Sense::hover() });
                    if available {
                        r = r.on_hover_cursor(CursorIcon::PointingHand);
                    }
                    let key_click = available && r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                    if selected {
                        painter.rect_filled(row, CornerRadius::same(8), p.accent_tint);
                        painter.rect_stroke(row, CornerRadius::same(8), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                    } else if available && r.hovered() {
                        painter.rect_filled(row, CornerRadius::same(8), p.raised);
                    }
                    if r.has_focus() && available {
                        painter.rect_stroke(row.expand(1.0), CornerRadius::same(9), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    let center = pos2(row.left() + 14.0, row.center().y);
                    match state {
                        ProbeState::Available => {
                            if selected {
                                painter.circle_stroke(center, 7.0, Stroke::new(1.6, p.accent));
                                painter.circle_filled(center, 3.6, p.accent);
                            } else {
                                let ring = if r.hovered() { p.muted } else { p.line_strong };
                                painter.circle_stroke(center, 7.0, Stroke::new(1.4, ring));
                            }
                        }
                        ProbeState::Unavailable => {
                            painter.circle_stroke(center, 7.0, Stroke::new(1.2, p.line));
                        }
                        ProbeState::Pending => {
                            let a = 0.4 + 0.4 * (0.5 + 0.5 * (time * 4.5 - keys.iter().position(|k| *k == backend.key).unwrap_or(0) as f32 * 0.6).sin());
                            painter.circle_stroke(center, 7.0, Stroke::new(1.2, with_alpha(p.faint, a)));
                        }
                    }
                    let (label_col, label_font) = match state {
                        ProbeState::Available => {
                            if selected {
                                (p.text, theme::font_semibold(13.0))
                            } else {
                                (p.text, theme::font(13.0))
                            }
                        }
                        ProbeState::Unavailable => (p.disabled, theme::font(13.0)),
                        ProbeState::Pending => (p.faint, theme::font(13.0)),
                    };
                    painter.text(pos2(row.left() + 31.0, row.center().y), Align2::LEFT_CENTER, backend.label, label_font, label_col);
                    let status_col = match state {
                        ProbeState::Available => {
                            if selected {
                                p.accent_text
                            } else {
                                p.faint
                            }
                        }
                        ProbeState::Unavailable => p.disabled,
                        ProbeState::Pending => {
                            let a = 0.55 + 0.45 * (0.5 + 0.5 * (time * 4.5 - keys.iter().position(|k| *k == backend.key).unwrap_or(0) as f32 * 0.6).sin());
                            with_alpha(p.accent_text, a)
                        }
                    };
                    let status_text = match state {
                        ProbeState::Available => tr(lang, "encoder_ready"),
                        ProbeState::Unavailable => tr(lang, "log_unavailable"),
                        ProbeState::Pending => tr(lang, "probing_short"),
                    };
                    painter.text(pos2(row.right() - 12.0, row.center().y), Align2::RIGHT_CENTER, status_text, theme::font(11.5), status_col);
                    if available {
                        let r = r.on_hover_text(tr(lang, "tip_encoder"));
                        if r.clicked() || key_click {
                            if !selected {
                                actions.push(Action::SelectBackend(backend.key));
                            }
                        }
                    } else if state == ProbeState::Unavailable {
                        let _ = r.on_hover_text(tr(lang, "encoder_unavailable_hint"));
                    }
                    y += 26.0;
                }
                y += 12.0;

                // ---------------------------------------------------------- quality
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, "quality"), sec_font.clone(), p.muted);
                let mut knob_right = x + w;
                if let Some((bk, aq, _, _)) = active {
                    if aq != self.quality {
                        let badge = tr(lang, "next_batch_badge");
                        let bw = painter.layout_no_wrap(badge.to_string(), theme::font_semibold(11.0), Color32::WHITE).size().x;
                        painter.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, badge, theme::font_semibold(11.0), p.accent_text);
                        knob_right -= bw + 10.0;
                        let _ = bk;
                    }
                }
                let knob_key = self.selected_backend.unwrap_or("nvidia");
                let knob = knob_summary(knob_key, self.quality);
                painter.text(pos2(knob_right, y + 9.0), Align2::RIGHT_CENTER, knob, theme::font_mono(10.5), p.faint);
                y += 18.0 + 6.0;
                // Segmented: High / Medium / Low.
                let seg = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                painter.rect_filled(seg, CornerRadius::same(9), p.well);
                painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                let qf = theme::font_semibold(12.5);
                let qfu = theme::font(12.5);
                let cell_w = (w - 6.0) / 3.0;
                for (i, q) in Quality::ALL.iter().enumerate() {
                    let cell = Rect::from_min_size(pos2(x + 3.0 + i as f32 * cell_w, y + 3.0), vec2(cell_w, 26.0));
                    let content = tr(lang, q.label_key());
                    let tw = painter.layout_no_wrap(content.to_string(), qf.clone(), Color32::WHITE).size().x;
                    let hit_r = Rect::from_center_size(cell.center(), vec2((tw + 24.0).max(cell_w), 26.0));
                    let r = ui.interact(hit_r, Id::new(("seg_quality", q.key())), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    let active_cell = *q == self.quality;
                    if active_cell {
                        painter.rect_filled(cell, CornerRadius::same(7), p.accent_tint);
                        painter.rect_stroke(cell, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, qf.clone(), p.accent_text);
                    } else {
                        if r.hovered() {
                            painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                        }
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, qfu.clone(), if r.hovered() { p.text } else { p.muted });
                    }
                    if r.has_focus() {
                        painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    if r.clicked() {
                        actions.push(Action::SetQuality(*q));
                    }
                }
                y += 32.0 + 6.0;
                let qdesc_key = match self.quality {
                    Quality::High => "quality_desc_high",
                    Quality::Medium => "quality_desc_medium",
                    Quality::Low => "quality_desc_low",
                };
                painter.text(pos2(x + 2.0, y + 8.0), Align2::LEFT_CENTER, tr(lang, qdesc_key), theme::font(12.0), p.muted);
                y += 16.0 + 14.0;

                // ---------------------------------------------------------- resolution
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, "resolution"), sec_font.clone(), p.muted);
                let mut res_right = x + w;
                if let Some((_, _, ar, _)) = active {
                    if ar != self.resolution {
                        let badge = tr(lang, "next_batch_badge");
                        let bw = painter.layout_no_wrap(badge.to_string(), theme::font_semibold(11.0), Color32::WHITE).size().x;
                        painter.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, badge, theme::font_semibold(11.0), p.accent_text);
                        res_right -= bw + 10.0;
                    }
                }
                let res_note = match self.resolution.size() {
                    Some((rw, rh)) => format!("≤ {rw} × {rh}"),
                    None => String::new(),
                };
                if !res_note.is_empty() {
                    painter.text(pos2(res_right, y + 9.0), Align2::RIGHT_CENTER, res_note, theme::font_mono(10.5), p.faint);
                }
                y += 18.0 + 6.0;
                let seg = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                painter.rect_filled(seg, CornerRadius::same(9), p.well);
                painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                let cell_w = (w - 6.0) / 4.0;
                for (i, res) in Resolution::ALL.iter().enumerate() {
                    let cell = Rect::from_min_size(pos2(x + 3.0 + i as f32 * cell_w, y + 3.0), vec2(cell_w, 26.0));
                    let content = if *res == Resolution::Source { tr(lang, "resolution_source_short") } else { tr(lang, res.label_key()) };
                    let hit_r = Rect::from_center_size(cell.center(), vec2((cell.width() + 4.0).min(cell_w + 6.0), 26.0));
                    let r = ui.interact(hit_r, Id::new(("seg_res", res.key())), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    let active_cell = *res == self.resolution;
                    if active_cell {
                        painter.rect_filled(cell, CornerRadius::same(7), p.accent_tint);
                        painter.rect_stroke(cell, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font_semibold(12.0), p.accent_text);
                    } else {
                        if r.hovered() {
                            painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                        }
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font(12.0), if r.hovered() { p.text } else { p.muted });
                    }
                    if r.has_focus() {
                        painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    if r.clicked() {
                        actions.push(Action::SetResolution(*res));
                    }
                }
                y += 32.0 + 6.0;
                let rdesc = if self.resolution == Resolution::Source { tr(lang, "log_resolution_source") } else { tr(lang, "resolution_desc") };
                let rdesc_font = theme::font(12.0);
                let rdesc = self.elide(&painter, rdesc, &rdesc_font, w - 4.0);
                painter.text(pos2(x + 2.0, y + 8.0), Align2::LEFT_CENTER, rdesc, rdesc_font, p.muted);
                y += 16.0 + 14.0;

                // ---------------------------------------------------------- file name
                // Same hairline track + tonal selected cell as Resolution.
                // Original is selectable only when no unfinished source lives
                // in the output folder; the forced suffix state is materialised
                // in the stored preference, so clearing the conflict merely
                // re-enables Original without flipping the current choice back.
                let name_blocked = self.original_file_name_blocked();
                let effective_name_mode = self.effective_file_name_mode();
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, "file_name_section"), sec_font.clone(), p.muted);
                if let Some((_, _, _, am)) = active {
                    if am != effective_name_mode {
                        let badge = tr(lang, "next_batch_badge");
                        painter.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, badge, theme::font_semibold(11.0), p.accent_text);
                    }
                }
                y += 18.0 + 6.0;
                let seg = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                painter.rect_filled(seg, CornerRadius::same(9), p.well);
                painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                let name_cell_w = (w - 6.0) / 2.0;
                for (i, mode) in FileNameMode::ALL.iter().enumerate() {
                    let cell = Rect::from_min_size(pos2(x + 3.0 + i as f32 * name_cell_w, y + 3.0), vec2(name_cell_w, 26.0));
                    let content = tr(lang, mode.label_key());
                    let disabled = *mode == FileNameMode::Original && name_blocked;
                    let hit_r = Rect::from_center_size(cell.center(), vec2((cell.width() + 4.0).min(name_cell_w + 6.0), 26.0));
                    let mut r = ui.interact(
                        hit_r,
                        Id::new(("seg_file_name", mode.key())),
                        if disabled { Sense::hover() } else { Sense::click() },
                    );
                    if !disabled {
                        r = r.on_hover_cursor(CursorIcon::PointingHand);
                    }
                    let active_cell = *mode == effective_name_mode;
                    if active_cell {
                        painter.rect_filled(cell, CornerRadius::same(7), p.accent_tint);
                        painter.rect_stroke(cell, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font_semibold(12.0), p.accent_text);
                    } else {
                        if !disabled && r.hovered() {
                            painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                        }
                        let fg = if disabled {
                            p.disabled
                        } else if r.hovered() {
                            p.text
                        } else {
                            p.muted
                        };
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font(12.0), fg);
                    }
                    if !disabled && r.has_focus() {
                        painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    let clicked = !disabled && r.clicked();
                    if disabled {
                        let _ = r.on_hover_text(tr(lang, "file_name_original_blocked_tip"));
                    } else if clicked {
                        actions.push(Action::SetFileNameMode(*mode));
                    }
                }
                y += 32.0 + 6.0;
                let fdesc_key = if name_blocked {
                    "file_name_desc_blocked"
                } else if effective_name_mode == FileNameMode::Original {
                    "file_name_desc_original"
                } else {
                    "file_name_desc_random_suffix"
                };
                let fdesc_font = theme::font(12.0);
                let fdesc = self.elide(&painter, tr(lang, fdesc_key), &fdesc_font, w - 4.0);
                painter.text(pos2(x + 2.0, y + 8.0), Align2::LEFT_CENTER, fdesc, fdesc_font, if name_blocked { p.accent_text } else { p.muted });
                y += 16.0 + 14.0;

                // ---------------------------------------------------------- parallel files
                painter.text(pos2(x + 2.0, y + 16.0), Align2::LEFT_CENTER, tr(lang, "parallel"), sec_font.clone(), p.muted);
                let unit = tr(lang, "parallel_unit");
                let unit_font = theme::font(12.0);
                let unit_w = painter.layout_no_wrap(unit.to_string(), unit_font.clone(), Color32::WHITE).size().x;
                painter.text(pos2(x + w - 2.0, y + 16.0), Align2::RIGHT_CENTER, unit, unit_font, p.muted);
                let stepper_w = 106.0f32;
                let stepper = Rect::from_min_size(pos2(x + w - 2.0 - unit_w - 10.0 - stepper_w, y + 1.0), vec2(stepper_w, 30.0));
                painter.rect_filled(stepper, CornerRadius::same(9), p.well);
                painter.rect_stroke(stepper, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                painter.vline(stepper.left() + 34.0, egui::Rangef::new(stepper.top() + 6.0, stepper.bottom() - 6.0), Stroke::new(1.0, p.line));
                painter.vline(stepper.right() - 34.0, egui::Rangef::new(stepper.top() + 6.0, stepper.bottom() - 6.0), Stroke::new(1.0, p.line));
                let minus_r = Rect::from_min_max(stepper.min, pos2(stepper.left() + 34.0, stepper.bottom()));
                let plus_r = Rect::from_min_max(pos2(stepper.right() - 34.0, stepper.top()), stepper.max);
                let can_minus = self.concurrency > 1;
                let can_plus = self.concurrency < 16;
                let mr = ui.interact(minus_r, Id::new("conc_minus"), if can_minus { Sense::click() } else { Sense::hover() }).on_hover_cursor(if can_minus { CursorIcon::PointingHand } else { CursorIcon::Default });
                let pr = ui.interact(plus_r, Id::new("conc_plus"), if can_plus { Sense::click() } else { Sense::hover() }).on_hover_cursor(if can_plus { CursorIcon::PointingHand } else { CursorIcon::Default });
                if can_minus && mr.hovered() {
                    painter.rect_filled(minus_r.shrink(3.0), CornerRadius::same(6), p.raised);
                }
                if can_plus && pr.hovered() {
                    painter.rect_filled(plus_r.shrink(3.0), CornerRadius::same(6), p.raised);
                }
                icons::minus(&painter, Rect::from_center_size(minus_r.center(), Vec2::splat(12.0)), if can_minus { if mr.hovered() { p.accent_text } else { p.text } } else { p.disabled }, 1.7);
                icons::plus(&painter, Rect::from_center_size(plus_r.center(), Vec2::splat(12.0)), if can_plus { if pr.hovered() { p.accent_text } else { p.text } } else { p.disabled }, 1.7);
                if mr.has_focus() {
                    painter.rect_stroke(minus_r.shrink(1.5), CornerRadius::same(7), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                }
                if pr.has_focus() {
                    painter.rect_stroke(plus_r.shrink(1.5), CornerRadius::same(7), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                }
                painter.text(stepper.center(), Align2::CENTER_CENTER, self.concurrency.to_string(), theme::font_display(14.0), p.text);
                let mkey = mr.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                let pkey = pr.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                if (mr.clicked() || mkey) && can_minus {
                    actions.push(Action::StepConcurrency(-1));
                }
                if (pr.clicked() || pkey) && can_plus {
                    actions.push(Action::StepConcurrency(1));
                }
                let _ = mr.on_hover_text(tr(lang, "parallel_desc"));
                let _ = pr.on_hover_text(tr(lang, "parallel_desc"));
                y += 32.0 + 14.0;

                // ---------------------------------------------------------- save to
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, "output_section"), sec_font.clone(), p.muted);
                y += 18.0 + 6.0;
                let valid = self.output_path_valid();
                let input = Rect::from_min_size(pos2(x, y), vec2(w, 34.0));
                painter.rect_filled(input, CornerRadius::same(9), p.well);
                painter.rect_stroke(input, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                icons::folder(&painter, Rect::from_center_size(pos2(input.left() + 17.0, input.center().y), Vec2::splat(14.0)), if valid { p.faint } else { p.accent_text }, 1.5);
                let edit_inner = Rect::from_min_max(pos2(input.left() + 32.0, input.top() + 6.0), pos2(input.right() - 10.0, input.bottom() - 6.0));
                let mut text_buf = self.output_text.clone();
                let path_col = if valid { p.text } else { p.accent_text };
                let hint = settings::default_output_dir();
                let er = ui.put(
                    edit_inner,
                    TextEdit::singleline(&mut text_buf)
                        .id(Id::new("output_path_edit"))
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .font(theme::font(12.5))
                        .text_color(path_col)
                        .hint_text(RichText::new(hint).color(p.disabled))
                        .margin(egui::Margin::ZERO),
                );
                if er.has_focus() {
                    painter.rect_stroke(input, CornerRadius::same(9), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                } else if !valid {
                    painter.rect_stroke(input, CornerRadius::same(9), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                }
                if er.changed() {
                    self.output_text = text_buf;
                    self.preview_dirty = true;
                    self.output_dirty_at = Some(Instant::now());
                    self.notice = None;
                }
                y += 34.0 + 6.0;
                if !valid {
                    icons::alert(&painter, Rect::from_center_size(pos2(x + 8.0, y + 8.0), Vec2::splat(11.0)), p.accent_text, 1.3);
                    let hint_font = theme::font(11.0);
                    let hint_text = self.elide(&painter, tr(lang, "output_missing_hint"), &hint_font, w - 22.0);
                    painter.text(pos2(x + 19.0, y + 8.0), Align2::LEFT_CENTER, hint_text, hint_font, p.accent_text);
                    y += 16.0;
                }
                let choose_label = tr(lang, "output_dir_choose");
                let cf = theme::font_semibold(12.0);
                let w_choose = self.measure_button(ui, choose_label, Some(Icon::Folder), cf.clone(), 11.0);
                let r_choose = Rect::from_min_size(pos2(x, y), vec2(w_choose, 28.0));
                if self.button(ui, r_choose, Id::new("btn_choose_output"), choose_label, Some(Icon::Folder), BtnKind::Secondary, !busy, cf, 8).1 {
                    actions.push(Action::ChooseOutput);
                }
                let def_label = tr(lang, "output_dir_clear");
                let w_def = self.measure_button(ui, def_label, None, theme::font(12.0), 11.0);
                let r_def = Rect::from_min_size(pos2(r_choose.right() + 6.0, y), vec2(w_def, 28.0));
                let (dresp, dclick) = self.button(ui, r_def, Id::new("btn_default_output"), def_label, None, BtnKind::Ghost, !busy, theme::font(12.0), 8);
                let _ = dresp.on_hover_text(tr(lang, "tip_output_clear"));
                if dclick {
                    actions.push(Action::ResetOutput);
                }
                y += 28.0 + 7.0;
                icons::lock(&painter, Rect::from_center_size(pos2(x + 8.0, y + 7.5), Vec2::splat(12.0)), p.faint, 1.4);
                let note_font = theme::font(11.0);
                let note = self.elide(&painter, tr(lang, "output_naming_note"), &note_font, w - 24.0);
                painter.text(pos2(x + 20.0, y + 7.5), Align2::LEFT_CENTER, note, note_font, p.faint);
                let _ = y;
            });
        });
    }
}