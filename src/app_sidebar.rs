// Included in app.rs: the output-settings sidebar.

// Template picker rhythm. Group headings sit closer to their own options
// than to the previous group; every option is inset beneath its heading with
// a reserved leading slot for the selected tick.
const TEMPLATE_MENU_HEADER_H: f32 = 24.0;
const TEMPLATE_MENU_ROW_H: f32 = 32.0;
const TEMPLATE_MENU_GROUP_GAP: f32 = 6.0;
const TEMPLATE_MENU_HEADING_X: f32 = 12.0;
const TEMPLATE_MENU_ROW_INSET_X: f32 = 12.0;
const TEMPLATE_MENU_TICK_CENTER_X: f32 = 13.0;
const TEMPLATE_MENU_LABEL_X: f32 = 26.0;

// The card's disclosure chevron is laid out from the inside edge, never from
// the end of the translated micro label. The whole icon box therefore stays
// inside the label with the same 16 px side bearing as the title and summary.
const TEMPLATE_CARD_CHEVRON_RIGHT: f32 = 16.0;
const TEMPLATE_CARD_CHEVRON_SIZE: f32 = 11.0;
const TEMPLATE_CARD_CHEVRON_GAP: f32 = 5.0;
const TEMPLATE_CARD_HEADER_CENTER_Y: f32 = 21.0;

// Acceleration header band. The 26 px control and the heading share one
// centre line; rows begin below a clear 8 px gap, and the band keeps its
// height while the button gives way to the checking status.
const ACCEL_HEADER_H: f32 = 26.0;
const ACCEL_HEADER_GAP: f32 = 8.0;
const ACCEL_HEADER_CENTER_Y: f32 = 13.0;
const REDETECT_BUTTON_H: f32 = ACCEL_HEADER_H;
const REDETECT_BUTTON_PAD_X: f32 = 9.0;

fn template_card_chevron_rect(card: Rect) -> Rect {
    let center = pos2(
        card.right() - TEMPLATE_CARD_CHEVRON_RIGHT - TEMPLATE_CARD_CHEVRON_SIZE / 2.0,
        card.top() + TEMPLATE_CARD_HEADER_CENTER_Y,
    );
    Rect::from_center_size(center, Vec2::splat(TEMPLATE_CARD_CHEVRON_SIZE))
}

/// The recommendation mark is a colored emoji, not a hand-drawn icon. It
/// follows the container in normal text flow on recommended templates only.
const RECOMMENDED_MARK: &str = "👍";

/// What a person sees for a template: just the codec and container names,
/// with a thumbs-up after the container when this built-in pairing is
/// recommended. No connector arrow and no audio detail: the audio track is
/// fixed by the template and is not a choice on this surface.
fn template_choice_label(template: &OutputTemplate) -> String {
    if template.recommended {
        format!("{} {RECOMMENDED_MARK}", template.label())
    } else {
        template.label()
    }
}

impl ConverterApp {
    fn output_path_valid(&self) -> bool {
        let t = self.output_text.trim();
        !t.is_empty() && Path::new(t).is_dir()
    }

    fn sidebar_content_height(&self) -> f32 {
        let mut y = 0.0f32;
        y += 20.0 + 12.0; // title row
        y += 68.0 + 16.0; // target-format / output-template card
        y += 18.0 + 6.0 + 32.0 + 12.0; // output content
        if self.output_content == OutputContent::Separate {
            y += 34.0 + 12.0; // copy video stream only (fast), Separate-only
        }
        y += 18.0 + 6.0 + 32.0 + 12.0; // audio format (dimmed when not applicable)
        let audio_only = self.output_content == OutputContent::AudioOnly;
        let backend_rows = backends_for(self.template.video).count() as f32;
        y += ACCEL_HEADER_H + ACCEL_HEADER_GAP + 26.0 * backend_rows + 12.0;
        // Audio extraction carries no quality tier at all: its codec decides
        // copy vs transcode and the backend follows the source soundtrack.
        if !audio_only {
            if self.template.video == VideoCodec::ProRes && !self.remux_only {
                y += 18.0 + 6.0 + 61.0 + 6.0 + 16.0 + 14.0; // two-row ProRes profile grid
            } else {
                y += 18.0 + 6.0 + 32.0 + 6.0 + 16.0 + 14.0; // quality
                if self.target_size_supported_now() {
                    // Extra top gap, cap field, gap and caption. The bottom
                    // gap after the caption is already in the quality row.
                    y += 10.0 + 32.0 + 6.0 + 16.0;
                }
            }
        }
        y += 18.0 + 6.0 + 32.0 + 12.0; // resolution
        // "附加处理" disclosure header; its tray is collapsed by default.
        y += 32.0 + 10.0;
        if self.advanced_open {
            y += 18.0 + 6.0 + 32.0 + 10.0; // encoding mode
            if self.remux_only {
                y += 32.0 + 2.0 + 16.0 + 4.0;
            }
            y += 34.0 + 12.0; // loudness switch row
        }
        y += 18.0 + 6.0 + 32.0; // file name
        if self.file_name_mode == FileNameMode::Custom {
            y += 6.0 + 34.0; // editable custom main name
        }
        y += if self.original_file_name_blocked() && self.file_name_mode != FileNameMode::Custom { 6.0 + 16.0 + 14.0 } else { 12.0 };
        y += 18.0 + 6.0 + 34.0; // save-to header + path well
        y += if self.output_path_valid() { 6.0 } else { 6.0 + 16.0 };
        y += 28.0 + 7.0 + 15.0 + 2.0; // buttons + naming note
        y
    }

    fn draw_sidebar(&mut self, ui: &mut Ui, ctx: &egui::Context, rect: Rect, actions: &mut Vec<Action>) {
        let p = self.pal.clone();
        let lang = self.lang;
        let time = ui.input(|i| i.time) as f32;
        let dt = self.frame_dt;
        let painter = ui.painter().clone();
        painter.rect_filled(rect, CornerRadius::ZERO, p.panel);
        painter.vline(rect.left() + 0.5, rect.y_range(), Stroke::new(1.0, p.line));
        self.tour_anchors.sidebar = Some(rect);

        let pad_x = 22.0f32;
        let inner = Rect::from_min_max(pos2(rect.left() + pad_x, rect.top() + 14.0), pos2(rect.right() - pad_x, rect.bottom() - 8.0));
        const SIDEBAR_FIXED_FOOTER_H: f32 = 72.0;
        let scroll_inner = Rect::from_min_max(inner.min, pos2(inner.max.x, inner.max.y - SIDEBAR_FIXED_FOOTER_H));
        let content_h = self.sidebar_content_height();
        // Always reserve the scrollbar gutter. Only changing it when a setting
        // makes the panel overflow would reflow every control in the sidebar
        // when toggling encoding modes or revealing quality controls.
        const SCROLLBAR_GUTTER: f32 = 16.0;
        let content_w = (inner.width() - SCROLLBAR_GUTTER).max(120.0);
        let busy = self.is_busy();
        let video = self.template.video;
        let template = self.template;
        let audio_only = self.output_content == OutputContent::AudioOnly;
        let show_video_encoder = true;
        // Remux keeps its dimmed video-grade group as an explanation of what
        // stream copy skips; audio-only does not show a tier anywhere.
        let show_grade = !audio_only;
        let is_prores = video == VideoCodec::ProRes && !audio_only && !self.remux_only;
        let backends: Vec<&'static Backend> = backends_for(video).collect();
        // Until typed into, the custom field previews the first draft file's
        // safe main name. Adding/removing/reordering the first file updates it.
        if self.file_name_mode == FileNameMode::Custom && !self.custom_name_dirty {
            self.custom_name = self.default_custom_name();
        }
        let cs = self.now_params().control_state();
        // The Separate fast path is active only while that content mode is
        // selected. Its latched preference survives other kinds silently.
        let copy_video_active = self.output_content == OutputContent::Separate && self.copy_video_stream;
        let mut dim_groups: Vec<(Rect, f32)> = Vec::new();
        // Everything the running batch latched, for "next batch" badges.
        let active = self.batch.as_ref().map(|b| {
            (
                b.template.id,
                b.backend_key,
                b.quality,
                b.prores_profile,
                b.resolution,
                b.file_name_mode,
                b.target_size_mib,
            )
        });
        // The popup is rendered after the scroll area from the card's actual
        // screen rect. It only appears from the next frame so the click or key
        // that opened the card can never also activate a row.
        let menu_was_open = self.template_menu_open;
        let mut menu_anchor: Option<Rect> = None;

        ui.scope_builder(UiBuilder::new().max_rect(scroll_inner), |ui| {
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
                if let Some(n) = self.editing_task_number() {
                    let title = tf(lang, "task_snapshot_title", &[("n", &format!("{n:02}"))]);
                    let tr_rect = painter.text(pos2(x, y + 10.0), Align2::LEFT_CENTER, title, theme::font_semibold(theme::scale::HEADING), p.text);
                    let ef = theme::font(theme::scale::MICRO);
                    let el = tr(lang, "editing_badge");
                    let ew = painter.layout_no_wrap(el.to_string(), ef.clone(), Color32::WHITE).size().x + 26.0;
                    let eb = Rect::from_min_size(pos2(tr_rect.right() + 8.0, y + 10.0 - 10.0), vec2(ew, 20.0));
                    if eb.right() <= x + w {
                        painter.rect_filled(eb, CornerRadius::same(5), p.accent);
                        icons::pencil(&painter, Rect::from_center_size(pos2(eb.left() + 11.0, eb.center().y), Vec2::splat(11.0)), p.on_accent, 1.2);
                        painter.text(pos2(eb.left() + 20.0, eb.center().y), Align2::LEFT_CENTER, el, ef, p.on_accent);
                    }
                } else {
                    let tr_rect = painter.text(pos2(x, y + 10.0), Align2::LEFT_CENTER, tr(lang, "sec_output"), theme::font_semibold(theme::scale::HEADING), p.text);
                    let tag_font = theme::font(theme::scale::MICRO);
                    let tag = tr(lang, "draft_mode_tag");
                    let tag_w = painter.layout_no_wrap(tag.to_string(), tag_font.clone(), Color32::WHITE).size().x + 12.0;
                    let tag_rect = Rect::from_min_size(pos2(tr_rect.right() + 8.0, y + 10.0 - 9.0), vec2(tag_w, 18.0));
                    painter.rect_filled(tag_rect, CornerRadius::same(5), p.raised);
                    painter.text(tag_rect.center(), Align2::CENTER_CENTER, tag, tag_font, p.muted);
                    painter.text(pos2(x + w, y + 10.0), Align2::RIGHT_CENTER, format!("v{}", update::CURRENT_VERSION), theme::font(theme::scale::MICRO), p.faint);
                }
                y += 20.0 + 12.0;

                // ---------------------------------------------------------- output template label card
                // The oxidized-red label is the single place that answers
                // "what is this batch making?". It is now the template picker.
                let card = Rect::from_min_size(pos2(x, y), vec2(w, 68.0));
                self.tour_anchors.template = Some(card);
                menu_anchor = Some(card);
                let card_fill = icons::lerp_color(p.label_bg_top, p.label_bg_bottom, 0.45);
                painter.rect_filled(card, CornerRadius::same(12), card_fill);
                painter.rect_stroke(card, CornerRadius::same(12), Stroke::new(1.0, p.label_border), StrokeKind::Inside);
                // Lighter upper lip, like light catching the top of a film label.
                painter.hline(egui::Rangef::new(card.left() + 14.0, card.right() - 14.0), card.top() + 1.5, Stroke::new(1.0, with_alpha(p.label_text, if p.dark { 0.22 } else { 0.18 })));
                let mut card_resp = if audio_only {
                    // The selected video template is irrelevant to a pure
                    // audio export; the card truthfully names the audio format.
                    ui.interact(card, Id::new("template_card"), Sense::hover())
                } else {
                    ui.interact(card, Id::new("template_card"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand)
                };
                if card_resp.hovered() {
                    painter.rect_stroke(card, CornerRadius::same(12), Stroke::new(1.0, with_alpha(p.accent, 0.75)), StrokeKind::Inside);
                }
                if card_resp.has_focus() {
                    painter.rect_stroke(card.expand(1.0), CornerRadius::same(13), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                }
                let next_batch = active.map(|(tid, ..)| tid != template.id).unwrap_or(false);
                if audio_only {
                    let micro = tr(lang, "audio_card_micro");
                    let mf = theme::font(theme::scale::MICRO);
                    let chev = template_card_chevron_rect(card);
                    painter.text(pos2(card.right() - 16.0, chev.center().y), Align2::RIGHT_CENTER, micro, mf, p.label_dim);
                } else if next_batch {
                    let badge = tr(lang, "next_batch_badge");
                    painter.text(pos2(card.right() - 16.0, y + 21.0), Align2::RIGHT_CENTER, badge, theme::font(theme::scale::MICRO), p.accent_text);
                } else {
                    // Keep the affordance wholly inside the label: the chevron
                    // is anchored to the card's padding box, and the micro
                    // label sits a short gap to its left. Long translations
                    // grow leftward instead of pushing the arrow over the edge.
                    let micro = tr(lang, if copy_video_active { "copy_video_card_micro" } else { "output_template" });
                    let mf = theme::font(theme::scale::MICRO);
                    let chev = template_card_chevron_rect(card);
                    painter.text(pos2(chev.left() - TEMPLATE_CARD_CHEVRON_GAP, chev.center().y), Align2::RIGHT_CENTER, micro, mf, p.label_dim);
                    if self.template_menu_open {
                        icons::chevron_up(&painter, chev, p.label_dim, 1.7);
                    } else {
                        icons::chevron_down(&painter, chev, p.label_dim, 1.7);
                    }
                }
                // One plain phrase: codec and container are peers in a single
                // label, never "codec → container". Recommended pairings end
                // with a colored thumbs-up. There is no subtitle: the format
                // is the whole message, and fixed audio details are not shown.
                let choice = if audio_only {
                    format!("{} {}", self.audio_format.display(), tr(lang, "audio_card_suffix"))
                } else if copy_video_active {
                    // The selected codec is not being encoded. Never label a
                    // copied HEVC/VP9/etc. stream with the template's encoder
                    // name: name what is true, the source picture and target
                    // container, while the template still chooses the muxer.
                    tf(lang, "copy_video_card_title", &[("container", template.container.display())])
                } else {
                    template_choice_label(template)
                };
                a11y::disclosure(&card_resp, !audio_only && ui.is_enabled(), self.template_menu_open && !audio_only, &choice);
                let _ = painter.text(pos2(x + 16.0, y + 39.0), Align2::LEFT_CENTER, choice, theme::font_display(theme::scale::READOUT), p.label_text);
                let key_click = card_resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                let card_at = a11y::disclosure_action(ui, &card_resp, !audio_only && ui.is_enabled(), self.template_menu_open);
                // Enter/Space on the card opens the menu. While the menu is
                // already open those keys belong to the highlighted row, so
                // the card must not also toggle it closed.
                if !audio_only && (card_resp.clicked() || card_at || (key_click && !self.template_menu_open)) {
                    self.template_menu_open = !self.template_menu_open;
                    if self.template_menu_open {
                        self.task_menu_open = false;
                        self.template_menu_highlight =
                            OUTPUT_TEMPLATES.iter().position(|t| t.id == template.id).unwrap_or(0);
                    }
                }
                if !audio_only {
                    card_resp = card_resp.on_hover_text(tr(lang, if copy_video_active { "tip_template_copy" } else { "tip_template" }));
                }
                let _ = card_resp;
                // Audio-only templates have no video codec: the label card
                // eases out with the same veil as the other disabled groups.
                dim_groups.push((card, self.control_anim.video_template));
                y += 68.0 + 16.0;
                let sec_font = theme::font(theme::scale::COMPACT);

                // ---------------------------------------------------------- P0 output content
                // Batch-level track: what this run should produce. Selection
                // uses the existing amber tonal treatment; nothing here adds a
                // second primary accent.
                let out_content_y0 = y;
                let section_title = if self.remux_only { tr(lang, "encoding_remux") } else { tr(lang, "output_content_section") };
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, section_title, sec_font.clone(), p.muted);
                if let Some(b) = &self.batch {
                    let copy_changed = self.output_content == OutputContent::Separate && b.copy_video_stream != self.copy_video_stream;
                    if b.output_content != self.output_content || b.audio_format != self.audio_format || copy_changed {
                        painter.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, tr(lang, "next_batch_badge"), theme::font(theme::scale::MICRO), p.accent_text);
                    }
                }
                y += 18.0 + 6.0;
                let seg = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                painter.rect_filled(seg, CornerRadius::same(9), p.well);
                painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                let content_cell_w = (w - 6.0) / 4.0;
                let content_idx = OutputContent::ALL.iter().position(|c| *c == self.output_content).unwrap_or(0) as f32;
                self.seg_anim.output_content.approach(
                    [3.0 + content_idx * content_cell_w, 3.0, content_cell_w, 26.0],
                    dt,
                );
                let content_thumb = self.seg_anim.output_content.rect_in(seg);
                painter.rect_filled(content_thumb, CornerRadius::same(7), p.accent_tint);
                painter.rect_stroke(content_thumb, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                for (i, content) in OutputContent::ALL.iter().enumerate() {
                    let cell = Rect::from_min_size(pos2(x + 3.0 + i as f32 * content_cell_w, y + 3.0), vec2(content_cell_w, 26.0));
                    let r = ui.interact(cell, Id::new(("seg_p0_content", content.key())), if cs.output_content { Sense::click() } else { Sense::hover() });
                    let r = if cs.output_content { r.on_hover_cursor(CursorIcon::PointingHand) } else { r };
                    let active_cell = *content == self.output_content;
                    let label = tr(lang, output_content_short_key(*content));
                    a11y::radio(&r, cs.output_content && ui.is_enabled(), active_cell, tr(lang, output_content_label_key(*content)));
                    if active_cell {
                        painter.text(cell.center(), Align2::CENTER_CENTER, label, theme::font(theme::scale::COMPACT), p.accent_text);
                    } else {
                        if r.hovered() && !content_thumb.intersects(cell) {
                            painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                        }
                        painter.text(cell.center(), Align2::CENTER_CENTER, label, theme::font(theme::scale::COMPACT), if r.hovered() { p.text } else { p.muted });
                    }
                    if r.has_focus() {
                        painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    let r = r.on_hover_text(tr(lang, output_content_label_key(*content)));
                    if clicked_or_key(ui, &r, cs.output_content) {
                        actions.push(Action::SetOutputContent(*content));
                    }
                }
                y += 32.0 + 12.0;
                dim_groups.push((Rect::from_min_max(pos2(x, out_content_y0), pos2(x + w, y - 12.0)), self.control_anim.output_content));

                // ------------------------------------------ Separate fast picture path
                // Only Separate offers this choice. It is the drafting
                // preference for that mode and starts on for fresh drafts.
                // Turning it on greys the picture encoder, grade and
                // resolution below; audio format, loudness and naming are
                // deliberately outside this boundary and stay usable.
                if self.output_content == OutputContent::Separate {
                    let row = Rect::from_min_size(pos2(x, y), vec2(w, 34.0));
                    let copy_enabled = cs.copy_video_switch;
                    let cr = ui.interact(row, Id::new("p0_copy_video_row"), if copy_enabled { Sense::click() } else { Sense::hover() });
                    a11y::switch(&cr, copy_enabled && ui.is_enabled(), self.copy_video_stream, tr(lang, "copy_video_label"));
                    let cr = if copy_enabled { cr.on_hover_cursor(CursorIcon::PointingHand) } else { cr };
                    if cr.hovered() && copy_enabled {
                        painter.rect_filled(row, CornerRadius::same(8), p.raised);
                    }
                    if cr.has_focus() && copy_enabled {
                        painter.rect_stroke(row, CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    let label_col = if !copy_enabled { p.disabled } else { p.text };
                    painter.text(pos2(x + 2.0, row.center().y), Align2::LEFT_CENTER, tr(lang, "copy_video_label"), theme::font(theme::scale::BODY), label_col);
                    let sw = Rect::from_center_size(pos2(row.right() - 21.0, row.center().y), vec2(38.0, 22.0));
                    let target_on = self.copy_video_stream && copy_enabled;
                    let knob_target = if target_on { [20.0, 4.0, 14.0, 14.0] } else { [4.5, 4.5, 13.0, 13.0] };
                    self.seg_anim.copy_video.approach(knob_target, dt);
                    let knob = self.seg_anim.copy_video.rect_in(sw);
                    let on_t = ((knob.center().x - (sw.left() + 11.0)) / 16.0).clamp(0.0, 1.0);
                    painter.rect_filled(sw, CornerRadius::same(11), icons::lerp_color(p.well, p.accent_tint, on_t));
                    painter.rect_stroke(
                        sw,
                        CornerRadius::same(11),
                        Stroke::new(1.0, icons::lerp_color(p.line_strong, p.accent_border, on_t)),
                        StrokeKind::Inside,
                    );
                    let idle_knob = if copy_enabled { p.muted } else { p.disabled };
                    painter.circle_filled(knob.center(), knob.width() * 0.5, icons::lerp_color(idle_knob, p.accent, on_t));
                    let cr = cr.on_hover_text(tr(lang, "tip_copy_video"));
                    if clicked_or_key(ui, &cr, copy_enabled) {
                        actions.push(Action::SetCopyVideoStream(!self.copy_video_stream));
                    }
                    y += 34.0 + 12.0;
                }

                // ---------------------------------------------- audio format (always shown; dimmed when irrelevant)
                {
                    let audio_y0 = y;
                    let title_key = if audio_only { "audio_format_section" } else { "sidecar_format_section" };
                    painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, title_key), sec_font.clone(), p.muted);
                    y += 18.0 + 6.0;
                    let seg = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                    painter.rect_filled(seg, CornerRadius::same(9), p.well);
                    painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                    let fmt_cell_w = (w - 6.0) / 5.0;
                    let fmt_idx = AudioFormat::ALL.iter().position(|f| *f == self.audio_format).unwrap_or(0) as f32;
                    self.seg_anim.audio_format.approach([3.0 + fmt_idx * fmt_cell_w, 3.0, fmt_cell_w, 26.0], dt);
                    let fmt_thumb = self.seg_anim.audio_format.rect_in(seg);
                    painter.rect_filled(fmt_thumb, CornerRadius::same(7), p.accent_tint);
                    painter.rect_stroke(fmt_thumb, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                    for (i, fmt) in AudioFormat::ALL.iter().enumerate() {
                        let cell = Rect::from_min_size(pos2(x + 3.0 + i as f32 * fmt_cell_w, y + 3.0), vec2(fmt_cell_w, 26.0));
                        let r = ui.interact(cell, Id::new(("seg_p0_audio_fmt", fmt.key())), if cs.audio_format { Sense::click() } else { Sense::hover() });
                        let r = if cs.audio_format { r.on_hover_cursor(CursorIcon::PointingHand) } else { r };
                        let active_cell = *fmt == self.audio_format;
                        a11y::radio(&r, cs.audio_format && ui.is_enabled(), active_cell, fmt.display());
                        if active_cell {
                            painter.text(cell.center(), Align2::CENTER_CENTER, fmt.display(), theme::font(theme::scale::COMPACT), p.accent_text);
                        } else {
                            if r.hovered() && !fmt_thumb.intersects(cell) {
                                painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                            }
                            painter.text(cell.center(), Align2::CENTER_CENTER, fmt.display(), theme::font(theme::scale::COMPACT), if r.hovered() { p.text } else { p.muted });
                        }
                        if r.has_focus() {
                            painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                        }
                        if clicked_or_key(ui, &r, cs.audio_format) {
                            actions.push(Action::SetAudioFormat(*fmt));
                        }
                    }
                    y += 32.0 + 12.0;
                    dim_groups.push((Rect::from_min_max(pos2(x, audio_y0), pos2(x + w, y - 12.0)), self.control_anim.audio_format));
                }

                // ---------------------------------------------------------- P0 additional processing
                {
                    let hdr = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                    let hr = ui.interact(hdr, Id::new("p0_advanced_header"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    a11y::disclosure(&hr, ui.is_enabled(), self.advanced_open, tr(lang, "advanced_section"));
                    if hr.hovered() {
                        painter.rect_filled(hdr, CornerRadius::same(8), p.raised);
                    }
                    if hr.has_focus() {
                        painter.rect_stroke(hdr, CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    let chev = Rect::from_center_size(pos2(x + 12.0, hdr.center().y), Vec2::splat(11.0));
                    if self.advanced_open {
                        icons::chevron_up(&painter, chev, p.muted, 1.7);
                    } else {
                        icons::chevron_down(&painter, chev, p.muted, 1.7);
                    }
                    painter.text(pos2(x + 25.0, hdr.center().y), Align2::LEFT_CENTER, tr(lang, "advanced_section"), sec_font.clone(), if hr.hovered() { p.text } else { p.muted });
                    let mode_key = if self.remux_only {
                        "advanced_summary_remux"
                    } else if copy_video_active {
                        if self.loudness { "advanced_summary_copy_loud" } else { "advanced_summary_copy" }
                    } else if self.loudness {
                        "advanced_summary_loud"
                    } else if audio_only {
                        "advanced_summary_audio"
                    } else {
                        "advanced_summary_plain"
                    };
                    // Long translations (notably English) can be wider than
                    // the free half of the sidebar. Give the heading its full
                    // width and elide only the quiet right-hand summary so the
                    // two labels can never overprint each other.
                    let adv_heading = tr(lang, "advanced_section");
                    let heading_w = painter.layout_no_wrap(adv_heading.to_string(), sec_font.clone(), Color32::WHITE).size().x;
                    let summary_budget = (hdr.right() - 2.0 - (x + 25.0 + heading_w + 10.0)).max(0.0);
                    let mode_font = theme::font(theme::scale::CAPTION);
                    let summary = self.elide(&painter, tr(lang, mode_key), &mode_font, summary_budget);
                    if !summary.is_empty() {
                        painter.text(pos2(hdr.right() - 2.0, hdr.center().y), Align2::RIGHT_CENTER, summary, mode_font, p.faint);
                    }
                    // Disclosure: UIA Expand/Collapse are absolute state requests,
                    // while a click or Enter/Space toggles. Both use this command.
                    let hr_at = a11y::disclosure_action(ui, &hr, ui.is_enabled(), self.advanced_open);
                    let hr_key = hr.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space));
                    if hr.clicked() || hr_at || hr_key {
                        actions.push(Action::ToggleAdvanced);
                    }
                    y += 32.0 + 10.0;

                    if self.advanced_open {
                        {
                            let enc_y0 = y;
                            painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, "encoding_mode_section"), sec_font.clone(), p.muted);
                            y += 18.0 + 6.0;
                            let seg = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                            painter.rect_filled(seg, CornerRadius::same(9), p.well);
                            painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                            let cw = (w - 6.0) / 2.0;
                            let enc_idx = if self.remux_only { 1.0 } else { 0.0 };
                            self.seg_anim.encoding.approach([3.0 + enc_idx * cw, 3.0, cw, 26.0], dt);
                            let enc_thumb = self.seg_anim.encoding.rect_in(seg);
                            painter.rect_filled(enc_thumb, CornerRadius::same(7), p.accent_tint);
                            painter.rect_stroke(enc_thumb, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                            for (i, remux_cell_flag) in [false, true].into_iter().enumerate() {
                                let cell = Rect::from_min_size(pos2(x + 3.0 + i as f32 * cw, y + 3.0), vec2(cw, 26.0));
                                let r = ui.interact(cell, Id::new(("seg_p0_encoding", if remux_cell_flag { "remux" } else { "encode" })), if cs.remux_switch { Sense::click() } else { Sense::hover() });
                                let r = if cs.remux_switch { r.on_hover_cursor(CursorIcon::PointingHand) } else { r };
                                let active_cell = self.remux_only == remux_cell_flag;
                                let label = tr(lang, if remux_cell_flag { "encoding_remux" } else { "encoding_reencode" });
                                a11y::radio(&r, cs.remux_switch && ui.is_enabled(), active_cell, label);
                                if active_cell {
                                    painter.text(cell.center(), Align2::CENTER_CENTER, label, theme::font(theme::scale::COMPACT), p.accent_text);
                                } else {
                                    if r.hovered() && !enc_thumb.intersects(cell) {
                                        painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                                    }
                                    painter.text(cell.center(), Align2::CENTER_CENTER, label, theme::font(theme::scale::COMPACT), if r.hovered() { p.text } else { p.muted });
                                }
                                if r.has_focus() {
                                    painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                                }
                                let r = r.on_hover_text(tr(lang, if remux_cell_flag { "tip_remux" } else { "tip_reencode" }));
                                if clicked_or_key(ui, &r, cs.remux_switch) {
                                    actions.push(Action::SetRemuxOnly(remux_cell_flag));
                                }
                            }
                            if self.remux_only {
                                y += 32.0 + 2.0;
                                painter.text(pos2(x + 2.0, y + 8.0), Align2::LEFT_CENTER, tr(lang, "remux_whole_only_note"), theme::font(theme::scale::CAPTION), p.accent_text);
                                y += 16.0 + 4.0;
                            } else {
                                y += 32.0 + 10.0;
                            }
                            dim_groups.push((Rect::from_min_max(pos2(x, enc_y0), pos2(x + w, y - 4.0)), self.control_anim.remux_switch));
                        }

                        // Loudness levelling: one fixed network-friendly target,
                        // default off. Disabled under remux-only.
                        let loud_y0 = y;
                        let row = Rect::from_min_size(pos2(x, y), vec2(w, 34.0));
                        let loud_enabled = cs.loudness && !self.remux_only;
                        let lr = ui.interact(row, Id::new("p0_loudness_row"), if loud_enabled { Sense::click() } else { Sense::hover() });
                        a11y::switch(&lr, loud_enabled && ui.is_enabled(), self.loudness, tr(lang, "loudness_section"));
                        let lr = if loud_enabled { lr.on_hover_cursor(CursorIcon::PointingHand) } else { lr };
                        if lr.hovered() && loud_enabled {
                            painter.rect_filled(row, CornerRadius::same(8), p.raised);
                        }
                        if lr.has_focus() && loud_enabled {
                            painter.rect_stroke(row, CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                        }
                        let fg = if loud_enabled { p.text } else { p.disabled };
                        painter.text(pos2(x + 2.0, row.center().y), Align2::LEFT_CENTER, tr(lang, "loudness_section"), theme::font(theme::scale::BODY), fg);
                        let sw = Rect::from_center_size(pos2(row.right() - 21.0, row.center().y), vec2(38.0, 22.0));
                        painter.text(pos2(sw.left() - 8.0, row.center().y), Align2::RIGHT_CENTER, tr(lang, "loudness_target_short"), theme::font(theme::scale::CAPTION), if loud_enabled { p.faint } else { p.disabled });
                        // The loudness switch shares the same sliding-thumb
                        // easing: its knob glides between off and on, and the
                        // track tint follows the same progress.
                        let loud_target = if self.loudness && loud_enabled { 1.0 } else { 0.0 };
                        let knob_target = if loud_target > 0.5 { [20.0, 4.0, 14.0, 14.0] } else { [4.5, 4.5, 13.0, 13.0] };
                        self.seg_anim.loudness.approach(knob_target, dt);
                        let knob = self.seg_anim.loudness.rect_in(sw);
                        let on_t = ((knob.center().x - (sw.left() + 11.0)) / 16.0).clamp(0.0, 1.0);
                        painter.rect_filled(sw, CornerRadius::same(11), icons::lerp_color(p.well, p.accent_tint, on_t));
                        painter.rect_stroke(
                            sw,
                            CornerRadius::same(11),
                            Stroke::new(1.0, icons::lerp_color(p.line_strong, p.accent_border, on_t)),
                            StrokeKind::Inside,
                        );
                        let idle_knob = if loud_enabled { p.muted } else { p.disabled };
                        painter.circle_filled(knob.center(), knob.width() * 0.5, icons::lerp_color(idle_knob, p.accent, on_t));
                        let loud_tip = if loud_enabled {
                            tr(lang, "tip_loudness")
                        } else if self.remux_only {
                            tr(lang, "tip_loudness_disabled_remux")
                        } else if self.draft_merge {
                            tr(lang, "tip_loudness_disabled_merge")
                        } else {
                            tr(lang, "tip_loudness_disabled_video_only")
                        };
                        let lr = lr.on_hover_text(loud_tip);
                        if clicked_or_key(ui, &lr, loud_enabled) {
                            actions.push(Action::SetLoudness(!self.loudness));
                        }
                        y += 34.0 + 12.0;
                        dim_groups.push((Rect::from_min_max(pos2(x, loud_y0), pos2(x + w, y - 12.0)), self.control_anim.loudness));
                    }
                }

                // ---------------------------------------------------------- acceleration / encoder
                if show_video_encoder {
                let enc_group_y0 = y;
                let header_cy = y + ACCEL_HEADER_CENTER_Y;
                painter.text(pos2(x, header_cy), Align2::LEFT_CENTER, tr(lang, "encoder_section"), sec_font.clone(), p.muted);
                if self.codec_probe_running(video) {
                    // While the current codec's pass is in flight (launch,
                    // waiting for a switched-to codec or a manual re-detect)
                    // the right side is a status, not a button: the action is
                    // already running and cannot repeat.
                    let a = 0.55 + 0.45 * (0.5 + 0.5 * (time * 4.5).sin());
                    painter.text(pos2(x + w, header_cy), Align2::RIGHT_CENTER, tr(lang, "probing"), theme::font(theme::scale::CAPTION), with_alpha(p.accent_text, a));
                } else {
                    let redetect_label = tr(lang, "redetect_encoders");
                    let redetect_font = theme::font(theme::scale::COMPACT);
                    let redetect_w = self.measure_button(ui, redetect_label, Some(Icon::Refresh), redetect_font.clone(), REDETECT_BUTTON_PAD_X);
                    let redetect_rect = Rect::from_min_size(pos2(x + w - redetect_w, y), vec2(redetect_w, REDETECT_BUTTON_H));
                    if let Some((_, bk, ..)) = active {
                        if Some(bk) != self.selected_backend {
                            let badge = tr(lang, "next_batch_badge");
                            painter.text(pos2(redetect_rect.left() - 10.0, header_cy), Align2::RIGHT_CENTER, badge, theme::font(theme::scale::MICRO), p.accent_text);
                        }
                    }
                    let (rr, clicked) = self.button(ui, redetect_rect, Id::new("btn_redetect_encoders"), redetect_label, Some(Icon::Refresh), BtnKind::Secondary, cs.video_encoder, redetect_font, 8);
                    let _ = rr.on_hover_text(tr(lang, "tip_redetect"));
                    if clicked {
                        actions.push(Action::RedetectEncoders);
                    }
                }
                y += ACCEL_HEADER_H + ACCEL_HEADER_GAP;
                // Only backends for the template's video codec are listed. AV1
                // keeps its five rows; H.264/H.265 show four; VP9/ProRes one.
                for (row_idx, backend) in backends.iter().enumerate() {
                    let backend: &Backend = backend;
                    let row = Rect::from_min_size(pos2(x, y), vec2(w, 26.0));
                    let state = self.probe_state(backend.key);
                    let available = state == ProbeState::Available && cs.video_encoder;
                    let selected = self.selected_backend == Some(backend.key);
                    let mut r = ui.interact(row, Id::new(("backend_row", backend.key)), if available { Sense::click() } else { Sense::hover() });
                    a11y::radio(&r, available && ui.is_enabled(), selected, backend.label);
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
                            let a = 0.4 + 0.4 * (0.5 + 0.5 * (time * 4.5 - row_idx as f32 * 0.6).sin());
                            painter.circle_stroke(center, 7.0, Stroke::new(1.2, with_alpha(p.faint, a)));
                        }
                    }
                    let (label_col, label_font) = match state {
                        ProbeState::Available => {
                            if selected {
                                (p.text, theme::font(theme::scale::BODY))
                            } else {
                                (p.text, theme::font(theme::scale::BODY))
                            }
                        }
                        ProbeState::Unavailable => (p.disabled, theme::font(theme::scale::BODY)),
                        ProbeState::Pending => (p.faint, theme::font(theme::scale::BODY)),
                    };
                    let label_rect = painter.text(pos2(row.left() + 31.0, row.center().y), Align2::LEFT_CENTER, backend.label, label_font, label_col);
                    if let Some(note) = backend.speed_note() {
                        // Quiet inline pace hint after the encoder name, never
                        // a second right-hand status competing with readiness.
                        let note_col = if state == ProbeState::Unavailable { p.disabled } else { p.faint };
                        painter.text(pos2(label_rect.right() + 8.0, row.center().y), Align2::LEFT_CENTER, tr(lang, note), theme::font(theme::scale::MICRO), note_col);
                    }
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
                            let a = 0.55 + 0.45 * (0.5 + 0.5 * (time * 4.5 - row_idx as f32 * 0.6).sin());
                            with_alpha(p.accent_text, a)
                        }
                    };
                    let status_text = match state {
                        ProbeState::Available => tr(lang, "encoder_ready"),
                        ProbeState::Unavailable => tr(lang, "log_unavailable"),
                        ProbeState::Pending => tr(lang, "probing_short"),
                    };
                    a11y::describe(&r, status_text);
                    painter.text(pos2(row.right() - 12.0, row.center().y), Align2::RIGHT_CENTER, status_text, theme::font(theme::scale::CAPTION), status_col);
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
                dim_groups.push((Rect::from_min_max(pos2(x, enc_group_y0), pos2(x + w, y - 12.0)), self.control_anim.video_encoder));
                } // show_video_encoder: acceleration rows

                // ---------------------------------------------------------- quality / ProRes profile
                if show_grade {
                let _ = &backends;
                let quality_group_y0 = y;
                let grade_title = if is_prores { tr(lang, "prores_profile_section") } else { tr(lang, "quality") };
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, grade_title, sec_font.clone(), p.muted);
                let mut knob_right = x + w;
                let target_active = !is_prores && self.target_size_mb.is_some();
                let target_supported = !is_prores && self.target_size_supported_now();
                let grade_changed = match active {
                    Some((_, _, aq, ap, _, _, at)) => {
                        if is_prores {
                            ap != self.prores_profile
                        } else if target_active || at.is_some() {
                            at != self.target_size_mb.map(|m| m as u64)
                        } else {
                            aq != self.quality
                        }
                    }
                    None => false,
                };
                if grade_changed {
                    let badge = tr(lang, "next_batch_badge");
                    let bw = painter.layout_no_wrap(badge.to_string(), theme::font(theme::scale::MICRO), Color32::WHITE).size().x;
                    painter.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, badge, theme::font(theme::scale::MICRO), p.accent_text);
                    knob_right -= bw + 10.0;
                }
                if show_video_encoder {
                    let knob = if target_active {
                        tf(lang, "target_knob", &[("size", &self.target_size_mb.unwrap_or(0).to_string())])
                    } else {
                        let knob_key = self.backend().map(|b| b.key).unwrap_or_else(|| first_backend_for(video).key);
                        knob_summary_for(knob_key, self.quality, self.prores_profile)
                    };
                    let knob_col = if target_active { p.accent_text } else { p.faint };
                    painter.text(pos2(knob_right, y + 9.0), Align2::RIGHT_CENTER, knob, theme::font(theme::scale::CAPTION), knob_col);
                }
                y += 18.0 + 6.0;
                if is_prores {
                    // ProRes is intra-only and chosen by profile, not by a
                    // lossy CRF/CQ tier. Six real names in a 3 × 2 tonal grid.
                    let seg = Rect::from_min_size(pos2(x, y), vec2(w, 61.0));
                    painter.rect_filled(seg, CornerRadius::same(9), p.well);
                    painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                    let gap = 3.0;
                    let cell_w = (w - 6.0 - gap * 2.0) / 3.0;
                    let prores_idx = ProResProfile::ALL.iter().position(|p| *p == self.prores_profile).unwrap_or(0);
                    let prores_col = (prores_idx % 3) as f32;
                    let prores_row = (prores_idx / 3) as f32;
                    self.seg_anim.prores.approach(
                        [3.0 + prores_col * (cell_w + gap), 3.0 + prores_row * (26.0 + gap), cell_w, 26.0],
                        dt,
                    );
                    let prores_thumb = self.seg_anim.prores.rect_in(seg);
                    painter.rect_filled(prores_thumb, CornerRadius::same(7), p.accent_tint);
                    painter.rect_stroke(prores_thumb, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                    for (i, profile) in ProResProfile::ALL.iter().enumerate() {
                        let col = i % 3;
                        let row = i / 3;
                        let cell = Rect::from_min_size(
                            pos2(x + 3.0 + col as f32 * (cell_w + gap), y + 3.0 + row as f32 * (26.0 + gap)),
                            vec2(cell_w, 26.0),
                        );
                        let content = profile.display();
                        let r = ui
                            .interact(cell, Id::new(("seg_prores", profile.key())), if cs.quality { Sense::click() } else { Sense::hover() });
                        let r = if cs.quality { r.on_hover_cursor(CursorIcon::PointingHand) } else { r };
                        let active_cell = *profile == self.prores_profile;
                        a11y::radio(&r, cs.quality && ui.is_enabled(), active_cell, &content);
                        if active_cell {
                            painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font(theme::scale::COMPACT), p.accent_text);
                        } else {
                            if r.hovered() && !prores_thumb.intersects(cell) {
                                painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                            }
                            painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font(theme::scale::COMPACT), if r.hovered() { p.text } else { p.muted });
                        }
                        if r.has_focus() {
                            painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                        }
                        if clicked_or_key(ui, &r, cs.quality) {
                            actions.push(Action::SetProResProfile(*profile));
                        }
                    }
                    y += 61.0 + 6.0;
                    let pdesc = tr(lang, self.prores_profile.label_key());
                    painter.text(pos2(x + 2.0, y + 8.0), Align2::LEFT_CENTER, pdesc, theme::font(theme::scale::CAPTION), p.muted);
                    y += 16.0 + 14.0;
                } else {
                    // Segmented: High / Medium / Low.
                    let seg = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                    painter.rect_filled(seg, CornerRadius::same(9), p.well);
                    painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                    let qf = theme::font(theme::scale::COMPACT);
                    let qfu = theme::font(theme::scale::COMPACT);
                    let cell_w = (w - 6.0) / 3.0;
                    // Sliding tonal thumb follows the selected quality tier.
                    let quality_idx = Quality::ALL.iter().position(|q| *q == self.quality).unwrap_or(1) as f32;
                    self.seg_anim.quality.approach([3.0 + quality_idx * cell_w, 3.0, cell_w, 26.0], dt);
                    // Target-size mode replaces the tier: no tier is shown as
                    // selected while the size cap is on. The cells stay
                    // clickable and choosing one explicitly exits target mode.
                    let thumb = if target_active {
                        Rect::NOTHING
                    } else {
                        let thumb = self.seg_anim.quality.rect_in(seg);
                        painter.rect_filled(thumb, CornerRadius::same(7), p.accent_tint);
                        painter.rect_stroke(thumb, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                        thumb
                    };
                    for (i, q) in Quality::ALL.iter().enumerate() {
                        let cell = Rect::from_min_size(pos2(x + 3.0 + i as f32 * cell_w, y + 3.0), vec2(cell_w, 26.0));
                        let content = tr(lang, q.label_key());
                        let tw = painter.layout_no_wrap(content.to_string(), qf.clone(), Color32::WHITE).size().x;
                        let hit_r = Rect::from_center_size(cell.center(), vec2((tw + 24.0).max(cell_w), 26.0));
                        let r = ui.interact(hit_r, Id::new(("seg_quality", q.key())), if cs.quality { Sense::click() } else { Sense::hover() });
                        let r = if cs.quality { r.on_hover_cursor(CursorIcon::PointingHand) } else { r };
                        let active_cell = !target_active && *q == self.quality;
                        a11y::radio(&r, cs.quality && ui.is_enabled(), active_cell, &content);
                        if active_cell {
                            painter.text(cell.center(), Align2::CENTER_CENTER, content, qf.clone(), p.accent_text);
                        } else {
                            if r.hovered() && !thumb.intersects(cell) {
                                painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                            }
                            painter.text(cell.center(), Align2::CENTER_CENTER, content, qfu.clone(), if r.hovered() { p.text } else { p.muted });
                        }
                        if r.has_focus() {
                            painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                        }
                        if clicked_or_key(ui, &r, cs.quality) {
                            actions.push(Action::SetQuality(*q));
                        }
                    }
                    y += 32.0 + 6.0;
                    if target_active {
                        let qdesc_key = match self.quality {
                            Quality::High => "quality_desc_high",
                            Quality::Medium => "quality_desc_medium",
                            Quality::Low => "quality_desc_low",
                        };
                        // Remembered fallback tier stays readable but dimmed:
                        // it is not what this task will use until target mode
                        // is exited.
                        let qdesc = tr(lang, qdesc_key);
                        painter.text(pos2(x + 2.0, y + 8.0), Align2::LEFT_CENTER, qdesc, theme::font(theme::scale::CAPTION), p.faint);
                    } else {
                        let qdesc_key = match self.quality {
                            Quality::High => "quality_desc_high",
                            Quality::Medium => "quality_desc_medium",
                            Quality::Low => "quality_desc_low",
                        };
                        painter.text(pos2(x + 2.0, y + 8.0), Align2::LEFT_CENTER, tr(lang, qdesc_key), theme::font(theme::scale::CAPTION), p.muted);
                    }
                    y += 16.0 + (if target_supported { 10.0 } else { 14.0 });
                    if target_supported {
                        // Target size belongs to this draft/task, not to a
                        // global preset. While inactive it previews a muted
                        // editable estimate; the moment the number changes
                        // to a valid whole MB value the task enters target
                        // mode and the original quality tier is no longer
                        // active (it reappears only when the cap is cleared).
                        let estimate_request = if target_active || self.draft_merge { None } else { self.draft_estimate_request() };
                        let estimate_status = estimate_request
                            .as_ref()
                            .map(|r| self.estimator.status_for(&r.key))
                            .unwrap_or(crate::estimate::EstimateStatus::Idle);
                        // A finished real sample wins. While it is pending or if
                        // it could not run, show the clearly-labelled rough
                        // fallback so the field stays usable and never claims
                        // a measurement it does not have.
                        let estimate = if self.draft_merge && !target_active {
                            // No grey suggestion in ordered-merge mode: the cap
                            // is for the whole joined film, not the first clip.
                            None
                        } else {
                            match estimate_status {
                                crate::estimate::EstimateStatus::Ready { estimated_mib } => Some(estimated_mib),
                                _ => self.target_size_estimate_mb(),
                            }
                        };
                        let input_error = self.target_size_input_error();
                        let raw_invalid = input_error.is_some();
                        // Invalid text stays editable even if the draft has no
                        // estimate/file any more, so the user can always fix it.
                        let can_edit = cs.quality && (target_active || raw_invalid || estimate.is_some() || self.draft_merge);
                        let field = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                        let active_now = self.target_size_mb.is_some();
                        painter.rect_filled(field, CornerRadius::same(9), if active_now { p.accent_tint } else { p.well });
                        painter.rect_stroke(
                            field,
                            CornerRadius::same(9),
                            Stroke::new(1.0, if raw_invalid { p.danger } else if active_now { p.accent_border } else { p.line }),
                            StrokeKind::Inside,
                        );
                        let label = tr(lang, "target_size_label");
                        let label_font = theme::font(theme::scale::BODY);
                        let label_col = if active_now { p.accent_text } else if can_edit { p.muted } else { p.disabled };
                        let label_galley = painter.layout_no_wrap(label.to_string(), label_font.clone(), label_col);
                        let label_w = label_galley.size().x;
                        painter.galley(pos2(field.left() + 12.0, field.center().y - label_galley.size().y * 0.5), label_galley, label_col);
                        let unit = "MB";
                        let unit_font = theme::font(theme::scale::CAPTION);
                        let unit_w = painter.layout_no_wrap(unit.to_string(), unit_font.clone(), p.faint).size().x;
                        painter.text(pos2(field.right() - 12.0, field.center().y), Align2::RIGHT_CENTER, unit, unit_font, if can_edit { p.muted } else { p.disabled });
                        // Editing uses the full field height so the TextEdit's style minimum
                // (28 points) stays inside the painted 32-point well and its
                // centered galley has the same vertical axis as the label/unit.
                let edit_rect = Rect::from_min_max(
                            pos2(field.left() + 12.0 + label_w + 10.0, field.top()),
                            pos2(field.right() - 12.0 - unit_w - 8.0, field.bottom()),
                        );
                        // The raw field owns target mode while it is being edited.
                        // Only the untouched grey estimate is synthesized; an
                        // invalid user entry stays visible in red instead of
                        // snapping back to the estimate or the previous cap.
                        let mut number_buf = if active_now || !self.target_size_text.is_empty() {
                            self.target_size_text.clone()
                        } else {
                            estimate.map(|v| v.to_string()).unwrap_or_default()
                        };
                        let number_col = if active_now {
                            p.accent_text
                        } else if raw_invalid {
                            p.danger
                        } else if can_edit {
                            p.muted
                        } else {
                            p.disabled
                        };
                        let er = ui.put(
                            edit_rect,
                            TextEdit::singleline(&mut number_buf)
                                .id(Id::new("target_size_edit"))
                                .frame(egui::Frame::NONE)
                                .desired_width(f32::INFINITY)
                                .font(theme::font(theme::scale::BODY))
                                .text_color(number_col)
                                .hint_text(RichText::new("—").color(p.disabled))
                                .margin(egui::Margin::ZERO)
                                // egui 0.38's TextEdit defaults to LEFT_TOP from
                                // its atom style, which both left-aligned the
                                // value and dropped Latin digits above the CJK
                                // label in the same row. Center the editable
                                // galley (and its caret/hit testing) between
                                // the painted "目标大小≤" prefix and "MB" suffix.
                                .align(Align2::CENTER_CENTER)
                                .interactive(can_edit),
                        );
                        let er = a11y::name_widget(er, tr(lang, "a11y_target_size"));
                        if er.has_focus() && can_edit {
                            let focus_col = if raw_invalid { p.danger } else { p.accent };
                            painter.rect_stroke(field, CornerRadius::same(9), Stroke::new(1.5, focus_col), StrokeKind::Inside);
                        }
                        if er.changed() {
                            self.on_target_size_text_changed(number_buf);
                        }
                        let active_now = self.target_size_mb.is_some();
                        let input_error = self.target_size_input_error();
                        y += 32.0 + 6.0;
                        let hint_font = theme::font(theme::scale::CAPTION);
                        let (hint_text, hint_col): (&str, Color32) = if let Some(err) = input_error {
                            (self.target_size_error_text(err), p.danger)
                        } else {
                            let key = if active_now && self.draft_merge {
                                "target_size_merge_active_hint"
                            } else if active_now {
                                "target_size_active_hint"
                            } else if self.draft_merge {
                                "target_size_merge_hint"
                            } else if estimate.is_none() {
                                "target_size_waiting_hint"
                            } else {
                                match estimate_status {
                                    crate::estimate::EstimateStatus::Ready { .. } => "target_size_inactive_hint",
                                    crate::estimate::EstimateStatus::Sampling => "target_size_sampling_hint",
                                    crate::estimate::EstimateStatus::Unavailable | crate::estimate::EstimateStatus::Idle => {
                                        "target_size_rough_hint"
                                    }
                                }
                            };
                            (tr(lang, key), if active_now { p.accent_text } else { p.muted })
                        };
                        let hint = self.elide(&painter, hint_text, &hint_font, w - 4.0);
                        painter.text(pos2(x + 2.0, y + 8.0), Align2::LEFT_CENTER, hint, hint_font, hint_col);
                        let tip = format!(
                            "{}\n{}",
                            tr(lang, if self.draft_merge { "target_size_merge_tip" } else { "target_size_tip" }),
                            tr(lang, "target_size_range_tip")
                        );
                        let _ = er.on_hover_text(tip);
                        y += 16.0 + 14.0;
                    }
                }
                dim_groups.push((Rect::from_min_max(pos2(x, quality_group_y0), pos2(x + w, y - 14.0)), self.control_anim.quality));
                } // show_grade

                // ---------------------------------------------------------- resolution
                if show_video_encoder {
                let res_group_y0 = y;
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, "resolution"), sec_font.clone(), p.muted);
                let mut res_right = x + w;
                if let Some((_, _, _, _, ar, _, _)) = active {
                    if ar != self.resolution {
                        let badge = tr(lang, "next_batch_badge");
                        let bw = painter.layout_no_wrap(badge.to_string(), theme::font(theme::scale::MICRO), Color32::WHITE).size().x;
                        painter.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, badge, theme::font(theme::scale::MICRO), p.accent_text);
                        res_right -= bw + 10.0;
                    }
                }
                let res_note = match self.resolution.size() {
                    Some((rw, rh)) => format!("≤ {rw} × {rh}"),
                    None => String::new(),
                };
                if !res_note.is_empty() {
                    painter.text(pos2(res_right, y + 9.0), Align2::RIGHT_CENTER, res_note, theme::font(theme::scale::CAPTION), p.faint);
                }
                y += 18.0 + 6.0;
                let seg = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                painter.rect_filled(seg, CornerRadius::same(9), p.well);
                painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                let cell_w = (w - 6.0) / 4.0;
                let res_idx = Resolution::ALL.iter().position(|r| *r == self.resolution).unwrap_or(0) as f32;
                self.seg_anim.resolution.approach([3.0 + res_idx * cell_w, 3.0, cell_w, 26.0], dt);
                let res_thumb = self.seg_anim.resolution.rect_in(seg);
                painter.rect_filled(res_thumb, CornerRadius::same(7), p.accent_tint);
                painter.rect_stroke(res_thumb, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                for (i, res) in Resolution::ALL.iter().enumerate() {
                    let cell = Rect::from_min_size(pos2(x + 3.0 + i as f32 * cell_w, y + 3.0), vec2(cell_w, 26.0));
                    let content = if *res == Resolution::Source { tr(lang, "resolution_source_short") } else { tr(lang, res.label_key()) };
                    let hit_r = Rect::from_center_size(cell.center(), vec2((cell.width() + 4.0).min(cell_w + 6.0), 26.0));
                    let r = ui.interact(hit_r, Id::new(("seg_res", res.key())), if cs.resolution { Sense::click() } else { Sense::hover() });
                    let r = if cs.resolution { r.on_hover_cursor(CursorIcon::PointingHand) } else { r };
                    let active_cell = *res == self.resolution;
                    a11y::radio(&r, cs.resolution && ui.is_enabled(), active_cell, &content);
                    if active_cell {
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font(theme::scale::COMPACT), p.accent_text);
                    } else {
                        if r.hovered() && !res_thumb.intersects(cell) {
                            painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                        }
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font(theme::scale::COMPACT), if r.hovered() { p.text } else { p.muted });
                    }
                    if r.has_focus() {
                        painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    if clicked_or_key(ui, &r, cs.resolution) {
                        actions.push(Action::SetResolution(*res));
                    }
                }
                // No helper caption under the resolution track: the selected
                // cell and the optional "≤ W × H" readout already say enough.
                y += 32.0 + 12.0;
                dim_groups.push((Rect::from_min_max(pos2(x, res_group_y0), pos2(x + w, y - 12.0)), self.control_anim.resolution));
                } // show_video_encoder: resolution

                // ---------------------------------------------------------- file name
                // Same hairline track + tonal selected cell as Resolution.
                // Original is selectable only when no unfinished source lives
                // in the output folder; the forced suffix state is materialised
                // in the stored preference, so clearing the conflict merely
                // re-enables Original without flipping the current choice back.
                let name_y0 = y;
                let name_blocked = self.original_file_name_blocked();
                let effective_name_mode = self.effective_file_name_mode();
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, "file_name_section"), sec_font.clone(), p.muted);
                if let Some((_, _, _, _, _, am, _)) = active {
                    if am != effective_name_mode {
                        let badge = tr(lang, "next_batch_badge");
                        painter.text(pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, badge, theme::font(theme::scale::MICRO), p.accent_text);
                    }
                }
                y += 18.0 + 6.0;
                let seg = Rect::from_min_size(pos2(x, y), vec2(w, 32.0));
                painter.rect_filled(seg, CornerRadius::same(9), p.well);
                painter.rect_stroke(seg, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                let name_cell_w = (w - 6.0) / FileNameMode::ALL.len() as f32;
                let name_idx = FileNameMode::ALL.iter().position(|m| *m == effective_name_mode).unwrap_or(0) as f32;
                self.seg_anim.file_name.approach([3.0 + name_idx * name_cell_w, 3.0, name_cell_w, 26.0], dt);
                let name_thumb = self.seg_anim.file_name.rect_in(seg);
                painter.rect_filled(name_thumb, CornerRadius::same(7), p.accent_tint);
                painter.rect_stroke(name_thumb, CornerRadius::same(7), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                for (i, mode) in FileNameMode::ALL.iter().enumerate() {
                    let cell = Rect::from_min_size(pos2(x + 3.0 + i as f32 * name_cell_w, y + 3.0), vec2(name_cell_w, 26.0));
                    let content = tr(lang, mode.label_key());
                    let disabled = !cs.file_name_mode || (*mode == FileNameMode::Original && name_blocked);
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
                    a11y::radio(&r, !disabled && ui.is_enabled(), active_cell, &content);
                    if active_cell {
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font(theme::scale::COMPACT), p.accent_text);
                    } else {
                        if !disabled && r.hovered() && !name_thumb.intersects(cell) {
                            painter.rect_filled(cell, CornerRadius::same(7), p.raised);
                        }
                        let fg = if disabled {
                            p.disabled
                        } else if r.hovered() {
                            p.text
                        } else {
                            p.muted
                        };
                        painter.text(cell.center(), Align2::CENTER_CENTER, content, theme::font(theme::scale::COMPACT), fg);
                    }
                    if !disabled && r.has_focus() {
                        painter.rect_stroke(cell.expand(1.0), CornerRadius::same(8), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    let clicked = clicked_or_key(ui, &r, !disabled);
                    if *mode == FileNameMode::Original {
                        let tip = if name_blocked {
                            format!("{}\n{}", tr(lang, "tip_file_name_original"), tr(lang, "file_name_original_blocked_tip"))
                        } else {
                            tr(lang, "tip_file_name_original").to_string()
                        };
                        let _ = r.on_hover_text(tip);
                    }
                    if clicked {
                        actions.push(Action::SetFileNameMode(*mode));
                    }
                }
                y += 32.0;
                if self.file_name_mode == FileNameMode::Custom {
                    // Editable main name; the container extension is fixed by
                    // the output template and shown read-only on the right.
                    y += 6.0;
                    let field = Rect::from_min_size(pos2(x, y), vec2(w, 34.0));
                    painter.rect_filled(field, CornerRadius::same(9), p.well);
                    painter.rect_stroke(field, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                    let ext = p0::output_extension(self.template, self.output_content, self.audio_format);
                    let ext_font = theme::font(theme::scale::CAPTION);
                    let ext_w = painter.layout_no_wrap(ext.to_string(), ext_font.clone(), p.muted).size().x;
                    let ext_pos = pos2(field.right() - 11.0, field.center().y);
                    painter.text(ext_pos, Align2::RIGHT_CENTER, ext, ext_font, p.muted);
                    let edit_inner = Rect::from_min_max(pos2(field.left() + 11.0, field.top()), pos2(field.right() - ext_w - 18.0, field.bottom()));
                    let mut buf = self.custom_name.clone();
                    let er = ui.put(
                        edit_inner,
                        TextEdit::singleline(&mut buf)
                            .id(Id::new("custom_output_name_edit"))
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .font(theme::font(theme::scale::BODY))
                            .text_color(if !cs.file_name_mode { p.disabled } else { p.text })
                            .hint_text(RichText::new(tr(lang, "file_name_custom_hint")).color(p.disabled))
                            .margin(egui::Margin::ZERO)
                            .align(Align2::LEFT_CENTER)
                            .interactive(cs.file_name_mode),
                    );
                    let er = a11y::name_widget(er, tr(lang, "file_name_custom"));
                    if er.has_focus() {
                        painter.rect_stroke(field, CornerRadius::same(9), Stroke::new(1.5, p.accent), StrokeKind::Inside);
                    }
                    if er.changed() {
                        self.custom_name = buf;
                        self.custom_name_dirty = true;
                        self.preview_dirty = true;
                    }
                    y += 34.0;
                }
                let forced_suffix_warning = name_blocked && self.file_name_mode != FileNameMode::Custom;
                if forced_suffix_warning {
                    // A real conflict that changed the mode and must stay visible.
                    y += 6.0;
                    let warn_font = theme::font(theme::scale::CAPTION);
                    let warn = self.elide(&painter, tr(lang, "file_name_desc_blocked"), &warn_font, w - 4.0);
                    painter.text(pos2(x + 2.0, y + 8.0), Align2::LEFT_CENTER, warn, warn_font, p.accent_text);
                    y += 16.0 + 14.0;
                } else {
                    y += 12.0;
                }
                dim_groups.push((Rect::from_min_max(pos2(x, name_y0), pos2(x + w, y - 12.0)), self.control_anim.file_name_mode));

                // Concurrency moved to the task queue header.

                // ---------------------------------------------------------- save to
                painter.text(pos2(x, y + 9.0), Align2::LEFT_CENTER, tr(lang, "output_section"), sec_font.clone(), p.muted);
                y += 18.0 + 6.0;
                let valid = self.output_path_valid();
                let input = Rect::from_min_size(pos2(x, y), vec2(w, 34.0));
                painter.rect_filled(input, CornerRadius::same(9), p.well);
                painter.rect_stroke(input, CornerRadius::same(9), Stroke::new(1.0, p.line), StrokeKind::Inside);
                icons::folder(&painter, Rect::from_center_size(pos2(input.left() + 17.0, input.center().y), Vec2::splat(14.0)), if valid { p.faint } else { p.accent_text }, 1.5);
                let edit_inner = Rect::from_min_max(pos2(input.left() + 32.0, input.top()), pos2(input.right() - 10.0, input.bottom()));
                let mut text_buf = self.output_text.clone();
                let path_col = if valid { p.text } else { p.accent_text };
                let hint = settings::default_output_dir();
                let er = ui.put(
                    edit_inner,
                    TextEdit::singleline(&mut text_buf)
                        .id(Id::new("output_path_edit"))
                        .frame(egui::Frame::NONE)
                        .desired_width(f32::INFINITY)
                        .font(theme::font(theme::scale::BODY))
                        .text_color(path_col)
                        .hint_text(RichText::new(hint).color(p.disabled))
                        .margin(egui::Margin::ZERO)
                        .align(Align2::LEFT_CENTER),
                );
                let er = a11y::name_widget(er, tr(lang, "a11y_output_folder"));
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
                    let hint_font = theme::font(theme::scale::MICRO);
                    let hint_text = self.elide(&painter, tr(lang, "output_missing_hint"), &hint_font, w - 22.0);
                    painter.text(pos2(x + 19.0, y + 8.0), Align2::LEFT_CENTER, hint_text, hint_font, p.accent_text);
                    y += 16.0;
                }
                let choose_label = tr(lang, "output_dir_choose");
                let cf = theme::font(theme::scale::COMPACT);
                let w_choose = self.measure_button(ui, choose_label, Some(Icon::Folder), cf.clone(), 11.0);
                let r_choose = Rect::from_min_size(pos2(x, y), vec2(w_choose, 28.0));
                if self.button(ui, r_choose, Id::new("btn_choose_output"), choose_label, Some(Icon::Folder), BtnKind::Secondary, !busy, cf, 8).1 {
                    actions.push(Action::ChooseOutput);
                }
                let def_label = tr(lang, "output_dir_clear");
                let w_def = self.measure_button(ui, def_label, None, theme::font(theme::scale::COMPACT), 11.0);
                let r_def = Rect::from_min_size(pos2(r_choose.right() + 6.0, y), vec2(w_def, 28.0));
                let (dresp, dclick) = self.button(ui, r_def, Id::new("btn_default_output"), def_label, None, BtnKind::Ghost, !busy, theme::font(theme::scale::COMPACT), 8);
                let _ = dresp.on_hover_text(tr(lang, "tip_output_clear"));
                if dclick {
                    actions.push(Action::ResetOutput);
                }
                y += 28.0 + 7.0;
                icons::lock(&painter, Rect::from_center_size(pos2(x + 8.0, y + 7.5), Vec2::splat(12.0)), p.faint, 1.4);
                let note_font = theme::font(theme::scale::MICRO);
                let note = self.elide(&painter, tr(lang, "output_naming_note"), &note_font, w - 24.0);
                painter.text(pos2(x + 20.0, y + 7.5), Align2::LEFT_CENTER, note, note_font, p.faint);
                let _ = y;

                // Dimmed (disabled) parameter groups keep their labels visible
                // while a smooth panel-colored veil eases in over ~200 ms.
                for (rect, alpha) in &dim_groups {
                    let dim = ((1.0 - *alpha) / 0.62).clamp(0.0, 1.0);
                    if dim > 0.01 {
                        painter.rect_filled(*rect, CornerRadius::same(8), with_alpha(p.panel, dim * 0.80));
                    }
                }
            });
        });

        // Fixed sidebar footer: the primary task action never scrolls away.
        // Its plate starts high enough to hold a full caption-size status line
        // above the button; the scroll viewport ends where this plate begins.
        let fixed_top = inner.max.y - 54.0;
        painter.rect_filled(
            Rect::from_min_max(pos2(rect.left() + 1.0, fixed_top - 18.0), rect.max),
            CornerRadius::ZERO,
            p.panel,
        );
        painter.hline(rect.x_range(), fixed_top - 18.0, Stroke::new(1.0, p.line));
        let fx = inner.left();
        let fw = inner.width();
        if self.editing.is_some() {
            let dirty = self.edit_is_dirty();
            let update_label = if dirty { tr(lang, "btn_update_snapshot") } else { tr(lang, "btn_finish_view") };
            let cancel_label = tr(lang, "btn_cancel_edit");
            let uf = theme::font(theme::scale::BODY);
            let cf = theme::font(theme::scale::COMPACT);
            let cw = self.measure_button(ui, cancel_label, None, cf.clone(), 11.0);
            let cancel_rect = Rect::from_min_size(pos2(fx + fw - cw, fixed_top + 4.0), vec2(cw, 40.0));
            let (_, cancel_click) = self.button(ui, cancel_rect, Id::new("btn_sidebar_cancel_edit"), cancel_label, None, BtnKind::Ghost, true, cf, 8);
            if cancel_click {
                actions.push(Action::CancelEdit);
            }
            let update_w = fw - cw - 6.0;
            let update_rect = Rect::from_min_size(pos2(fx, fixed_top + 4.0), vec2(update_w, 40.0));
            let (_, update_click) = self.button(ui, update_rect, Id::new("btn_sidebar_update"), update_label, Some(Icon::Pencil), BtnKind::Tonal, !self.queue.is_empty(), uf, 9);
            if update_click {
                actions.push(Action::UpdateTaskSnapshot);
            }
            if dirty {
                let dot = pos2(update_rect.right() - 8.0, update_rect.top() + 6.0);
                painter.circle_filled(dot, 4.0, p.accent);
                let has_history = self.editing.as_ref().and_then(|ed| self.tasks.get(ed.task_id))
                    .map(|t| t.state.is_completed() || t.state.is_interrupted()).unwrap_or(false);
                let msg = if has_history { tr(lang, "edit_full_rerun_warning") } else { tr(lang, "unsaved_changes") };
                let font = theme::font(theme::scale::CAPTION);
                let shown = self.elide(&painter, msg, &font, fw);
                painter.text(pos2(fx, fixed_top - 6.0), Align2::LEFT_CENTER, shown, font, p.accent_text);
                if has_history {
                    let tip_r = Rect::from_min_max(pos2(fx, fixed_top - 18.0), pos2(fx + fw, fixed_top + 6.0));
                    ui.interact(tip_r, Id::new("sidebar_rerun_warning_tip"), Sense::hover()).on_hover_text(tr(lang, "edit_full_rerun_warning"));
                }
            }
        } else {
            let enqueue_label = tr(lang, "btn_add_to_queue");
            let ef = theme::font(theme::scale::BODY);
            let btn_rect = Rect::from_min_size(pos2(fx, fixed_top + 4.0), vec2(fw, 40.0));
            let enabled = !self.queue.is_empty();
            let (enqueue_resp, clicked) = self.button(ui, btn_rect, Id::new("btn_sidebar_enqueue"), enqueue_label, Some(Icon::Plus), BtnKind::Tonal, enabled, ef, 9);
            enqueue_resp.on_hover_text(tr(lang, "tip_add_to_queue"));
            if clicked {
                actions.push(Action::EnqueueTask);
            }
            if !enabled {
                painter.text(
                    pos2(fx + fw / 2.0, fixed_top - 6.0),
                    Align2::CENTER_CENTER,
                    tr(lang, "task_enqueue_empty_hint"),
                    theme::font(theme::scale::CAPTION),
                    p.faint,
                );
            } else if let Some(problem) = self.merge_draft_problem() {
                // Show the concrete merge precondition right above the same
                // Add to Queue button used by every other draft kind. When
                // unburned soft subtitles are the only blocker, offer a one-click
                // clear without touching burned tracks or files on disk.
                if problem == "merge_soft_subs_short" {
                    let clear_label = tr(lang, "merge_clear_soft_subs");
                    let cf = theme::font(theme::scale::CAPTION);
                    let bw = self.measure_button(ui, clear_label, None, cf.clone(), 8.0);
                    let brect = Rect::from_min_size(pos2(fx + fw - bw, fixed_top - 19.0), vec2(bw, 24.0));
                    let hint = tr(lang, problem);
                    let shown = self.elide(&painter, hint, &cf, (fw - bw - 8.0).max(0.0));
                    painter.text(pos2(fx, fixed_top - 6.0), Align2::LEFT_CENTER, shown, cf.clone(), p.accent_text);
                    let (resp, clicked) = self.button(ui, brect, Id::new("btn_clear_draft_soft_subs"), clear_label, None, BtnKind::Secondary, true, cf, 7);
                    resp.on_hover_text(tr(lang, "tip_clear_soft_subs"));
                    if clicked {
                        actions.push(Action::ClearDraftSoftSubtitles);
                    }
                } else {
                    let hint = tr(lang, problem);
                    let font = theme::font(theme::scale::CAPTION);
                    let shown = self.elide(&painter, hint, &font, fw);
                    painter.text(pos2(fx + fw / 2.0, fixed_top - 6.0), Align2::CENTER_CENTER, shown, font, p.accent_text);
                }
            }
        }

        // Anchored beneath the label card. `menu_was_open` suppresses drawing
        // on the very frame the card toggled it, so the opening click/key is
        // never mistaken for a row selection.
        if menu_was_open && self.template_menu_open {
            if let Some(anchor) = menu_anchor {
                self.draw_template_menu(ctx, anchor, actions);
            }
        }
    }

    /// Task-family picker. Choosing a kind writes the corresponding legacy
    /// switches (remux_only / output_content) so the user never has to hunt
    /// for hidden mutual-exclusion toggles.
    fn draw_task_kind_menu(&mut self, ctx: &egui::Context, anchor: Rect, actions: &mut Vec<Action>) {
        if had_modal_overlay(self) {
            self.task_menu_open = false;
            return;
        }
        let p = self.pal.clone();
        let lang = self.lang;
        let menu_w = anchor.width().max(240.0);
        let pointer_moved = ctx.input(|i| i.pointer.delta() != Vec2::ZERO);
        let mut choose: Option<TaskKind> = None;
        let mut close = false;
        let mut highlight = self.task_menu_highlight.min(TaskKind::AVAILABLE.len() - 1);
        let (down, up, enter, escape, tab) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowDown),
                i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::Enter) || i.key_pressed(Key::Space),
                i.key_pressed(Key::Escape),
                i.key_pressed(Key::Tab),
            )
        });
        let count = TaskKind::AVAILABLE.len();
        if down {
            highlight = (highlight + 1) % count;
        }
        if up {
            highlight = (highlight + count - 1) % count;
        }
        if escape || tab {
            close = true;
        }
        if enter {
            choose = Some(TaskKind::AVAILABLE[highlight]);
        }
        let area = egui::Area::new(Id::new("task_kind_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(anchor.left(), anchor.bottom() + 6.0))
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.raised)
                    .stroke(Stroke::new(1.0, p.line_strong))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(6))
                    .shadow(ui.style().visuals.popup_shadow)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        let inner_w = (menu_w - 12.0).max(220.0);
                        ui.set_width(inner_w);
                        let painter = ui.painter().clone();
                        let current_kind = self.now_params().kind();
                        for (idx, kind) in TaskKind::AVAILABLE.iter().enumerate() {
                            let (slot, resp) = ui.allocate_exact_size(vec2(inner_w, 46.0), Sense::click());
                            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                            if resp.hovered() && pointer_moved {
                                highlight = idx;
                            }
                            let row = slot.shrink2(vec2(8.0, 0.0));
                            let selected = *kind == current_kind;
                            let lit = idx == highlight;
                            a11y::menu_radio(&resp, ui.is_enabled(), selected, tr(lang, kind.label_key()));
                            a11y::describe(&resp, tr(lang, kind_desc_key(*kind)));
                            if selected {
                                painter.rect_filled(row, CornerRadius::same(8), p.accent_tint);
                                painter.rect_stroke(row, CornerRadius::same(8), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                                icons::check(&painter, Rect::from_center_size(pos2(row.left() + 12.0, row.center().y), Vec2::splat(12.0)), p.accent_text, 1.8);
                            } else if lit {
                                painter.rect_filled(row, CornerRadius::same(8), p.raised_hover);
                                painter.rect_stroke(row, CornerRadius::same(8), Stroke::new(1.0, p.line_strong), StrokeKind::Inside);
                            }
                            let label_font = theme::font(theme::scale::BODY);
                            let desc_font = theme::font(theme::scale::CAPTION);
                            let label_col = if selected { p.accent_text } else { p.text };
                            painter.text(pos2(row.left() + 24.0, row.center().y - 9.0), Align2::LEFT_CENTER, tr(lang, kind.label_key()), label_font, label_col);
                            let desc = tr(lang, kind_desc_key(*kind));
                            let desc = self.elide(&painter, desc, &desc_font, row.width() - 34.0);
                            painter.text(pos2(row.left() + 24.0, row.center().y + 9.0), Align2::LEFT_CENTER, desc, desc_font, if selected { p.accent_text } else { p.muted });
                            if resp.clicked() {
                                choose = Some(*kind);
                            }
                        }
                    });
            });
        self.task_menu_highlight = highlight;
        if choose.is_none() && !close {
            let pressed = ctx.input(|i| i.pointer.any_pressed());
            if pressed {
                if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                    let menu_rect = area.response.rect;
                    if !menu_rect.contains(pos) && !anchor.contains(pos) {
                        close = true;
                    }
                }
            }
        }
        if let Some(kind) = choose {
            actions.push(Action::SelectTaskKind(kind));
            close = true;
        }
        if close {
            self.task_menu_open = false;
        }
    }

    /// Floating output-template picker. Built-in templates are grouped by
    /// video codec in registry order. Each row is only the codec and container
    /// as one plain phrase (`H.264 MP4`), with a thumbs-up after the container
    /// on the few recommended pairings. Audio is fixed and intentionally not
    /// shown here; nothing on this surface suggests it can be tuned.
    ///
    /// Hierarchy is carried by position as well as type: headings sit at the
    /// popup's text margin, while the options live inside inset rows beneath
    /// them with a reserved leading slot for the selected tick. The current
    /// template stays amber-tinted; the single hover/keyboard highlight is a
    /// quiet neutral pill so it can never be mistaken for a second selection.
    /// Arrow keys move that highlight with wrap-around, a moving pointer hands
    /// it to the row under the cursor, Enter/Space or a click chooses, and
    /// Escape, Tab or a press outside closes without changing anything.
    fn draw_template_menu(&mut self, ctx: &egui::Context, anchor: Rect, actions: &mut Vec<Action>) {
        // This picker is its own foreground Area with raw keyboard/pointer
        // handling, so a disabled main Ui does not silence it. Dismiss it as
        // soon as a modal dialog takes ownership of input.
        if self.trim_dialog.is_some() || self.subtitle_dialog.is_some() || self.close_dialog || self.is_updating() {
            self.template_menu_open = false;
            return;
        }
        let p = self.pal.clone();
        let menu_w = anchor.width();
        let mut choose: Option<&'static OutputTemplate> = None;
        let mut close = false;
        let mut highlight = self.template_menu_highlight.min(OUTPUT_TEMPLATES.len().saturating_sub(1));
        let pointer_moved = ctx.input(|i| i.pointer.delta() != Vec2::ZERO);

        let area = egui::Area::new(Id::new("output_template_menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(anchor.left(), anchor.bottom() + 6.0))
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.raised)
                    .stroke(Stroke::new(1.0, p.line_strong))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(6))
                    .shadow(ui.style().visuals.popup_shadow)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        let inner_w = (menu_w - 12.0).max(180.0);
                        ui.set_width(inner_w);
                        let painter = ui.painter().clone();

                        let (down, up, enter, escape, tab) = ctx.input(|i| {
                            (
                                i.key_pressed(Key::ArrowDown),
                                i.key_pressed(Key::ArrowUp),
                                i.key_pressed(Key::Enter) || i.key_pressed(Key::Space),
                                i.key_pressed(Key::Escape),
                                i.key_pressed(Key::Tab),
                            )
                        });
                        let count = OUTPUT_TEMPLATES.len();
                        if count > 0 {
                            if down {
                                highlight = (highlight + 1) % count;
                            }
                            if up {
                                highlight = (highlight + count - 1) % count;
                            }
                        }
                        if escape || tab {
                            close = true;
                        }
                        if enter && count > 0 {
                            choose = Some(&OUTPUT_TEMPLATES[highlight]);
                        }

                        let mut last_video: Option<VideoCodec> = None;
                        for (idx, template) in OUTPUT_TEMPLATES.iter().enumerate() {
                            if last_video != Some(template.video) {
                                // A little more air above a heading than below it
                                // keeps each heading bound to the options it names.
                                if last_video.is_some() {
                                    let _ = ui.allocate_exact_size(vec2(inner_w, TEMPLATE_MENU_GROUP_GAP), Sense::hover());
                                }
                                last_video = Some(template.video);
                                let (head, _) = ui.allocate_exact_size(vec2(inner_w, TEMPLATE_MENU_HEADER_H), Sense::hover());
                                let heading_col = if template.video == self.template.video { p.accent_text } else { p.muted };
                                painter.text(
                                    pos2(head.left() + TEMPLATE_MENU_HEADING_X, head.center().y),
                                    Align2::LEFT_CENTER,
                                    template.video.heading(),
                                    theme::font(theme::scale::MICRO),
                                    heading_col,
                                );
                            }
                            let (slot, resp) = ui.allocate_exact_size(vec2(inner_w, TEMPLATE_MENU_ROW_H), Sense::click());
                            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                            // Hover only claims the highlight when the pointer
                            // actually moves. A pointer parked over a row must
                            // not cancel the arrow keys while they step through.
                            if resp.hovered() && pointer_moved {
                                highlight = idx;
                            }
                            let selected = template.id == self.template.id;
                            let lit = idx == highlight;
                            a11y::menu_radio(&resp, ui.is_enabled(), selected, template.label());
                            let row = slot.shrink2(vec2(TEMPLATE_MENU_ROW_INSET_X, 0.0));
                            let row_radius = CornerRadius::same(8);
                            if selected {
                                painter.rect_filled(row, row_radius, p.accent_tint);
                                painter.rect_stroke(row, row_radius, Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
                                let tick = Rect::from_center_size(
                                    pos2(row.left() + TEMPLATE_MENU_TICK_CENTER_X, row.center().y),
                                    Vec2::splat(12.0),
                                );
                                icons::check(&painter, tick, p.accent_text, 1.8);
                            } else if lit {
                                painter.rect_filled(row, row_radius, p.raised_hover);
                                painter.rect_stroke(row, row_radius, Stroke::new(1.0, p.line_strong), StrokeKind::Inside);
                            }
                            let label_font = theme::font(theme::scale::BODY);
                            let label_col = if selected { p.accent_text } else { p.text };
                            painter.text(
                                pos2(row.left() + TEMPLATE_MENU_LABEL_X, row.center().y),
                                Align2::LEFT_CENTER,
                                template_choice_label(template),
                                label_font,
                                label_col,
                            );
                            if resp.clicked() {
                                choose = Some(template);
                            }
                        }
                    });
            });

        self.template_menu_highlight = highlight;
        // A press anywhere outside the popup (except the card, which toggles on
        // its own) dismisses it without changing the selection.
        if choose.is_none() && !close {
            let pressed = ctx.input(|i| i.pointer.any_pressed());
            if pressed {
                if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                    let menu_rect = area.response.rect;
                    if !menu_rect.contains(pos) && !anchor.contains(pos) {
                        close = true;
                    }
                }
            }
        }
        if let Some(template) = choose {
            actions.push(Action::SelectTemplate(template));
            close = true;
        }
        if close {
            self.template_menu_open = false;
        }
    }
}

#[cfg(test)]
mod template_picker_layout_tests {
    use super::*;
    use crate::formats::template_by_id;

    #[test]
    fn recommendation_emoji_follows_the_container_only_on_recommended_templates() {
        let shown = |id: &str| template_choice_label(template_by_id(id).unwrap());
        assert_eq!(shown("h264-mp4"), "H.264 MP4 👍");
        assert_eq!(shown("hevc-mp4"), "H.265 MP4 👍");
        assert_eq!(shown("av1-mp4"), "AV1 MP4 👍");
        assert_eq!(shown("vp9-mkv"), "VP9 MKV 👍");
        for id in ["h264-mkv", "hevc-mkv", "av1-mkv", "av1-webm", "vp9-webm", "prores-mov"] {
            let text = shown(id);
            assert!(!text.contains(RECOMMENDED_MARK), "{id} must not carry the recommendation mark");
            assert!(!text.contains("→"));
        }
        assert_eq!(shown("prores-mov"), "ProRes MOV");
    }

    #[test]
    fn card_chevron_keeps_its_full_padding_inside_the_label() {
        for width in [284.0, 300.0, 420.0] {
            let card = Rect::from_min_size(pos2(880.0, 132.0), vec2(width, 68.0));
            let chevron = template_card_chevron_rect(card);
            assert!(card.contains_rect(chevron));
            assert!((card.right() - chevron.right() - TEMPLATE_CARD_CHEVRON_RIGHT).abs() < 1e-4);
            assert!((chevron.left() - TEMPLATE_CARD_CHEVRON_GAP) > card.left());
            assert!(chevron.top() > card.top() && chevron.bottom() < card.bottom());
        }
    }

    #[test]
    fn template_options_are_inset_and_rhythm_binds_each_group_to_its_heading() {
        // Heading and row pill share an inner margin; the option label and
        // tick slot then step inward beneath the heading.
        let heading_x = TEMPLATE_MENU_HEADING_X;
        let row_left = TEMPLATE_MENU_ROW_INSET_X;
        let label_x = row_left + TEMPLATE_MENU_LABEL_X;
        assert!((heading_x - row_left).abs() < 1e-4);
        assert!(label_x - heading_x >= 24.0);

        // The tick sits wholly inside the row's leading slot and clears the label.
        let tick_half = 6.0;
        let tick_center = row_left + TEMPLATE_MENU_TICK_CENTER_X;
        assert!(tick_center - tick_half > row_left);
        assert!(tick_center + tick_half + 6.0 <= label_x);

        // More air above each heading than between a heading and its options.
        let below_heading = TEMPLATE_MENU_HEADER_H / 2.0;
        let above_later_heading = TEMPLATE_MENU_GROUP_GAP + below_heading;
        assert!(above_later_heading > below_heading);
    }

    #[test]
    fn acceleration_header_holds_a_full_height_button_with_clear_air_below() {
        assert_eq!(ACCEL_HEADER_H, REDETECT_BUTTON_H);
        assert!(ACCEL_HEADER_GAP >= 6.0, "rows must not crowd the button");
        // The heading and the control share one optical centre line.
        assert_eq!(ACCEL_HEADER_CENTER_Y, ACCEL_HEADER_H / 2.0);
        assert!(REDETECT_BUTTON_PAD_X >= 8.0);
    }
}
