---
name: "Anque Video Converter"
description: "Safelight / Darkroom — a warm, instrument-grade desktop workspace for batch video conversion."
colors:
  darkroom-black: "#14100E"
  header-umber: "#1E1512"
  panel-umber: "#1B1613"
  queue-surface: "#1C1714"
  well-ink: "#110E0C"
  footer-soot: "#100D0B"
  raised-umber: "#261F1A"
  raised-hover: "#322821"
  pressed-umber: "#1F1916"
  hairline: "#2E2620"
  strong-line: "#46392F"
  cream-text: "#F4EBDC"
  muted-taupe: "#B6A897"
  faint-taupe: "#9F9284"
  disabled-taupe: "#928579"
  safelight-amber: "#FFAE5C"
  amber-hover: "#FFC07D"
  amber-pressed: "#EA9845"
  amber-ink: "#221304"
  amber-readout: "#FFBC73"
  amber-tint: "#35261A"
  amber-tint-hi: "#46311F"
  amber-border: "#A3692F"
  label-rust-top: "#3A1E14"
  label-rust-bottom: "#28150F"
  label-rust-border: "#5A2D1D"
  label-cream: "#FFC27E"
  label-dim: "#E6C3A0"
  developer-green: "#93D9AB"
  green-tint: "#1A2B22"
  green-border: "#325A45"
  coral-danger: "#FF8E7E"
  coral-tint: "#351B17"
  coral-border: "#7C3B31"
  scroll-thumb: "#3A3029"
  row-hover: "#211B17"
  row-selected: "#2A2019"
  tooltip-umber: "#2A221C"
  paper-bg: "#EDEAE3"
  header-paper: "#F7F3EC"
  panel-paper: "#F3EEE6"
  surface-paper: "#FBF9F4"
  well-paper: "#E9E3D9"
  footer-paper: "#E4DED3"
  raised-paper: "#FBF9F4"
  raised-hover-paper: "#F1EADF"
  pressed-paper: "#E5DDD0"
  line-paper: "#DAD1C3"
  strong-line-paper: "#BFB19F"
  ink: "#241B15"
  muted-ink: "#5D5146"
  faint-ink: "#695B4F"
  disabled-ink: "#716357"
  amber-day: "#EC9A44"
  amber-day-hover: "#F4A856"
  amber-day-pressed: "#D8873A"
  amber-day-ink: "#241404"
  amber-readout-day: "#914510"
  amber-tint-day: "#FBE7CE"
  amber-tint-hi-day: "#F7D9B4"
  amber-border-day: "#C97E35"
  label-rust-top-day: "#8A3A24"
  label-rust-bottom-day: "#6A2A1A"
  label-rust-border-day: "#9C4A30"
  label-cream-day: "#FFF0DC"
  label-dim-day: "#F2CDB0"
  developer-green-day: "#1E7650"
  green-tint-day: "#DDF0E3"
  green-border-day: "#93C9A9"
  coral-danger-day: "#AB2A20"
  coral-tint-day: "#F9E1DB"
  coral-border-day: "#DDA096"
  scroll-thumb-day: "#C9BDAD"
  row-hover-day: "#F4EEE4"
  row-selected-day: "#FCEEDC"
  tooltip-ink: "#2B2019"
---

# Design System: Anque Video Converter

## Overview

**Creative North Star: "Safelight / Darkroom"**

A batch conversion runs like developing film: the operator works in a dim lab, warm charcoal surfaces recede, a safelight marks the one live action, and a graduated ruler says how much work remains. The interface is an instrument, not a dashboard about an instrument. Density comes from the work itself, calm from leaving almost everything in quiet umber until it matters.

Dark is the primary theme. Light is the same laboratory in daylight: warm paper, dark ink, deeper oxide red, and amber darkened to burnt orange where it must carry text. It is never a neutral inversion. Avoid generic blue-gray productivity dashboards, neon accents, glassmorphism, decorative cinema themes, and stacks of bordered cards.

**Key Characteristics:**
- Warm umber dark ground and warm paper light ground, never cool slate or pure black/white.
- One bright action color, safelight amber; green and coral are reserved for outcomes and faults.
- Flat tonal layering with hairlines and recessed wells; shadows belong only to surfaces that float above the window.
- Humanist UI text, one display voice for the brand and template label, tabular numerals for live readouts, mono for machine facts.
- Hand-drawn vector controls and a code-generated film-cell mark; motion is smooth, finite, and quiet.

## Colors

`src/theme.rs` is the sole source of palette values; the color tokens in frontmatter are checked against it by `tests/docs_contract.rs`. Every painted color comes from the active `theme::Palette`, and any new semantic color must exist in both palettes.

- **Safelight amber** is light in the darkroom: the single primary transport action, current selection, focus, and live progress. It is never decoration.
- **Developer green** means finished and kept. **Coral danger** means failed, blocked, or destructive. Neither is used for selection or ordinary emphasis.
- **Oxidized label red** is the material accent reserved for the output-template label card.
- **Neutrals** are warm umber in dark mode and warm paper in light mode; recessed wells sit below raised controls. Ink hierarchy must keep even faint metadata and disabled explanations legible.

**The Safelight Rule.** Amber is light, not decoration. If everything glows amber, nothing is lit.

**The Two Signals Rule.** Green means kept; coral means wrong. Every signal pairs color with a word or shape, never color alone.

## Typography

- **Interface text:** Segoe UI for regular copy; Segoe UI Semibold only for page/section titles, item names, and key status headlines, with Microsoft YaHei UI or Yu Gothic UI bold faces for CJK according to the active language.
- **Display:** Bahnschrift variable at weight 620 is reserved for large static brand and template-label moments such as the wordmark and the selecting template card. It is not a paragraph or small-label face.
- **Readouts:** Segoe UI Bold supplies tabular figures for percentages, countdowns, and elapsed time so changing numbers do not jitter.
- **Machine voice:** Cascadia Mono (falling back to Consolas) for logs, paths inside logs, raw FFmpeg output, timecodes, and literal technical values.
- **Scale:** use the whole-number ladder in `theme::scale` and the line heights beside it; do not invent one-off fractional sizes. Chinese and Japanese stay readable at small sizes.
- **Rendering:** interface faces request full TrueType hinting on both axes; egui uses analytic grayscale coverage, never ClearType subpixel rendering. Windows' color emoji face is only a last-resort fallback for the template recommendation mark, never a control icon set.

**The Instrument Voice Rule.** Numbers and mono annotations speak only for the machine. Sentences and actions stay in the humanist UI face. Never set body copy in mono or decorate headings with tracked uppercase labels.

## Layout

The main window is a self-painted desktop workspace: a top bar, a task workspace, a right output-settings sidebar, and a bottom transport/status bar. The workspace keeps the draft/focus area above the bottom-anchored task queue; the queue grows upward as tasks are added and completes in place. The optional log is a separate native window, never a docked band. Bezel, footer, sidebar width, row pitches, and spacing are implementation constants; do not restate or fight them in prose.

The supported minimum is 1040 × 660 logical points. Startup centers a content area sized to about 75% of the primary display's area, clamped by that minimum; later launches remember a user's normal resize but never its screen position. At small sizes or large interface scales, sections scroll or use compact variants instead of overlapping, clipping controls, or crowding the primary action.

Spacing follows a restrained 4-based rhythm. Hit targets never rely on the text width alone. Controls that belong together line up on a common edge, and long localized labels elide or reflow without moving or hiding the status column.

**The One Console Rule.** Each state has one brightest primary action. It lives in the footer transport and changes role between Start, Pause, and Resume. Destructive Stop sits beside it in quieter coral styling. Everything else is tonal, secondary, ghost, or icon-only.

## Elevation & Depth

Depth is tonal, like trays set into a bench: the darkest recess hosts inputs, segmented tracks, logs, and progress grooves; base surfaces sit above them; raised controls and hover fills step up one warm value. A one-pixel hairline defines most edges. Cards, rows, and buttons do not cast shadows or glow; only menus, tooltips, dialogs, and other truly floating surfaces lift off the bench.

**The Trough Rule.** Inputs, tracks, logs, error boxes, and highlighted rows are recesses, not raised cards. If a rectangle needs emphasis, change its fill, tint, or hairline first.

## Shapes

The form language is rounded rectangles and circular instrument marks, not bubbled pills everywhere. Small marks, controls, fields, cards, dialogs, and troughs use the code's radius family; full capsules are reserved for compact status/update pills and the language selector's sliding thumb. Borders are thin hairlines, focus is a clear amber ring, and progress tracks are slim rounded grooves. The brand mark is a rounded amber film tile with a dark film gate, play triangle, and perforations; all interface icons are hand-drawn vectors with a consistent rounded stroke.

## Components

- **Transport:** one solid amber primary button for the current main action; while busy, a smaller coral-tinted Stop sits beside it. Labels stay regular-weight and localized. While stopping, the primary slot shows a disabled progress label rather than pretending a second action is available.
- **Task workspace:** Step 1 chooses the task type; Step 2 hosts the draft input tray and its actions; the task queue anchors to the bottom. Draft rows are compact, and sealed task cards show the task type, input name or first input plus extra count, parameter summary, and status. Clicking a card only focuses it; explicit edit (context menu or F2) edits a snapshot, and double-click opens that task's own frozen output folder.
- **Task states:** waiting is neutral with a hollow ring and a word; running uses amber readout and progress; paused turns the row neutral and static; success uses green check plus word; failure or partial failure uses coral warning plus word and exposes reason, suggestion, and raw detail in an expandable inline panel. Completed cards stay in place and are skipped by the next Start; failed details belong only to tasks that actually have failures.
- **Sidebar controls:** the oxidized-red label card is the output-template picker. Template labels are plain peer phrases such as `H.264 MP4`, with a colored thumbs-up only on recommended combinations and no audio codec/bitrate clutter. Segmented controls share one recessed track with an animated tonal thumb; disabled groups dim rather than disappear so users can see what the current task type does not use. An amber “next batch” indication appears when a change cannot affect the running batch.
- **Draft/focus affordances:** adding files is a static button with only hover/pressed feedback, never a breathing halo. Empty states can use the code-drawn film/developing plate where space allows and drop to compact actions when short. Notices appear inside the draft zone and never push the task queue.
- **Settings and dialogs:** settings live in a compact centered modal opened from the header. Close confirmation, update results, and settings use the same palette and stock egui window vocabulary as floating surfaces; buttons in dialog footers align right with a single amber confirm/retry action and quieter secondary actions.
- **Motion:** VSync drives continuous redraw only while something is genuinely live. Running sweeps are the only endless loop; finite transitions (selection thumbs, check fill, card reveal, error panel height, warning nudge) ease out and settle. Paused or idle surfaces stop requesting frames. Respect the difference between state feedback and decoration.

## Do's and Don'ts

### Do:

- **Do** take every color from the active `theme::Palette` and define new semantic colors in both dark and light.
- **Do** keep the footer primary as the single brightest action and make Stop quieter but immediately effective.
- **Do** pair every status color with a word and a shape or icon.
- **Do** keep tasks in one queue, complete them in place, and make editing or rerunning an explicit action.
- **Do** keep labels truthful to the latched snapshot: show the frozen output folder, template, and fast-copy path rather than whatever the draft currently says.
- **Do** measure localized text and reserve space for counters, badges, and status columns; elide names before numbers or controls.
- **Do** keep motion smooth and finite, stopping when nothing is live.
- **Do** use the code-drawn film mark and vector icons; keep color chosen deliberately for both themes and DPI scales.

### Don't:

- **Don't** use green for running or selected, amber for faults, or coral as a second primary accent.
- **Don't** add glass, neon, bevels, glow, decorative gradient accents, or shadows to ordinary cards, rows, and buttons.
- **Don't** stack dropdowns on dropdowns, hide controls with zero explanation, or reintroduce a separate completed-ledger section.
- **Don't** call an unfinished or paused task “Completed”, count failed/canceled work as progress, or enable actions that the current task state forbids.
- **Don't** let disabled, faint, or placeholder text fall below readable contrast; disabled color is for inactive controls, not hidden information.
- **Don't** invent FFmpeg behavior, overwrite originals, add uploads/accounts/telemetry, or describe hashing as code signing.
