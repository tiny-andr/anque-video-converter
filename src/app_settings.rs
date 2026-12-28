// Included in app.rs: the compact application settings modal opened from the
// gear pill beside Show log. Only long-lived preferences live here; encoding
// recipe choices stay in the sidebar and task snapshots.

impl ConverterApp {
    fn draw_settings_dialog(&mut self, ctx: &egui::Context) {
        let p = self.pal.clone();
        let lang = self.lang;
        let title = tr(lang, "settings_title").to_string();
        let label = tr(lang, "settings_notify_success").to_string();
        let desc = tr(lang, "settings_notify_success_desc").to_string();
        let tip = tr(lang, "tip_notify_success").to_string();
        let volume_label = tr(lang, "settings_notify_volume").to_string();
        let volume_tip = tr(lang, "tip_notify_volume").to_string();
        let done_label = tr(lang, "done").to_string();
        let replay_label = tr(lang, "tour_replay").to_string();
        let scale_label = tr(lang, "settings_ui_scale").to_string();
        let scale_tip = tr(lang, "tip_ui_scale").to_string();
        let menu_label = tr(lang, "settings_context_menu").to_string();
        let menu_desc = tr(lang, "settings_context_menu_desc").to_string();
        let menu_tip = tr(lang, "tip_context_menu").to_string();
        let integrity_label = tr(lang, "settings_verify_integrity").to_string();
        let integrity_desc = tr(lang, "settings_verify_integrity_desc").to_string();
        let integrity_tip = tr(lang, "tip_verify_integrity").to_string();
        let mut toggled: Option<bool> = None;
        let mut volume_choice: Option<u8> = None;
        let mut scale_choice: Option<theme::UiScale> = None;
        let mut context_menu_choice: Option<bool> = None;
        let mut integrity_choice: Option<bool> = None;
        let mut replay_tour = false;
        let mut close = false;

        egui::Window::new(RichText::new(title).font(theme::font_semibold(theme::scale::TITLE)).color(p.text))
            .id(Id::new("settings_dialog"))
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
            // Five compact preference rows plus the Done and replay actions, no blank
            // resizable panel below them. Widths are logical points and zoom
            // with the interface, so every preset keeps the same proportions.
            .fixed_size([446.0, 468.0])
            .show(ctx, |ui| {
                ui.set_width(430.0);
                ui.add_space(8.0);
                let row_w = ui.available_width();

                // ---- interface magnification: Standard / Large / Extra Large
                {
                    let (scale_row, _) = ui.allocate_exact_size(vec2(row_w, 54.0), Sense::hover());
                    let painter = ui.painter();
                    painter.rect_filled(scale_row, CornerRadius::same(10), p.raised);
                    painter.rect_stroke(scale_row, CornerRadius::same(10), Stroke::new(1.0, p.line), StrokeKind::Inside);
                    painter.text(
                        pos2(scale_row.left() + 16.0, scale_row.center().y),
                        Align2::LEFT_CENTER,
                        &scale_label,
                        theme::font(theme::scale::BODY),
                        p.text,
                    );
                    // Wide enough for the longest locale label ("Extra Large").
                    // The selected option is shown by the amber sliding thumb
                    // and accent text, never by extra weight or a new hue.
                    const SCALE_SEG_W: f32 = 240.0;
                    const SCALE_SEG_H: f32 = 30.0;
                    let seg = Rect::from_min_size(
                        pos2(scale_row.right() - 16.0 - SCALE_SEG_W, scale_row.center().y - SCALE_SEG_H * 0.5),
                        vec2(SCALE_SEG_W, SCALE_SEG_H),
                    );
                    painter.rect_filled(seg, CornerRadius::same(9), p.well);
                    painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                    let steps = theme::UiScale::ALL;
                    let cell_w = (SCALE_SEG_W - 6.0) / steps.len() as f32;
                    let active_idx = steps.iter().position(|s| *s == self.ui_scale).unwrap_or(0);
                    self.seg_anim.ui_scale.approach(
                        [3.0 + active_idx as f32 * cell_w, 3.0, cell_w, 24.0],
                        self.frame_dt,
                    );
                    if self.seg_anim.ui_scale.moving {
                        ctx.request_repaint();
                    }
                    let thumb = self.seg_anim.ui_scale.rect_in(seg);
                    if self.seg_anim.ui_scale.valid {
                        painter.rect_filled(thumb, CornerRadius::same(7), p.accent_tint);
                        painter.rect_stroke(thumb, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                    }
                    let option_font = theme::font(theme::scale::CAPTION);
                    for (i, step) in steps.iter().enumerate() {
                        let cell = Rect::from_min_size(
                            pos2(seg.left() + 3.0 + i as f32 * cell_w, seg.top() + 3.0),
                            vec2(cell_w, 24.0),
                        );
                        let r = ui
                            .interact(cell, Id::new(("ui_scale_step", step.key())), Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand);
                        let active = *step == self.ui_scale;
                        let text = tr(lang, step.label_key());
                        a11y::radio(&r, ui.is_enabled(), active, &text);
                        if active {
                            painter.text(cell.center(), Align2::CENTER_CENTER, text, option_font.clone(), p.accent_text);
                        } else {
                            if r.hovered() && !thumb.intersects(cell) {
                                painter.rect_filled(cell, CornerRadius::same(6), p.raised_hover);
                            }
                            let col = if r.hovered() { p.text } else { p.muted };
                            painter.text(cell.center(), Align2::CENTER_CENTER, text, option_font.clone(), col);
                        }
                        if r.has_focus() {
                            painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                        }
                        let key = r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                        let r = r.on_hover_text(scale_tip.as_str());
                        if r.clicked() || key {
                            scale_choice = Some(*step);
                        }
                    }
                }
                ui.add_space(12.0);

                let (row, resp) = ui.allocate_exact_size(vec2(row_w, 68.0), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                a11y::switch(&resp, ui.is_enabled(), self.notify_on_success, &label);
                let hovered = resp.hovered();

                // ---- success notification master switch (default on)
                {
                    let painter = ui.painter();
                    painter.rect_filled(row, CornerRadius::same(10), if hovered { p.raised_hover } else { p.raised });
                    painter.rect_stroke(
                        row,
                        CornerRadius::same(10),
                        Stroke::new(1.0, if hovered { p.line_strong } else { p.line }),
                        StrokeKind::Inside,
                    );
                    if resp.has_focus() {
                        painter.rect_stroke(row.expand(1.5), CornerRadius::same(11), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    // Left: what the preference does. The Chinese label is the
                    // exact requested wording; the description clarifies that
                    // the switch controls both the system notice and sound.
                    painter.text(
                        pos2(row.left() + 16.0, row.top() + 23.0),
                        Align2::LEFT_CENTER,
                        &label,
                        theme::font(theme::scale::BODY),
                        p.text,
                    );
                    painter.text(
                        pos2(row.left() + 16.0, row.top() + 46.0),
                        Align2::LEFT_CENTER,
                        &desc,
                        theme::font(theme::scale::CAPTION),
                        p.muted,
                    );
                    // Right: same sliding-thumb language as sidebar switches.
                    let sw = Rect::from_center_size(pos2(row.right() - 16.0 - 19.0, row.center().y), vec2(38.0, 22.0));
                    let on = self.notify_on_success;
                    let knob_target = if on { [20.0, 4.0, 14.0, 14.0] } else { [4.5, 4.5, 13.0, 13.0] };
                    self.seg_anim.notifications.approach(knob_target, self.frame_dt);
                    if self.seg_anim.notifications.moving {
                        ctx.request_repaint();
                    }
                    let knob = self.seg_anim.notifications.rect_in(sw);
                    let on_t = ((knob.center().x - (sw.left() + 11.0)) / 16.0).clamp(0.0, 1.0);
                    painter.rect_filled(sw, CornerRadius::same(11), icons::lerp_color(p.well, p.accent_tint, on_t));
                    painter.rect_stroke(
                        sw,
                        CornerRadius::same(11),
                        Stroke::new(1.0, icons::lerp_color(p.line_strong, p.accent_border, on_t)),
                        StrokeKind::Inside,
                    );
                    painter.circle_filled(knob.center(), knob.width() * 0.5, icons::lerp_color(p.muted, p.accent, on_t));
                }
                let key_click = resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                let activated = resp.clicked() || key_click;
                let _ = resp.on_hover_text(tip);
                if activated {
                    toggled = Some(!self.notify_on_success);
                }

                // ---- chime volume: 35% / 50% / 75% / 100%, default 75%
                ui.add_space(12.0);
                let (volume_row, _) = ui.allocate_exact_size(vec2(row_w, 54.0), Sense::hover());
                {
                    let painter = ui.painter();
                    painter.rect_filled(volume_row, CornerRadius::same(10), p.raised);
                    painter.rect_stroke(volume_row, CornerRadius::same(10), Stroke::new(1.0, p.line), StrokeKind::Inside);
                    painter.text(
                        pos2(volume_row.left() + 16.0, volume_row.center().y),
                        Align2::LEFT_CENTER,
                        &volume_label,
                        theme::font(theme::scale::BODY),
                        p.text,
                    );
                    const SEG_W: f32 = 208.0;
                    const SEG_H: f32 = 30.0;
                    let seg = Rect::from_min_size(
                        pos2(volume_row.right() - 16.0 - SEG_W, volume_row.center().y - SEG_H * 0.5),
                        vec2(SEG_W, SEG_H),
                    );
                    painter.rect_filled(seg, CornerRadius::same(9), p.well);
                    painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                    let steps = notifications::VOLUME_STEPS;
                    let cell_w = (SEG_W - 6.0) / steps.len() as f32;
                    let active_idx = steps.iter().position(|v| *v == self.notify_volume).unwrap_or(steps.len() - 1);
                    self.seg_anim
                        .notification_volume
                        .approach([3.0 + active_idx as f32 * cell_w, 3.0, cell_w, 24.0], self.frame_dt);
                    if self.seg_anim.notification_volume.moving {
                        ctx.request_repaint();
                    }
                    let thumb = self.seg_anim.notification_volume.rect_in(seg);
                    if self.seg_anim.notification_volume.valid {
                        painter.rect_filled(thumb, CornerRadius::same(7), p.accent_tint);
                        painter.rect_stroke(thumb, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                    }
                    let selected_font = theme::font(theme::scale::CAPTION);
                    let idle_font = theme::font(theme::scale::CAPTION);
                    for (i, step) in steps.iter().enumerate() {
                        let cell = Rect::from_min_size(
                            pos2(seg.left() + 3.0 + i as f32 * cell_w, seg.top() + 3.0),
                            vec2(cell_w, 24.0),
                        );
                        let r = ui
                            .interact(cell, Id::new(("notify_volume_step", *step)), Sense::click())
                            .on_hover_cursor(CursorIcon::PointingHand);
                        let active = *step == self.notify_volume;
                        let text = format!("{step}%");
                        a11y::radio(&r, ui.is_enabled(), active, &text);
                        if active {
                            painter.text(cell.center(), Align2::CENTER_CENTER, &text, selected_font.clone(), p.accent_text);
                        } else {
                            if r.hovered() && !thumb.intersects(cell) {
                                painter.rect_filled(cell, CornerRadius::same(6), p.raised_hover);
                            }
                            let col = if r.hovered() { p.text } else { p.muted };
                            painter.text(cell.center(), Align2::CENTER_CENTER, &text, idle_font.clone(), col);
                        }
                        if r.has_focus() {
                            painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                        }
                        let key = r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                        let r = r.on_hover_text(volume_tip.as_str());
                        if r.clicked() || key {
                            volume_choice = Some(*step);
                        }
                    }
                }

                // ---- Windows Explorer: video files' right-click verb. Same
                // clickable card and sliding switch as success notifications.
                ui.add_space(12.0);
                let (menu_row, menu_resp) = ui.allocate_exact_size(vec2(row_w, 68.0), Sense::click());
                let menu_resp = menu_resp.on_hover_cursor(CursorIcon::PointingHand);
                a11y::switch(&menu_resp, ui.is_enabled(), self.context_menu_enabled, &menu_label);
                let menu_hovered = menu_resp.hovered();
                {
                    let painter = ui.painter();
                    painter.rect_filled(menu_row, CornerRadius::same(10), if menu_hovered { p.raised_hover } else { p.raised });
                    painter.rect_stroke(
                        menu_row,
                        CornerRadius::same(10),
                        Stroke::new(1.0, if menu_hovered { p.line_strong } else { p.line }),
                        StrokeKind::Inside,
                    );
                    if menu_resp.has_focus() {
                        painter.rect_stroke(menu_row.expand(1.5), CornerRadius::same(11), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    painter.text(
                        pos2(menu_row.left() + 16.0, menu_row.top() + 23.0),
                        Align2::LEFT_CENTER,
                        &menu_label,
                        theme::font(theme::scale::BODY),
                        p.text,
                    );
                    painter.text(
                        pos2(menu_row.left() + 16.0, menu_row.top() + 46.0),
                        Align2::LEFT_CENTER,
                        &menu_desc,
                        theme::font(theme::scale::CAPTION),
                        p.muted,
                    );
                    let sw = Rect::from_center_size(pos2(menu_row.right() - 16.0 - 19.0, menu_row.center().y), vec2(38.0, 22.0));
                    let on = self.context_menu_enabled;
                    let knob_target = if on { [20.0, 4.0, 14.0, 14.0] } else { [4.5, 4.5, 13.0, 13.0] };
                    self.seg_anim.context_menu.approach(knob_target, self.frame_dt);
                    if self.seg_anim.context_menu.moving {
                        ctx.request_repaint();
                    }
                    let knob = self.seg_anim.context_menu.rect_in(sw);
                    let on_t = ((knob.center().x - (sw.left() + 11.0)) / 16.0).clamp(0.0, 1.0);
                    painter.rect_filled(sw, CornerRadius::same(11), icons::lerp_color(p.well, p.accent_tint, on_t));
                    painter.rect_stroke(
                        sw,
                        CornerRadius::same(11),
                        Stroke::new(1.0, icons::lerp_color(p.line_strong, p.accent_border, on_t)),
                        StrokeKind::Inside,
                    );
                    painter.circle_filled(knob.center(), knob.width() * 0.5, icons::lerp_color(p.muted, p.accent, on_t));
                }
                let menu_key = menu_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                let menu_activated = menu_resp.clicked() || menu_key;
                let _ = menu_resp.on_hover_text(menu_tip.as_str());
                if menu_activated {
                    context_menu_choice = Some(!self.context_menu_enabled);
                }

                // ---- post-encode full-decode integrity checks (default off).
                // Same clickable card and sliding switch as the other opt-ins.
                ui.add_space(12.0);
                let (integrity_row, integrity_resp) = ui.allocate_exact_size(vec2(row_w, 68.0), Sense::click());
                let integrity_resp = integrity_resp.on_hover_cursor(CursorIcon::PointingHand);
                a11y::switch(&integrity_resp, ui.is_enabled(), self.verify_output_integrity, &integrity_label);
                let integrity_hovered = integrity_resp.hovered();
                {
                    let painter = ui.painter();
                    painter.rect_filled(integrity_row, CornerRadius::same(10), if integrity_hovered { p.raised_hover } else { p.raised });
                    painter.rect_stroke(
                        integrity_row,
                        CornerRadius::same(10),
                        Stroke::new(1.0, if integrity_hovered { p.line_strong } else { p.line }),
                        StrokeKind::Inside,
                    );
                    if integrity_resp.has_focus() {
                        painter.rect_stroke(integrity_row.expand(1.5), CornerRadius::same(11), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    painter.text(
                        pos2(integrity_row.left() + 16.0, integrity_row.top() + 23.0),
                        Align2::LEFT_CENTER,
                        &integrity_label,
                        theme::font(theme::scale::BODY),
                        p.text,
                    );
                    painter.text(
                        pos2(integrity_row.left() + 16.0, integrity_row.top() + 46.0),
                        Align2::LEFT_CENTER,
                        &integrity_desc,
                        theme::font(theme::scale::CAPTION),
                        p.muted,
                    );
                    let sw = Rect::from_center_size(pos2(integrity_row.right() - 16.0 - 19.0, integrity_row.center().y), vec2(38.0, 22.0));
                    let on = self.verify_output_integrity;
                    let knob_target = if on { [20.0, 4.0, 14.0, 14.0] } else { [4.5, 4.5, 13.0, 13.0] };
                    self.seg_anim.output_integrity.approach(knob_target, self.frame_dt);
                    if self.seg_anim.output_integrity.moving {
                        ctx.request_repaint();
                    }
                    let knob = self.seg_anim.output_integrity.rect_in(sw);
                    let on_t = ((knob.center().x - (sw.left() + 11.0)) / 16.0).clamp(0.0, 1.0);
                    painter.rect_filled(sw, CornerRadius::same(11), icons::lerp_color(p.well, p.accent_tint, on_t));
                    painter.rect_stroke(
                        sw,
                        CornerRadius::same(11),
                        Stroke::new(1.0, icons::lerp_color(p.line_strong, p.accent_border, on_t)),
                        StrokeKind::Inside,
                    );
                    painter.circle_filled(knob.center(), knob.width() * 0.5, icons::lerp_color(p.muted, p.accent, on_t));
                }
                let integrity_key = integrity_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                let integrity_activated = integrity_resp.clicked() || integrity_key;
                let _ = integrity_resp.on_hover_text(integrity_tip.as_str());
                if integrity_activated {
                    integrity_choice = Some(!self.verify_output_integrity);
                }

                ui.add_space(16.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let button = egui::Button::new(
                        RichText::new(done_label.as_str())
                            .font(theme::font(theme::scale::BODY))
                            .color(p.text),
                    )
                    .fill(p.raised)
                    .stroke(Stroke::new(1.0, p.line_strong));
                    if ui.add(button).clicked() {
                        close = true;
                    }
                    ui.add_space(4.0);
                    let replay = egui::Button::new(
                        RichText::new(replay_label.as_str())
                            .font(theme::font(theme::scale::BODY))
                            .color(p.muted),
                    )
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE);
                    if ui.add(replay).clicked() {
                        replay_tour = true;
                    }
                });
                ui.add_space(4.0);
            });

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if let Some(enabled) = toggled {
            self.apply_action(Action::SetNotifyOnSuccess(enabled), ctx);
        }
        if let Some(percent) = volume_choice {
            self.apply_action(Action::SetNotifyVolume(percent), ctx);
        }
        if let Some(scale) = scale_choice {
            self.apply_action(Action::SetUiScale(scale), ctx);
        }
        if let Some(enabled) = context_menu_choice {
            self.apply_action(Action::SetContextMenu(enabled), ctx);
        }
        if let Some(enabled) = integrity_choice {
            self.apply_action(Action::SetVerifyOutputIntegrity(enabled), ctx);
        }
        if replay_tour {
            self.apply_action(Action::ReplayTour, ctx);
        } else if close {
            self.apply_action(Action::CloseSettings, ctx);
        }
    }
}
