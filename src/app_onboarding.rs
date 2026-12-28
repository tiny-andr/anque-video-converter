// Included in app.rs: the first-run guided tour overlay, its highlight
// anchors and the single-key persisted completion flag.

#[derive(Clone, Debug)]
struct TourSession {
    index: usize,
    replay: bool,
}

/// Screen rectangles of the real controls the tour points at, recorded by the
/// normal draw pass every frame. Missing entries simply fall back to a
/// centered card instead of guessing coordinates.
#[derive(Default, Clone, Debug)]
struct TourAnchors {
    task_kind: Option<Rect>,
    add_files: Option<Rect>,
    draft_area: Option<Rect>,
    template: Option<Rect>,
    sidebar: Option<Rect>,
    start: Option<Rect>,
    settings: Option<Rect>,
}

impl ConverterApp {
    /// Open the first-run tour once the window has no other dialog or update
    /// report on top. Called every frame; the pending flag is cleared only
    /// when the tour actually opens.
    fn start_first_run_tour_if_ready(&mut self, ctx: &egui::Context) {
        if !self.tour_pending_first_run || self.tour.is_some() {
            return;
        }
        let blocked = self.trim_dialog.is_some()
            || self.subtitle_dialog.is_some()
            || self.close_dialog
            || self.discard_edit_dialog
            || self.confirm_rerun_dialog
            || self.clear_tasks_dialog
            || self.settings_dialog
            || self.is_updating()
            || self.update_report.is_some()
            || self.update_failure.is_some();
        if blocked {
            return;
        }
        self.tour_pending_first_run = false;
        self.tour = Some(TourSession { index: 0, replay: false });
        ctx.request_repaint();
    }

    /// Settings -> "Take the tour again": read-only replay, never writes the
    /// seen flag or changes any preference.
    fn begin_tour_replay(&mut self, ctx: &egui::Context) {
        self.settings_dialog = false;
        self.tour = Some(TourSession { index: 0, replay: true });
        ctx.request_repaint();
    }

    fn tour_anchor_rect(&self, anchor: onboarding::TourAnchor) -> Option<Rect> {
        use onboarding::TourAnchor as A;
        match anchor {
            A::None => None,
            A::TaskKind => self.tour_anchors.task_kind,
            A::AddFiles => self.tour_anchors.add_files.or(self.tour_anchors.draft_area),
            A::Template => self.tour_anchors.template,
            A::Sidebar => self.tour_anchors.sidebar,
            A::Start => self.tour_anchors.start,
            A::Settings => self.tour_anchors.settings,
        }
    }

    fn tour_next(&mut self, ctx: &egui::Context) {
        let Some(session) = self.tour.as_ref() else { return };
        if onboarding::is_last(session.index) {
            self.tour_finish(ctx);
            return;
        }
        let next = onboarding::next_index(session.index);
        if let Some(session) = self.tour.as_mut() {
            session.index = next;
        }
        ctx.request_repaint();
    }

    fn tour_prev(&mut self, ctx: &egui::Context) {
        let Some(session) = self.tour.as_mut() else { return };
        let prev = onboarding::prev_index(session.index);
        if prev != session.index {
            session.index = prev;
            ctx.request_repaint();
        }
    }

    /// Finish or skip. Only a first-run session records the seen flag (and the
    /// installation token when launched from an installed copy); a replay
    /// closes without touching the user's settings file.
    fn tour_finish(&mut self, ctx: &egui::Context) {
        let Some(session) = self.tour.take() else { return };
        if !session.replay {
            let _ = self.persist_preference(settings::Preference::OnboardingTourSeen(true));
            if let Some(id) = self.tour_install_id.clone() {
                let _ = self.persist_preference(settings::Preference::OnboardingTourInstallId(id));
            }
        }
        ctx.request_repaint();
    }

    fn draw_tour(&mut self, ui: &mut Ui, ctx: &egui::Context, screen: Rect) {
        let Some(session) = self.tour.clone() else { return };
        let p = self.pal.clone();
        let lang = self.lang;
        let total = onboarding::STEPS.len();
        let index = session.index.min(total.saturating_sub(1));
        let step = &onboarding::STEPS[index];
        let painter = ui.painter().clone();

        // Claim the whole window so nothing underneath can be clicked or
        // dragged; controls drawn later in this pass sit on top of this hit
        // area and stay interactive.
        let blocker = ui.interact(screen, Id::new("tour_blocker"), Sense::click_and_drag());
        let _ = blocker;

        let hole = self
            .tour_anchor_rect(step.anchor)
            .map(|r| r.expand(6.0).intersect(screen.shrink(6.0)))
            .filter(|r| r.width() >= 8.0 && r.height() >= 8.0);

        // Scrim: dim everything except the highlighted control. Four
        // surrounding rectangles cut the hole; the accent ring marks it.
        let scrim = if p.dark {
            Color32::from_rgba_unmultiplied(8, 6, 5, 196)
        } else {
            Color32::from_rgba_unmultiplied(30, 22, 17, 120)
        };
        if let Some(h) = hole {
            if h.top() > screen.top() {
                painter.rect_filled(
                    Rect::from_min_max(screen.min, pos2(screen.max.x, h.top())),
                    CornerRadius::ZERO,
                    scrim,
                );
            }
            if h.bottom() < screen.bottom() {
                painter.rect_filled(
                    Rect::from_min_max(pos2(screen.min.x, h.bottom()), screen.max),
                    CornerRadius::ZERO,
                    scrim,
                );
            }
            if h.left() > screen.left() {
                painter.rect_filled(
                    Rect::from_min_max(pos2(screen.min.x, h.top()), pos2(h.left(), h.bottom())),
                    CornerRadius::ZERO,
                    scrim,
                );
            }
            if h.right() < screen.right() {
                painter.rect_filled(
                    Rect::from_min_max(pos2(h.right(), h.top()), pos2(screen.max.x, h.bottom())),
                    CornerRadius::ZERO,
                    scrim,
                );
            }
            painter.rect_stroke(
                h.expand(5.0),
                CornerRadius::same(16),
                Stroke::new(5.0, with_alpha(p.accent, 0.14)),
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                h.expand(2.0),
                CornerRadius::same(14),
                Stroke::new(3.0, with_alpha(p.accent, 0.30)),
                StrokeKind::Inside,
            );
            painter.rect_stroke(h, CornerRadius::same(12), Stroke::new(1.8, p.accent), StrokeKind::Inside);
        } else {
            painter.rect_filled(screen, CornerRadius::ZERO, scrim);
        }

        // Card copy measured before positioning so the card never runs off
        // the window and always sits beside the highlighted control.
        const CARD_W: f32 = 404.0;
        const PAD: f32 = 20.0;
        const HEADER_H: f32 = 28.0;
        const FOOTER_H: f32 = 36.0;
        let content_w = CARD_W - PAD * 2.0;
        let counter = tf(
            lang,
            "tour_step_counter",
            &[("n", &(index + 1).to_string()), ("total", &total.to_string())],
        );
        let skip_label = tr(lang, "tour_skip");
        let back_label = tr(lang, "tour_back");
        let next_label = tr(lang, if onboarding::is_last(index) { "tour_done" } else { "tour_next" });
        let title = tr(lang, step.title_key);
        let body = tr(lang, step.body_key);
        let note = tr(lang, step.note_key);
        let title_galley = theme::layout_wrapped(
            &painter,
            title,
            theme::font_semibold(theme::scale::TITLE),
            p.text,
            content_w,
            24.0,
        );
        let body_galley = theme::layout_wrapped(
            &painter,
            body,
            theme::font(theme::scale::BODY),
            p.muted,
            content_w,
            theme::scale::LINE_BODY,
        );
        let note_galley = if note.is_empty() {
            None
        } else {
            Some(theme::layout_wrapped(
                &painter,
                note,
                theme::font(theme::scale::CAPTION),
                p.accent_text,
                content_w - 24.0,
                theme::scale::LINE_CAPTION,
            ))
        };
        let note_h = note_galley.as_ref().map(|g| g.size().y + 16.0).unwrap_or(0.0);
        let note_block = if note_h > 0.0 { 12.0 + note_h } else { 0.0 };
        let inner_h = HEADER_H
            + 8.0
            + title_galley.size().y
            + 8.0
            + body_galley.size().y
            + note_block
            + 16.0
            + FOOTER_H;
        let card_size = vec2(CARD_W, inner_h + PAD * 2.0);
        let card_pos = place_tour_card(hole, card_size, screen);
        let card = Rect::from_min_size(card_pos, card_size);

        let shadow = egui::epaint::Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: Color32::from_black_alpha(if p.dark { 120 } else { 70 }),
        };
        painter.add(shadow.as_shape(card, CornerRadius::same(14)));
        painter.rect_filled(card, CornerRadius::same(14), p.surface);
        painter.rect_stroke(card, CornerRadius::same(14), Stroke::new(1.0, p.line_strong), StrokeKind::Inside);
        // A quiet amber hairline along the top edge marks the one live tour.
        painter.hline(
            egui::Rangef::new(card.left() + 16.0, card.right() - 16.0),
            card.top() + 1.0,
            Stroke::new(1.0, with_alpha(p.accent, 0.55)),
        );

        let x = card.left() + PAD;
        let mut y = card.top() + PAD;
        painter.text(
            pos2(x, y + HEADER_H * 0.5),
            Align2::LEFT_CENTER,
            counter,
            theme::font_semibold(theme::scale::CAPTION),
            p.accent_text,
        );

        let text_bottom = card.bottom() - PAD - FOOTER_H - 16.0;
        let text_resp = ui.interact(
            Rect::from_min_max(pos2(x, y), pos2(card.right() - PAD, text_bottom)),
            Id::new("tour_copy"),
            Sense::hover(),
        );
        a11y::text(&text_resp, format!("{title}. {body} {note}"));

        y += HEADER_H + 8.0;
        painter.galley(pos2(x, y), title_galley.clone(), p.text);
        y += title_galley.size().y + 8.0;
        painter.galley(pos2(x, y), body_galley.clone(), p.muted);
        y += body_galley.size().y;
        if let Some(note_galley) = note_galley {
            y += 12.0;
            let note_rect = Rect::from_min_size(pos2(x, y), vec2(content_w, note_h));
            painter.rect_filled(note_rect, CornerRadius::same(10), p.accent_tint);
            painter.rect_stroke(note_rect, CornerRadius::same(10), Stroke::new(1.0, p.accent_border), StrokeKind::Inside);
            painter.galley(pos2(note_rect.left() + 12.0, note_rect.top() + 8.0), note_galley, p.accent_text);
        }

        let footer_y = card.bottom() - PAD - FOOTER_H;
        let footer_mid = footer_y + FOOTER_H * 0.5;
        // Progress dots: current step is a short amber bar, visited steps are
        // dim amber, remaining steps are hairlines.
        let mut dot_x = x;
        for i in 0..total {
            let w = if i == index { 14.0 } else { 6.0 };
            let dot = Rect::from_center_size(pos2(dot_x + w * 0.5, footer_mid), vec2(w, 6.0));
            let col = if i == index {
                p.accent
            } else if i < index {
                p.accent_border
            } else {
                p.line_strong
            };
            painter.rect_filled(dot, CornerRadius::same(3), col);
            dot_x += w + 5.0;
        }

        let body_font = theme::font(theme::scale::BODY);
        let next_w = self
            .measure_button(ui, next_label, None, body_font.clone(), 18.0)
            .max(104.0);
        let next_rect = Rect::from_min_size(
            pos2(card.right() - PAD - next_w, footer_mid - 18.0),
            vec2(next_w, FOOTER_H),
        );
        let (_, next_clicked) = self.button(
            ui,
            next_rect,
            Id::new("tour_next"),
            next_label,
            None,
            BtnKind::Primary,
            true,
            body_font.clone(),
            9,
        );
        let mut back_clicked = false;
        if index > 0 {
            let back_w = self.measure_button(ui, back_label, None, body_font.clone(), 14.0);
            let back_rect = Rect::from_min_size(
                pos2(next_rect.left() - 8.0 - back_w, footer_mid - 18.0),
                vec2(back_w, FOOTER_H),
            );
            let (_, clicked) = self.button(
                ui,
                back_rect,
                Id::new("tour_back"),
                back_label,
                None,
                BtnKind::Secondary,
                true,
                body_font,
                9,
            );
            back_clicked = clicked;
        }
        let skip_font = theme::font(theme::scale::COMPACT);
        let skip_w = self.measure_button(ui, skip_label, None, skip_font.clone(), 10.0);
        let skip_rect = Rect::from_min_size(
            pos2(card.right() - PAD - skip_w, card.top() + PAD - 2.0),
            vec2(skip_w, HEADER_H),
        );
        let (_, skip_clicked) = self.button(
            ui,
            skip_rect,
            Id::new("tour_skip"),
            skip_label,
            None,
            BtnKind::Ghost,
            true,
            skip_font,
            8,
        );

        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let left = ctx.input(|i| i.key_pressed(Key::ArrowLeft));
        let right = ctx.input(|i| i.key_pressed(Key::ArrowRight));
        if escape || skip_clicked {
            self.tour_finish(ctx);
        } else if next_clicked || right {
            self.tour_next(ctx);
        } else if back_clicked || left {
            self.tour_prev(ctx);
        }
    }
}

/// Place the tour card beside the highlight, trying right, left, below and
/// above in turn and keeping the whole card inside the window. With no
/// highlight (welcome step or a missing anchor) it centers on the screen.
fn place_tour_card(hole: Option<Rect>, card: Vec2, screen: Rect) -> Pos2 {
    let bounds = screen.shrink(14.0);
    let clamp_pos = |pos: Pos2| -> Pos2 {
        pos2(
            pos.x.clamp(bounds.left(), (bounds.right() - card.x).max(bounds.left())),
            pos.y.clamp(bounds.top(), (bounds.bottom() - card.y).max(bounds.top())),
        )
    };
    if let Some(h) = hole {
        let gap = 18.0;
        let centered_y = h.center().y - card.y * 0.5;
        let centered_x = h.center().x - card.x * 0.5;
        let candidates = [
            pos2(h.right() + gap, centered_y),
            pos2(h.left() - gap - card.x, centered_y),
            pos2(centered_x, h.bottom() + gap),
            pos2(centered_x, h.top() - gap - card.y),
        ];
        for candidate in candidates {
            let pos = clamp_pos(candidate);
            let rect = Rect::from_min_size(pos, card);
            if bounds.contains_rect(rect) {
                return pos;
            }
        }
    }
    clamp_pos(pos2(screen.center().x - card.x * 0.5, screen.center().y - card.y * 0.5))
}
