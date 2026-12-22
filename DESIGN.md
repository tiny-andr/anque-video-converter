---
name: "Anque Video Converter"
description: "Safelight / Darkroom — a warm, instrument-grade desktop workspace for batch AV1 conversion."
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
typography:
  display:
    fontFamily: "Bahnschrift, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "28px"
    fontWeight: 620
    fontVariation: "'wght' 620, 'wdth' 100"
  wordmark:
    fontFamily: "Bahnschrift, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "21px"
    fontWeight: 620
    fontVariation: "'wght' 620, 'wdth' 100"
  button:
    fontFamily: "Segoe UI, Bahnschrift, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "15px"
    fontWeight: 400
  title:
    fontFamily: "Segoe UI, Bahnschrift, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "16px"
    fontWeight: 400
  semibold:
    fontFamily: "Segoe UI Semibold, Bahnschrift, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "13.5px"
    fontWeight: 600
  body:
    fontFamily: "Segoe UI, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "13.5px"
    fontWeight: 400
  caption:
    fontFamily: "Segoe UI, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "12px"
    fontWeight: 400
  micro:
    fontFamily: "Segoe UI, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "11.5px"
    fontWeight: 400
  mono:
    fontFamily: "Cascadia Mono, Consolas, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "10.5px"
    fontWeight: 400
  log:
    fontFamily: "Cascadia Mono, Consolas, Microsoft YaHei UI, Yu Gothic UI"
    fontSize: "11.5px"
    fontWeight: 400
rounded:
  xs: "6px"
  sm: "7px"
  md: "8px"
  control: "9px"
  badge: "10px"
  panel: "12px"
  capsule: "13px"
  list: "14px"
spacing:
  xxs: "4px"
  xs: "6px"
  sm: "8px"
  md: "12px"
  lg: "16px"
  xl: "24px"
  header-height: "62px"
  footer-height: "88px"
  sidebar-width: "344px"
  row-height: "46px"
  row-badge: "36px"
  row-status-width: "184px"
  completed-header-height: "28px"
  completed-empty-height: "40px"
components:
  button-primary:
    backgroundColor: "{colors.safelight-amber}"
    textColor: "{colors.amber-ink}"
    typography: "{typography.button}"
    rounded: "{rounded.panel}"
    width: "204px"
    height: "48px"
  button-primary-hover:
    backgroundColor: "{colors.amber-hover}"
    textColor: "{colors.amber-ink}"
    rounded: "{rounded.panel}"
  button-primary-pressed:
    backgroundColor: "{colors.amber-pressed}"
    textColor: "{colors.amber-ink}"
    rounded: "{rounded.panel}"
  button-tonal:
    backgroundColor: "{colors.amber-tint}"
    textColor: "{colors.amber-readout}"
    rounded: "{rounded.md}"
    height: "32px"
  button-secondary:
    backgroundColor: "{colors.raised-umber}"
    textColor: "{colors.cream-text}"
    rounded: "{rounded.md}"
    height: "32px"
  button-ghost:
    backgroundColor: "transparent"
    textColor: "{colors.muted-taupe}"
    rounded: "{rounded.md}"
    height: "32px"
  button-danger:
    backgroundColor: "{colors.coral-tint}"
    textColor: "{colors.coral-danger}"
    typography: "{typography.button}"
    rounded: "{rounded.panel}"
    width: "204px"
    height: "48px"
  target-format-card:
    backgroundColor: "{colors.label-rust-top}"
    textColor: "{colors.label-cream}"
    rounded: "{rounded.panel}"
    height: "68px"
    padding: "16px"
  progress-ruler:
    backgroundColor: "{colors.well-ink}"
    textColor: "{colors.amber-readout}"
    rounded: "{rounded.sm}"
    height: "9px"
  status-chip-success:
    backgroundColor: "transparent"
    textColor: "{colors.developer-green}"
    rounded: "{rounded.sm}"
    height: "26px"
  status-chip-error:
    backgroundColor: "transparent"
    textColor: "{colors.coral-danger}"
    rounded: "{rounded.sm}"
    height: "26px"
  version-chip:
    backgroundColor: "{colors.raised-umber}"
    textColor: "{colors.muted-taupe}"
    typography: "{typography.mono}"
    rounded: "{rounded.xs}"
    height: "22px"
  update-pill:
    backgroundColor: "{colors.amber-tint}"
    textColor: "{colors.amber-readout}"
    rounded: "{rounded.capsule}"
    height: "26px"
---

# Design System: Anque Video Converter

## Overview

**Creative North Star: "Safelight / Darkroom"**

A batch encode behaves like developing film. The operator works at night in a dim lab: the bench is warm charcoal, the safelight is amber, each frame enters the bath in order, and a graduated timer on the apron says how long the batch still needs. The interface is the instrument, not a dashboard about the instrument. Its density comes from the work — file names, destinations, encoder states, numbers — and its calm comes from letting almost everything sit in quiet umber until it matters.

The world is expressed through warm, low-chroma materials rather than decoration: toasted umber surfaces raised a few values above a near-black ground; an oxidized red film-canister label reserved for the output format; amber light for the one primary action, the current selection, and live work; developing green only for files that were successfully kept; coral only for faults. Bahnschrift's slightly condensed technical letterforms handle the wordmark, percentages, and timer readouts, while Segoe UI and the reader's CJK face carry sentences and Cascadia Mono carries encoder knobs, tick labels, and the log.

It refuses the generic dark productivity dashboard (neutral blue-gray panels, neon gradients, glass cards, card walls), the overly decorative cinema theme, and the dense form-stack of the tkinter predecessor. The light theme is not an inversion: it is the same laboratory under warm daylight, with paper surfaces, dark ink, deeper oxide red, and amber that darkens to burnt orange for legible text.

**Key Characteristics:**
- Warm umber dark ground and warm paper light ground, never cool slate or pure black/white.
- One bright action color (safelight amber); green and coral are reserved for outcomes and faults.
- Flat tonal layering with hairlines and recessed wells; shadows belong only to floating menus/dialogs.
- Technical display numerals over humanist UI text and a narrow mono voice for precise machine facts.
- A hand-drawn film-cell mark, a film-strip empty-state plate, and a graduated darkroom ruler as the signature instruments.
- A small monospaced version stamp beside the wordmark; upgrades appear as a tonal amber capsule that never competes with the single solid primary action.

## Colors

The palette is a restrained warm neutral family with three signal colors and one material accent (the red label). Every color lives in `theme::Palette`; dark is the primary theme and light is a complete second palette with its own values, not a tint.

### Primary — Safelight Amber
- **Safelight amber** (`#FFAE5C`, light `#EC9A44`): the primary transport button fill, active progress fill, selected radio dot/ring, focus ring, and live accents. Hover lightens to `#FFC07D` (`#F4A856`), pressed deepens to `#EA9845` (`#D8873A`).
- **Amber ink** (`#221304`, light `#241404`): text and icons sitting on solid amber — the bottom transport button and the single confirm/retry action inside an update result dialog.
- **Amber readout** (`#FFBC73`, light `#914510`): amber-family text on tinted or dark wells — selected labels, running percentages, ETA digits, accent log lines. In light mode it is deliberately dark enough to read on pale tint.
- **Amber tint / amber tint hi / amber border** (`#35261A` / `#46311F` / `#A3692F`; light `#FBE7CE` / `#F7D9B4` / `#C97E35`): selected rows, active segments, tonal button and focus-adjacent surfaces.

### Material Accent — Oxidized Label Red
- **Label rust top → bottom** (`#3A1E14` → `#28150F`; light `#8A3A24` → `#6A2A1A`): a subtle vertical warm gradient on the target-format card only, like a printed film label. A 1 px cream highlight at 18–22% opacity catches its top lip.
- **Label cream / label dim** (`#FFC27E` / `#E6C3A0`; light `#FFF0DC` / `#F2CDB0`): the large plain `H.264 MP4` designation on that card (cream) and its small “Output template” affordance with chevron (dim). The colored thumbs-up is supplied by the Windows emoji face, not tinted from this palette. Label border: `#5A2D1D` (light `#9C4A30`).

### Status
- **Developer green** (`#93D9AB`, light `#1E7650`) on **green tint** (`#1A2B22`, light `#DDF0E3`) with border `#325A45` (`#93C9A9`): finished rows, check marks and completion copy. Green is never used for running work or selection.
- **Coral danger** (`#FF8E7E`, light `#AB2A20`) on **coral tint** (`#351B17`, light `#F9E1DB`) with border `#7C3B31` (`#DDA096`): failed rows, inline ffmpeg error box, error banner title, destructive Stop button text/outline. Stop fills with coral tint and a coral border, not solid alarm red, so the amber Start remains the brightest object in the footer.

### Neutral — Warm Umber / Warm Paper
- **Dark:** window `darkroom-black #14100E`; top bar `header-umber #1E1512`; sidebar `panel-umber #1B1613`; queue surface `#1C1714`; recessed wells (inputs, segmented tracks, log paper, ruler track) `well-ink #110E0C`; footer `footer-soot #100D0B`. Raised controls `raised-umber #261F1A`, hover `#322821`, pressed `#1F1916`, hairlines `#2E2620`, strong lines `#46392F`, row hover `#211B17`, selected `#2A2019`, scrollbar `#3A3029`, tooltips `#2A221C`.
- **Light:** window `paper-bg #EDEAE3`; top bar `#F7F3EC`; sidebar `#F3EEE6`; queue surface `#FBF9F4`; wells `#E9E3D9`; footer `#E4DED3`; raised `#FBF9F4`, hover `#F1EADF`, pressed `#E5DDD0`; lines `#DAD1C3` / `#BFB19F`; row hover `#F4EEE4`, selected `#FCEEDC`; scrollbar `#C9BDAD`; tooltips `#2B2019` with light text.
- **Ink on those neutrals (dark):** primary `cream-text #F4EBDC`, secondary `muted-taupe #B6A897`, tertiary `faint-taupe #9F9284`, disabled `#928579`.
- **Ink on those neutrals (light):** primary `#241B15`, secondary `muted-ink #5D5146`, tertiary `faint-ink #695B4F`, disabled `#716357`. Faint and disabled were darkened from their first drafts so that small tertiary metadata, dim log lines, placeholders, and “unavailable” labels also clear 4.5:1 on the darkest light wells and footer.

### Measured contrast (WCAG relative luminance)
- **Dark:** body text on ground 16.0:1; muted on panel 7.72:1; faint on raised control 5.35:1 (on the well 6.34:1); disabled on raised control 4.53:1. Amber button ink on amber 9.86:1; amber readout on amber tint 8.79:1. Label cream on rust top 9.65:1, label dim on rust top 9.22:1. Green on its tint 9.03:1 and on queue surface 10.79:1. Coral on its tint 7.14:1 and on queue surface 7.97:1.
- **Light:** body text on ground 14.07:1; muted on panel 6.66:1; faint on footer 4.89:1 (on the well 5.13:1); disabled on the well 4.54:1 and on panel 5.02:1. Amber button ink on amber 7.88:1; amber readout on amber tint 5.69:1. Label cream on rust top 6.92:1, label dim on rust top 5.21:1. Green on its tint 4.69:1 and on surface 5.30:1. Coral on its tint 5.45:1 and on surface 6.47:1.

**The Safelight Rule.** Amber is light, not decoration. It marks the single primary action, the current selection, the focus ring, and work in progress. If everything glows amber, nothing is lit.

**The Two Signals Rule.** Green means kept; coral means wrong. Running is always amber, never green; Stop is coral-tinted rather than solid red; a waiting row has no signal color at all. Each signal is paired with a word or icon (✓ Completed / 已完成, ⚠ Failed / 失败, a hollow neutral ring + Pending / 待转换), never color alone.

**The Two Lists Rule.** A task lives in exactly one trough. The pending queue holds only waiting (`待转换 / Pending / 変換待ち`, hollow ring, neutral) and running (amber percentage + track) work. The moment a worker reports an outcome, the row leaves the pending queue for the completed list: green ✓ Completed for a kept output, coral ⚠ Failed for a failed attempt, with the error detail still expandable in place. Completed rows are history, never queue entries: pressing Start again submits only the pending queue. Only a failed row explicitly returned with Retry goes back to pending; clearing one list never touches the other, and adding new files never requires clearing finished history.

## Typography

**Display / Wordmark:** Bahnschrift (Windows variable font) pinned to weight 620, width 100, with the language's bold CJK face behind it. Its slightly narrowed technical stance gives `AV1` in the label card, the amber percentages, the 28 px timer/ETA readouts and the 21 px wordmark the character of lab equipment lettering.

**Interface text:** Segoe UI for regular copy, queue file names, the queue title and the primary transport label, and Segoe UI Semibold for compact titles, toolbar button labels and status chips; Bahnschrift 540 sits as a Latin fallback. CJK glyphs fall through to Microsoft YaHei UI or Yu Gothic UI — bold faces for semibold roles, regular for body — ordered by the active interface language so Japanese kanji use Japanese forms. No web fonts are loaded.

**Rasterisation:** egui paints glyphs with analytic greyscale coverage, not ClearType. All interface faces therefore request full TrueType hinting on both axes with ClearType symmetric rendering disabled (`HintingTarget::Smooth { light: false, symmetric_rendering: false, preserve_linear_metrics: false }`). Segoe UI and YaHei otherwise widen horizontal stems for symmetric supersampling, which reads as lumpy, burred strokes at 100% DPI; leaving hinting off entirely makes small CJK labels blurry instead.

**Machine voice:** Cascadia Mono (falling back to Consolas) at 10.5–11.5 px for encoder knob summaries, target size, ruler numerals, version, paths inside the log and raw ffmpeg errors. It is a precise instrument annotation, not a decorative eyebrow.

### Hierarchy
- **Display** (Bahnschrift 620, 28 px): `AV1` in the target card and the elapsed/time-left readout. The readout uses amber readout; label-card text uses label cream.
- **Wordmark** (Bahnschrift 620, 21 px): product title in the top bar; `AV1` is amber readout, the rest cream/ink.
- **Readout numerals** (Bahnschrift 620, 15.5–17 px): per-row running percentage at 15.5 px; concurrency value uses 14 px display face.
- **Title** (13.5–18 px): “Output settings” at 15.5 px semibold and the large empty-state heading at 18 px semibold; the pending-queue title “Pending queue” is 16 px regular, so it sits calmly above the dense toolbar beside it; the completed section bar is 13.5 px semibold so it reads one step quieter than the active queue.
- **Semibold** (600, 12–13.5 px): completed section bar, processing and completion titles 13.5 px, status chips 12 px, toolbar buttons 12–13 px, compact in-card buttons 12–13.5 px.
- **Regular emphasis** (400, 15–16 px): the 16 px queue title and the 15 px Start Conversion / Stop label rely on size, placement and (for Start) the amber fill rather than weight. The same regular transport weight is kept in every state so the button does not jump when a batch starts or stops.
- **Body** (regular, 13.5 px; most descriptive lines 12–12.5 px): empty-state copy, banners, descriptions, path field 12.5 px. The slim empty-queue heading is 15.5 px semibold above 12.5 px body copy; completed-list placeholder is 12 px faint.
- **Compact row text:** file names are regular-weight Segoe UI 13 px in primary ink — never bold, in either trough, so long lists stay calm and the state chips keep the emphasis; the secondary line (source path in pending, destination in completed) is 11.5 px regular, status words and ETA are 11.5 / 11 px. The extension badge uses Bahnschrift 9.5 px for four-character extensions and 10.5 px otherwise. Two stacked lists need this density to keep a dozen tasks visible at the default window size.
- **Micro / caption** (regular or semibold, 10–11.5 px): target-card subtitle, tooltips, naming note, status labels. Chinese and Japanese never drop below 10.5 px except mono tick numerals.
- **Mono** (10.5 px): knob summaries such as `Global Q 28 · Preset 7`; **Log mono** (12 px): selectable entries in the separate log window.

**The Instrument Voice Rule.** Bahnschrift numerals and mono annotations speak only for the machine: measurements, encoder knobs, ticks, raw logs. Sentences and actions stay in the humanist UI face. Never set body copy in mono or decorate headings with tracked uppercase labels.

## Layout

A self-painted main window, default inner size **1220 × 920**, minimum **1040 × 660** logical pixels, centered on launch and clamped to the monitor's logical work area, designed for 100–200% DPI. The taller default keeps every sidebar block visible now that File name joined Output settings; short/high-DPI work areas fall back to the sidebar's vertical scroll. The optional conversion log is a separate native window, never a band or drawer inside the main one (see **Floating log window** below). The main window has three horizontal bands: top bar **62 px**, bottom console **88 px**, and the flexible body between them. The body is split into a flexible queue area and a fixed **344 px** output-settings sidebar on the right; at very narrow widths the sidebar may shrink only to 42% of the body, never below 300 px. The queue column therefore has the full body height whether or not the log is open.

- **Top bar:** 24 px side padding, 34 px film mark, 13 px gap, wordmark and tagline. Immediately right of the wordmark sits a 22 px-high monospaced version chip (`v1.0.3`, 13 px gap, 9 px horizontal padding, raised fill, hairline border, 6 px radius). Only when the static feed offers a newer release, or one is being installed, a 26 px-high tonal amber capsule follows the chip with an 8 px gap; it never pushes or overlaps the right cluster even at the 1040 px minimum width. Right cluster anchors to the same 24 px edge: theme toggle (34 px), three-cell language pill (112 × 32 px with 3 px inset), Show log button (32 px high; tonal amber when the floating window is open, neutral raised when closed). Clicking Show log opens the separate window; clicking again raises/focuses the existing one instead of duplicating or hiding it. Nothing floats or overlaps in the main window.
- **Queue column chrome:** compact toolbar starts at 12 px top offset with title and live pending stats; rows begin 34 px below it. When pending files exist, the right-aligned toolbar holds Add files (tonal), Add folder and Load list (secondary), Clear Queue (ghost). If any pending row is selected, that toolbar is replaced by “N selected · Remove selected · Clear selection”; Add Folder and Load list keep their own labels, while Clear Queue becomes a 36 px icon-only trash button with tooltip when the column is narrower than 790 px. Optional notice banner sits directly below the header and pushes both troughs down. The column ends 12 px above the footer.
- **Pending trough:** a 14 px-radius surface trough holding only waiting/running rows. Rows are full-width and selectable, **46 px pitch** with zero inter-row spacing (the global 6 px item spacing must not leak into list pitch), a 36 px extension badge, two text lines and a 184 px status column. A waiting row is neutral; a running row carries the amber readout and track. Pending rows never carry error detail and never grow vertically. The empty state is the dashed-accent drop target described below.
- **Completed section:** a slim 28 px section bar sits 8 px under the pending trough: semibold 13.5 px title “Completed”, faint 12 px stats (“n items” or “n items · f failed”), and a compact 26 px-high ghost Clear completed button with trash icon at right when nonempty. Below it sits a second 14 px-radius surface trough of history rows, newest first. While empty it collapses to a 40 px strip with the centered faint hint “Finished tasks appear here”. When nonempty it shows exactly its rows when they fit (46 px pitch plus 4 px trough inset and 6 px tail) and scrolls with its own ScrollArea when capped. Completed rows grow only when a failure is expanded to show its error box.
- **Adaptive split of the two troughs:** `split_troughs` gives the pending queue the height its rows need first. Leftover height stays with the pending trough. An empty pending queue shrinks its call to action to a slim strip (minimum about 128 px) once history needs the space, so finished rows can take nearly the whole column. When both lists overflow, history keeps at least 30% of the shared room (and at least two rows when the room allows), pending keeps the larger active share, and each scrolls independently. No space is wasted on an empty half and neither list is starved by a full one.
- **Measured density:** the layout regression fixture is 1220 × 820 high (the original default; current default height is 920, which only adds room). At that fixture with no history (the log is a separate window and never changes these measurements), the pending trough shows 11 full rows plus part of a twelfth (the completed placeholder is still present). With 8 pending rows (2 running) and 4 completed rows in the same window, all 12 tasks are fully visible at once. Once all 12 finish, the slim CTA leaves room for 9 full completed rows plus part of the tenth. At the minimum 1040 × 660, 12 pending rows show 8 full rows with the placeholder present; a mid-batch mix shows 6 full pending rows plus most of a seventh, and 2 completed rows beneath.
- **Floating log window:** optional, separate native top-level window created on demand from Show log (default inner **920 × 560**, minimum **560 × 340**, resizable, movable, normal taskbar/focus behavior). It is not docked, overlaid, or modal; opening/closing it never shrinks, covers, or reflows the main window's troughs. Full spec under **Floating log window** below.
- **Sidebar:** 14 px top padding, 22 px side padding, 8 px bottom. Vertical rhythm from top: title row, 68 px output-template label card, encoder block (a 26 px header band with the Re-detect button at its right end, 8 px gap, then 26 px rows for the current video codec only: H.264 four, H.265 four, AV1 five, VP9 one, ProRes one), quality block (32 px three-tier control for lossy codecs, or a 61 px two-row profile grid for ProRes, followed by its 12 px explanatory line), resolution block and **file name block** (neither has a helper caption in normal modes; only the same-folder filename warning still adds a line), parallel stepper, destination block with 34 px field, validation line when needed, buttons and naming note. The template picker is a floating popup, so opening it never changes sidebar height. At normal height it fits without scrolling; when the content is taller than the panel, a floating scrollbar appears and a 16 px right gutter is reserved so no status text is covered.
- **Footer:** 24 px side padding. Left: 204 × 48 px primary transport. Middle from x≈252 to right readout: title line at top+23 px, graded ruler track at top+41 px, tick labels below. Right: optional readout column 178 px wide separated by a hairline, with a quiet ghost output-folder icon at the far right. Idle state replaces the ruler with a status line and destination path.
- **Empty queue:** centered dashed round border with a custom film-strip-in-developing-tray illustration, heading, one-line explanation, an amber filled Add files CTA flanked by secondary Add folder and ghost Load list, and a mono extension list. When the pending trough is shorter than 248 px — a small main window, or a long completed history below — it switches to the slim variant: 15.5 px semibold heading, 12.5 px muted one-liner, and three compact 34 px-high buttons, no illustration or format list. The slim variant keeps all three actions reachable at every supported size.

Spacing rhythm uses **4 / 6 / 8 / 12 / 16 / 24 px**. Controls in the sidebar align to an inner width of 300 px (286 px while a scrollbar gutter is reserved). Hit targets never rely on text width alone: segmented cells span at least their visual cell, stepper halves are 34 px wide, icon-only buttons are at least 32–36 px.

**The One Console Rule.** There is exactly one bright primary button per state, always bottom-left: amber **Start Conversion** when idle with files, amber **Pause** while running, amber **Resume** when paused, muted disabled when there is nothing to start or while a requested Stop is settling. Pause takes effect synchronously, so there is no intermediate Pausing button state. While running or paused a smaller coral-tinted danger **Stop** sits immediately to its right (124 × 48 px, 8 px gap, same radius); Stop is never brighter than the safelight amber action. All other actions are tonal, secondary, ghost, or icon-only.

## Elevation & Depth

Depth is mostly tonal, like trays set into a bench. The darkest recess (`well-ink` / `well-paper`) hosts inputs, segmented-control tracks, the log sheet, the ruler groove and the empty-state plate shadow; base surfaces sit above it; raised button faces and hover fills step up one more warm value. A 1 px hairline border defines almost every edge. The queue column is exactly two stacked rounded surface troughs — pending work above, completed history below its slim section bar. Nothing else shares that column. The log lives in its own native window whose content area is recessed well paper. The old single “one big queue list” trough is gone: finished rows are never left sitting in the pending trough under a green chip.

Only floating stock egui surfaces cast real shadows, so menus, tooltips and the close-confirmation window lift off the bench:
- **Window shadow:** offset `0 10px`, blur `28px`, spread `0`, color black at ~43% opacity; radius 12 px.
- **Popup/menu shadow:** offset `0 6px`, blur `18px`, spread `0`, color black at ~35% opacity; menu radius 8 px.
- **Tooltips:** warm `tooltip-umber #2A221C` (light `#2B2019`) rounded panels after a 0.35 s delay; no shadow vocabulary on cards, buttons, rows or banners.

Material gradients are few and meaningful: the oxide-red label card darkens slightly top to bottom with a fine lit upper lip; the app mark has a pressed-amber foot below y=58%; the selected row tint is flat. The log window uses flat well paper with a hairline under its toolbar, no edge fades. Nothing is glass, blurred, bevelled or embossed.

**The Trough Rule.** Inputs, tracks, logs, error boxes and highlighted rows are recesses, not raised cards. If a rectangle needs emphasis, change its fill/tint and hairline first; reserve shadows for things that literally float above the window.

## Shapes

- **Radii:** 6 px small marks/menu corners; 7 px compact 24 px-high status chips, active segment cells, 26 px-high section-bar button and inline error boxes; 8 px secondary buttons, backend rows and right-click menu; 9 px top-bar controls, steppers, path field, segmented tracks and the 36 px compact extension badges; 10 px notice banners; 12 px primary transport button, target-format card and confirmation window; 14 px outer queue/completed troughs. Buttons, panels and the language switcher never use full capsules — the switcher is a 9 px rounded rectangle. The one deliberate capsule is the 26 px-high upgrade/progress pill (13 px radius, half its height), so it reads as a tonal status stamp rather than a second primary button. The logo tile is a squircle-like rounded square at 26% radius.
- **Hairlines:** 1 px inside strokes on most bordered components; focus uses a 1.5 px amber ring expanded 2 px outside buttons or inside cells; running progress track is 4 px tall with radius 2 px.
- **Film-cell mark (`assets/app.ico`, runtime `make_icon`, `icons::logo`):** amber rounded tile with a darker lower foot, a centered dark film gate occupying 40% of the width, a right-pointing amber play triangle with its flat edge on the left, and two columns of three rounded perforations. The icon file is supersampled to 16/24/32/48/64/128/256 px; the runtime window icon is 64 px with premultiplied-alpha box filtering.
- **Icons (`src/icons.rs`):** all hand-drawn vectors on a 0–1 unit square with rounded 1.4–1.9 px strokes: plus, folder, list, trash, close, play, stop, copy, arrow, chevrons, lock, clock, alert, check, minus, sun, moon, output folder and the clockwise open-ring refresh arrow. Interface icons use no icon font or emoji. The single exception is deliberate user-facing copy: the colored 👍 recommendation mark in template labels, rendered from the system's Segoe UI Emoji (`seguiemj.ttf`) as the last fallback in each font family. It is never used as a replacement for a drawn control icon.
- **Empty-state plate (`icons::drop_plate`):** a three-frame film strip sagging toward an open developing tray with a liquid line and a small amber safelight lamp whose glow breathes slowly; drawn with the same stroke language as icons.
- **Signature ruler:** a 9 px high full-rounded track (`well` fill, hairline outline); fill is flat from left to cursor. Below it are **41 ticks** — every fourth is a 6 px major tick, the rest 3 px minors — and mono 9.5 px labels at `0, 25, 50, 75, 100`. A paper-colored (primary text color) 1.6 px vertical cursor with a 2.2 px dot at its top rides the fill edge, extending 4 px above and 8 px below the track.

## Components

### Buttons
One custom-painted family with centered icon (15 px) + 7 px gap + label, rounded rectangles, hover cursor, focus ring and Enter/Space activation. Disabled state uses raised fill, hairline, disabled text, no pointer cursor.
- **Primary** — amber fill, amber ink text, no stroke; radius 12 px on the 204 × 48 px transport button. Its 15 px label is regular weight; the fill and size carry the emphasis. Hover `amber-hover`, pressed `amber-pressed`. Icon is a right-pointing play triangle. The empty pending trough also uses this amber filled Primary paint for its Add files call to action: 40 px high in the full/compact illustration, 34 px high in the slim strip.
- **Tonal** — amber tint fill, amber-readout text, amber-border stroke that becomes solid amber on hover, hover fill `amber-tint-hi`. Used only for the toolbar Add files button.
- **Secondary** — raised fill, primary text, hairline border; hover `raised_hover` + `line_strong`; pressed `pressed`. Used for Add folder, Load list, Remove selected, Choose…, and the compact 26 px **Re-detect** button in the Acceleration heading (same paint at radius 8, semibold 11.5 px label, 15 px hand-drawn refresh glyph with a 7 px gap, 9 px side padding).
- **Ghost** — transparent idle, muted text; hover raised fill and primary text; pressed deeper. Used for Clear Queue, Clear completed (26 px high in its section bar), Clear selection, Default, Load list in the empty state, Copy/Clear log, the theme toggle, and the footer output-folder icon.
- **Danger** — coral tint fill, coral text, coral-border stroke; hover mixes 12% coral into tint and shows solid coral outline. Used for the adjacent 124 × 48 px Stop control while running or paused, and for the disabled 204 × 48 px “Stopping…” transport state. Its 15 px label stays regular weight like Start/Pause/Resume. Pause/Resume use the solid amber Primary paint with the hand-drawn pause glyph or existing play triangle. While stopping, the primary slot is a disabled muted “Stopping…” button.

### Version chip and upgrade pill

The title bar doubles as the release instrument. A quiet 22 px-high version chip sits 13 px after the wordmark, vertically centred on the wordmark row: Cascadia Mono / Consolas 11.5 px in muted ink on `raised` (dark `#261F1A`, light `#FBF9F4`) with a hairline border and 6 px radius. It is hoverable, not clickable, and its tooltip states “Current version: v1.0.3” plus the feed state (checking / up to date / couldn’t check / update size and action). The sidebar repeats the same version in 10 px mono faint at the right of its heading; both strings read `Cargo.toml` at compile time.

When a newer SemVer release is available, an upgrade pill appears 8 px to the right: 26 px high, full capsule (13 px radius), `accent_tint` fill, `accent_border` hairline, `accent_text` semibold 11.5 px label, and a 14 px hand-drawn icon of an arrow rising from a tray with 10 px side padding and 6 px icon/text gap. Labels are action-bearing and localized: “新版本 v1.0.4 · 点击升级”, “Update v1.0.4 available”, “新バージョン v1.0.4 に更新可能”. Hover raises fill to `accent_tint_hi` and border to solid amber; pressed returns to tint; focus adds the standard 1.5 px amber outer ring; Enter/Space activate it. It is intentionally **tonal**, so the solid amber bottom-left transport button remains the only bright primary action.

While installing, the same capsule becomes a read-only progress readout (`Sense::hover`, no hand cursor): “Downloading update 37%”, “正在下载更新 37%”, “更新をダウンロード中 37%”. A 1.8 px amber hairline grows along its bottom inset from the left to echo the footer ruler on a miniature scale. Then come “Installing update…”, “Restarting new version…” and their translations. Percentage is always written, never conveyed by colour or the line alone. The badge is absent when up to date or offline; a failed check never adds chrome to the workspace. Clicking upgrade while a batch runs produces an info notice, never an interruption.

### Output-template label card (target format picker)
A 68 px high oxidized-red rounded rectangle at the top of the sidebar, the only large warm-colored field in the app. It was informational in 1.0.4; in the multi-format branch **the whole card is the single output-template picker** (click, or focus with Tab and press Enter/Space; focus ring is safelight amber; pointer cursor and amber hover outline). Top-right micro label “Output template / 输出模板 / 出力テンプレート” is followed by a hand-drawn chevron (down closed, up open). The chevron is a fixed 11 px box anchored 16 px inside the card's right edge, with the micro label set 5 px to its left: both sit wholly inside the label with the same side bearing as the title and summary, and longer translations grow leftward instead of pushing the glyph over the border. The main line is one plain, friendly phrase in Bahnschrift 26 px label cream, vertically centered lower in the card: codec and container separated by a space, `H.264 MP4`, `H.265 MP4`, `AV1 WebM`, `VP9 MKV`, `ProRes MOV`. Both names share equal size, weight and colour. There is **no connector arrow** between codec and container: an arrow would imply converting the codec into the container, which is not what a template does; the two names are peers describing one output. Recommended pairings append a colored 👍 after the container in the same text flow (`H.264 MP4 👍`). There is no subtitle and no audio readout: audio codec and bitrate are fixed by the built-in template and are not user-editable, so the UI does not present them as settings or repeat them here. During a batch whose latched template differs, the top-right shows the amber “Next batch” badge instead of the micro label. The oxide-red material, gradient, lit upper lip and border are unchanged from 1.0.4.

**No remembered template tag.** The template is session-only: nothing about the chosen output setting is persisted, so every launch opens on the default H.264 MP4 👍 with no “Last used / 上次选用 / 前回使用” stamp. Changing the template only affects the current session’s task draft/snapshots; closing the app discards it. Only long-lived preferences survive a restart: output folder, concurrency, language and theme. Task kind, output content, audio format, remux switch, loudness, encoder, quality, ProRes profile, resolution and filename mode also open at their product defaults each launch.

**Template menu.** Clicking the card opens a floating warm `raised` popup, 6 px below the card, same width, radius 8, hairline `line_strong`, stock `popup_shadow` (floating menu shadow is allowed). Inside, hierarchy is spatial as well as typographic: 24 px group headings sit at the popup's 12 px inner text margin, and each 32 px option row is a pill inset 12 px from both sides beneath its heading. There is a 6 px gap between groups and each heading occupies a 24 px-tall band above its first option, so every heading has more air above than below and stays bound to its own choices. Headings are Bahnschrift/Segoe semibold 11 px in `muted`, with the current template's heading in `accent_text`. Option labels start at the pill's left edge + 26 px — 26 px farther in than a heading — with the leading slot reserved for the selected tick. Each row is only a plain codec + container phrase (`H.264 MP4`), with no connector arrow and no right-aligned audio tag. Recommended templates put a colored 👍 after the container (`H.264 MP4 👍`), in normal text flow after one space. Fixed order and contents:

| Group heading | Rows (plain label, then 👍 only where recommended) |
| --- | --- |
| H.264 / AVC | H.264 MP4 👍; H.264 MKV |
| H.265 / HEVC | H.265 MP4 👍; H.265 MKV |
| AV1 | AV1 MP4 👍; AV1 MKV; AV1 WebM |
| VP9 | VP9 WebM; VP9 MKV 👍 |
| Apple ProRes | ProRes MOV |

Exactly four built-in pairings carry the recommendation metadata (`OutputTemplate.recommended`): H.264 MP4, H.265 MP4, AV1 MP4 and VP9 MKV. The same emoji appears on the red card when one of those is selected and is absent for every other template. It means “recommended”, not “best quality”; the colored glyph comes from Windows Segoe UI Emoji as a last-resort fallback in each egui font family. Audio codec, bitrate and PCM depth are not shown in the card or menu: they are fixed by the template and cannot be changed, so showing them would only invite the user to look for a control that does not exist. Current template row: amber tint, amber-border hairline, an `accent_text` 1.8 px drawn tick centered in the leading slot, and amber-readout semibold label; the emoji keeps its own color. The single hover/keyboard highlight on any other row is deliberately neutral — `raised_hover` fill, `line_strong` hairline, primary text — so it can never be mistaken for a second selection; the current row keeps its amber tint and tick while another row is lit. Unselected rows are plain primary ink with no secondary metadata. Arrow Down/Up move the highlight with wrap-around, Enter/Space chooses, Escape or Tab closes without change, a press outside (except the card itself, which toggles) closes. A moving pointer hands the highlight to the row under the cursor; a pointer merely parked over a row does not reclaim it, so arrow keys keep stepping. There is no VVC/H.266 entry and no scrollbar: five headings, four 6 px group gaps and ten rows make the 476 px popup fit at the minimum window height. The menu is rendered above the sidebar (foreground layer) and never reflows it.

### Encoder list
The list is scoped to the chosen template's video codec, in fixed preference order, 26 px rows with a 14 px radio mark at left, encoder name at 13 px and a right-aligned status word at 11.5 px: H.264 → NVIDIA GPU (NVENC) `h264_nvenc`, AMD GPU (AMF) `h264_amf`, Intel iGPU (QSV) `h264_qsv`, CPU (libx264); H.265 → NVENC `hevc_nvenc`, AMF `hevc_amf`, QSV `hevc_qsv`, CPU (libx265); AV1 → the original five NVENC / AMF / QSV / SVT-AV1 (libsvtav1) / libaom rows; VP9 → CPU (libvpx-vp9); Apple ProRes → CPU (prores_ks). Only the H.264 software row carries an inline pace hint: `low speed`, set 8 px after `CPU (libx264)` in quiet 11 px faint ink (disabled ink only if the row is unavailable). It is a property of that backend, not a status; readiness stays right-aligned, the label remains selectable as before, and no other encoder row gets the note. Hardware rows come first; real trial-run probing decides each row, unavailable rows use disabled ink and hollow hairline ring with “Unavailable”, during probing rows breathe with a softly pulsing ring and “Checking…”. The heading right shows the animated amber “Checking encoders…” while the selected codec is being probed; a pass in flight replaces the Re-detect button with that status, because the action is already running and cannot repeat. Selected and available: amber tint fill, amber-border hairline, semibold primary label, amber out double-ring with 3.6 px dot, “Ready” in amber readout. Available unselected: normal text, neutral ring (`line_strong`, brighter on hover), faint “Ready”; hover raises fill. During a batch the heading shows amber **Next batch** when the highlighted backend differs from the running one; with the button present that badge sits 10 px to its left on the same centre line. Tooltips explain availability. Rows are keyboard-focusable. Codec probing is lazy per family: the startup/current template's codec is probed at launch, others on first selection and then cached; background results never hijack another codec's selection. Same-codec container changes keep the backend; changing codec auto-selects the first available backend of the new family.

**Re-detect.** When the current codec is not probing, the heading right holds a Secondary **Re-detect / 重新检测 / 再検出** button with a hand-drawn clockwise open-ring arrow. It re-runs the real two-frame trial encodes for this template's encoders on a background thread (never the UI thread) and logs “Re-detecting encoders…” followed by the fresh verdicts. Clicking it puts the current codec's rows back to pulsing “Checking…”, clears the cached verdicts of the other codecs (one already mid-probe finishes its fresh pass; the rest re-test lazily on next selection), and leaves a running batch untouched — that batch already latched its encoder. While rows are re-tested the previous selection stays visible as the amber-tinted checking row. If its fresh trial run still passes it stays selected even when faster hardware newly appears; if it fails, the row loses its selection and, once every backend has reported, the first usable backend in preference order takes over (CPU when no hardware passes). The tooltip says it tests this template's encoders again and is useful after installing or updating a GPU driver. Results stay in the session cache until the next manual re-detect.

### Quality / ProRes profile and resolution segmented controls
32 px high recessed rounded tracks with 3 px inset; three equal quality cells (High / Medium / Low) or four resolution cells (Source / 4K / 1080P / 720P). Active cell: amber tint, amber border, amber-readout semibold text, radius 7. Inactive: muted text, hover raised. Header right shows the actual encoder knob summary in mono faint (AV1 examples unchanged: `CQ 28 · VBR · P7`, `CRF 36 · Preset 6`, `QP 22 · CQP`, `Global Q 28 · Preset 7`, `CRF 24 · cpu-used 6`; new lossy families use the analogous summary for their own knobs, e.g. `CRF 23 · preset medium` for libx264/libx265, `CRF 31 · cpu-used 2` for VP9). During a batch, if the choice differs from the latched value, an amber “Next batch” badge appears and the knob preview shifts left instead of truncating. A 12 px muted description line below explains only the current quality choice (High keeps detail, Medium balanced default, Low saves space; or the selected ProRes profile). The resolution track deliberately has no helper caption in any mode: Source is self-explanatory, and a scaled preset shows its ceiling in the header (`≤ 3840 × 2160`, etc.) plus the selected cell. The header knob summary covers the video encoder only. Audio codec and its hidden tier-dependent bitrate (AAC or Opus: High 192 kbps, Medium 128 kbps, Low 96 kbps) are fixed by the selected template and are deliberately not displayed in the template card, menu or sidebar. For a scaled preset the header instead shows `≤ 1280 × 720` etc.

For **Apple ProRes only**, the quality block becomes “ProRes profile / ProRes 档位 / ProRes プロファイル”: one 61 px recessed well with a 3 px inset, two rows of three 26 px cells separated by 3 px gaps and radius 7. Profiles in reading order: Proxy, LT, 422 / 422 HQ, 4444, 4444 XQ; default **422 HQ**. Active cell uses the same amber-tint/amber-border/accent-readout selected treatment; hover raises; focus shows the amber ring. Header right summarizes the chroma format: `10-bit 4:2:2` for Proxy/LT/422/422 HQ and `12-bit 4:4:4` for 4444/4444 XQ (the bundled FFmpeg 9.1 actually emits 12-bit 4:4:4 for the latter). Below, one muted 12 px line describes the profile: Proxy lowest-bitrate offline proxies; LT lighter than 422; 422 standard balanced; 422 HQ high-quality master, larger files, default; 4444 compositing and color work; 4444 XQ highest-bitrate finishing masters. Lossy High/Medium/Low never leak into ProRes arguments: when AAC/Opus are used the tiers only choose the hidden audio bitrate, which is not surfaced as an editable or displayed audio setting.

### File name segmented control
Placed directly below Resolution, sharing its 32 px recessed track, 3 px inset, amber-tint/border semibold selected cell and muted inactive label. Two equal cells: **原文件名 / Original name** and **加4位字母随机后缀 / 4-letter suffix**. Neither normal mode has a helper caption beneath the track: the two mode labels already carry the choice, the template sets the extension, and the queued output names show the result, so the lines “保留源文件主名，直接输出 .mp4” and “主名后加连字符和 4 位随机小写字母” are gone. Original keeps the source main name and takes the **template's** extension (`.mp4`, `.mkv`, `.webm` or `.mov`) with no codec tag inserted. Random suffix writes `<main name>-<four lowercase a–z><template extension>`. Existing collision rules are unchanged: Original numbers `(2)`, `(3)`… with the same extension; RandomSuffix rerolls letters. The same-folder interlock below is unchanged for every template. During a batch an amber **Next batch** heading badge appears when this setting differs from the latched batch mode. The setting is persisted and snapshotted with the batch.

The safety interlock is visible right in this control: when the resolved output folder equals the containing folder of ANY unfinished task source (pending/running/paused rows; completed history excluded; Windows case-insensitive, slash and trailing-separator insensitive), the stored mode is forced to RandomSuffix. Random suffix is selected amber; Original is painted in disabled ink, uses hover-only sense (clicking does nothing) and shows a small tooltip bubble on hover: “输出目录与任务来源目录相同，原文件名输出已被禁用。” Only in this conflict does a caption appear under the track: accent amber “输出目录与源目录相同，已强制加随机后缀”. Even if RandomSuffix was already selected, Original remains grey while the conflict exists. When the output changes away or no unfinished source remains in it, Original returns to normal selectable styling and the amber warning line disappears; there is no muted explanation line to return. The selection stays on RandomSuffix until the user explicitly clicks Original. There is no automatic switch back.

### Parallel stepper
Row label at left; right side a 106 × 30 px recessed rounded stepper with two hairline dividers creating 34 px minus and plus hot zones around a centered Bahnschrift value. Icons are drawn strokes, switching to amber on hover; limits 1–16 disable the respective end and show disabled ink. Focus ring is inset amber. Right of it the localized unit (“files” / “个文件” / “ファイル”). Enter/Space activate focused halves; tooltip explains it controls simultaneous encodes. It is the one setting that may be adjusted for the next batch without an explicit badge (it never affects the already-spawned worker count).

### Destination field
Heading “Save to”, then a 34 px recessed rounded field with a small folder icon, vertical padding 6 px, 12.5 px text and no inner frame. Focus: amber outline. Empty: default `%USERPROFILE%\Videos` shown as disabled-color hint. Nonexistent directory: text and folder icon turn amber readout, border becomes amber-border, and a small warning triangle line below reads “Folder not found — it will be created when conversion starts.” (elided). Below are secondary “Choose…” and ghost “Default”, then a tiny lock icon with “Originals are never changed or deleted.” Input is debounced 550 ms before saving. While busy Choose/Default are disabled; the path text can still be edited for the next batch.

### Queue rows
Both troughs share one compact row anatomy: full-width **46 px** pitch with zero inter-row spacing, 6 px inner side inset for hover/selection fills, a **36 × 36 px** extension badge rounded 9 px at left+16 px, two tight text lines starting at x=64 px, and a **184 px** status column ending at the list's right pad. Badge extension is Bahnschrift 9.5 px for four characters, 10.5 px otherwise. Line one is a regular-weight 13 px file name in primary ink at y=14 px, elided with tooltip showing full source when needed. Line two sits at y=32 px in regular 11.5 px and differs by list. In the pending queue it is simply the source file path in muted (for example `C:\Users\Administrator\Downloads\测试视频.mp4`): shown in full when it fits, middle-elided to keep the drive and file name when it does not, with hover on the row revealing the full path. Pending rows do not preview the planned output name. In completed history the line shows the output location: folder middle-elided in faint, a small arrow, then filename. Both lines share the same right boundary (`row_text_width`) and stop 8 px short of the status column so names and paths ellipsise instead of meeting the percentage, ETA, progress track or a chip. A hairline separates adjacent rows. Badge and signal paint follow state: neutral raised for waiting, amber tint/border/text for running, green tint/border/green for completed, coral tint/border/coral for failed.

**Pending queue rows (waiting / running / paused only):**
- **Pending / 待转换 / 変換待ち:** the task has been added but has not started converting. It is never called “Done” and never green. Right column shows a hollow 3.5 px neutral ring + the localized word in muted 11.5 px regular. Its badge is neutral raised. Queued tasks that are waiting for a free worker slot in a batch use the same waiting mark; only an actually running file turns amber.
- **Running:** right column shows Bahnschrift 15.5 px amber-readout percentage at top-left, muted 11 px ETA at right (“36s left” / “Measuring speed…”), and a 4 px rounded track below (y=+30 px) with amber fill driven by a smoothed displayed fraction. Badge is amber tinted; the second line remains the plain source path. A running row never displays a green completion chip. When video is complete and the final MP4 is being assembled the row stays amber and its small status reads “Finalizing MP4…” instead of an ETA; only a published outcome turns green.
- **Paused / 已暂停 / 一時停止中:** the whole batch is frozen in place, not saved to disk and not running. A claimed row stays at the same 46 px pitch in the pending trough but uses no live amber or green: badge becomes neutral `raised`/`line`/`muted`, percentage is Bahnschrift 15.5 px in primary `p.text`, right small status is a muted drawn pause glyph + “Paused” (never an ETA or “Saving…”), and the 4 px track fill is neutral `p.muted` stopped at the live position shown when Pause was clicked. Tooltip: “Paused at 47%. Resume continues from the encoder state held in memory.” This applies from the first encoded frame: even a short clip with no closed segment and a process already assembling the MP4 turn neutral immediately. Unclaimed tasks keep their ordinary Pending mark. A completed event already earned before the freeze may still move that file to Completed.
- **Resume:** the same primary button becomes amber “Resume Conversion” + play glyph. The same FFmpeg processes are unfrozen; paused rows return to amber Running from the displayed position (never reset to 0%), their existing ETA continues, and the progress glide resumes toward the last reported target. There is no respawn, checkpoint lookup, or “Measuring speed…” restart. Settings and queue editing stay locked to the latched batch; changing sidebar choices only affects the next batch. Pause/resume is whole-batch only and works only while the app stays open; no per-row pause control exists.
- **Selection / hover:** hover paints `row_hover` inside the rounded row with no outline; selection paints `row_selected` with a full amber-border hairline. While a pending row is selected the toolbar becomes a contextual selection bar. Right-click selects an unselected row then opens a warm stock-styled menu: Remove from queue (disabled while busy), Show in folder, separator, Copy path, separator, Clear Queue (disabled while busy), Open output folder. Double-click reveals the source in Explorer. Ctrl/Shift clicks, Ctrl+A, Esc, Delete, Space and arrows/Home/End govern this list only, and Remove/Clear act on pending rows only.
- **Stop:** pressing Stop always acts immediately, whether the batch is running or paused; there is no confirmation dialog. It terminates active children (including frozen encoders), discards unfinished work and the progress held in memory, cleans the hidden work tree, and returns canceled/running and unstarted rows to the neutral waiting mark. No canceled item is added to completed, and already published files stay in history and on disk. A batch stopped while paused logs that unfinished progress is discarded and returns to Pending; the footer shows the existing neutral Stopped summary with active elapsed time. There is no disk manifest to preserve or delete. Closing the window is a separate action and still asks for confirmation while a batch is running or paused.

**Completed list rows (finished history, newest first):**
- **Completed / 已完成 / 完了済み:** shown only for a file whose output was fully encoded and published. The second line shows where it actually landed: output folder middle-elided in faint, outgoing arrow green, final output filename in success green. Right column is a 24 px-high clickable chip (radius 7, hover green tint) with a green hand-drawn check + semibold 12 px localized “Completed”. Clicking, double-clicking, or choosing “Show output file” opens Explorer at the finished file. Tooltip “Show output file”.
- **Failed / 失败 / 失敗:** a finished attempt that produced no output. It leaves the pending queue immediately and appears here with a coral badge, a neutral second line showing the planned output destination, and a 24 px-high coral chip: alert triangle + semibold 12 px “Failed” + chevron down/up. Clicking the chip (or double-clicking the row) toggles an inline coral-tinted error box directly below the row: 7 px radius, faint coral border, 11 px mono error text (last 40 ffmpeg stderr lines) wrapped to the row width, 5 px top/bottom padding and 8 px gap before the next row. Row pitch expands by measured wrapped text height + 10 px padding + 8 px gap. Tooltip “Show error details”.
- **Completed row actions:** these rows are history, not selectable queue items. Hover paints `row_hover` only. Right-click opens a warm stock-styled menu. For a Completed row: Show output file, separator, Show in folder, Copy path, separator, Remove from completed, Clear completed, Open output folder. For a Failed row the first entry is Retry conversion (disabled while a batch is running), followed by the same history commands. Retry is the only way a row returns to pending; a successful row is never requeued automatically. Clear completed and Remove from completed only forget history; they never touch pending rows, running encodes, or files on disk. Busy state disables Retry, pending removals and Clear Queue, while completed-history cleanup remains available.

### Progress ruler and footer states
The footer is the console of the instrument. Left primary transport; middle a header line and the 41-tick ruler; right a readout column with 11.5 px muted caption and 28 px Bahnschrift 620 amber value.
- **Idle with files:** no ruler; amber status dot + semibold status_history (e.g. “Removed 1 item”), below a small arrow and middle-elided destination path in faint. Idle empty: faint dot, “Ready”-style status and “Add videos to get started”.
- **Running:** title `Processing done/total` in cream, right-aligned latched settings summary `Backend · Quality · Resolution` in faint elided to fit. Ruler fills in safelight amber. Caption “Time left”, value formatted `42s` / `3m20s` / `1h03m`, or `--` until progress is measurable. The readout is driven by the displayed fraction of work that is not failed. Elapsed/ETA use accumulated active running time only.
- **Paused:** title “Paused” in primary text (neutral, not amber/green); ruler and passed ticks use neutral taupe `p.muted` with the paper cursor frozen at the displayed work fraction from the moment Pause was clicked; no animation and no progress advances from buffered reports. Right caption “Progress at pause” over a large Bahnschrift primary-text percentage, e.g. `51%`, is a snapshot of the visible work position, not saved disk progress and not an ETA. It applies at any percentage while an encoder process is live. Pausing is immediate and synchronous, so there is no “Saving progress…” footer phase. A paused batch never returns after the app is closed or restarted.
- **Completed successfully:** title “Done” in green, detail “Finished 3 of 3.” in muted, ruler is a full green bar with cursor at 100, caption “Elapsed”, value in amber readout. Only here is green full-width completion shown.
- **Partly done / all failed:** when the batch finishes with failures, title is amber “Partly done” if some outputs were kept or coral “Conversion failed” if none were; detail is coral “Finished: n succeeded, m failed.” Ruler fraction equals `done / total` (the outputs actually kept) and fill is amber for partial success. It is never shown as a full green success bar.
- **Stopped by user:** title in neutral cream/ink “Stopped by user”; detail in muted “Stopped: d succeeded, f failed of total.”; ruler fraction is also only `done / total` in `accent_border` (a subdued burnt amber); canceled items stay in the pending trough with the neutral waiting mark again; completed history is untouched. This honest accounting replaced an earlier version where failed attempts filled the ruler and inflated ETA.

### Floating log window
The log is a separate, real native window (an egui immediate viewport rendered as its own OS top-level window), not a panel in the main canvas. It opens only when Show log is clicked, starts at 920 × 560 inner size with a 560 × 340 minimum, and is resizable, movable, and normally focusable. Its localized native title is “转换日志 — Anque Video Converter”. The user switches focus freely between it and the main window through the OS; it is never modal or always-on-top. Closing its native X hides only the log window, keeps the whole entry buffer, and never touches a running batch. Show log while already open sends focus/restore to that same window; after it was closed, the button creates a fresh window over the retained history. The main header button uses its tonal-amber open state while the window exists, and shows a coral dot when the window is closed and errors are present. A failed batch never auto-opens the window.

The window content area is flat `well` (lamp-black paper in dark mode) with a 52 px `bar` toolbar and a hairline below it. Toolbar left: list icon + semibold 13.5 px “Log · count” in primary ink; right: ghost **Copy all logs** with copy icon (becomes “All copied” for 1.6 s) and ghost Clear log. Both disable when empty. The optional top glint matches the main header in dark mode.

Body is a **read-only, selectable multiline text editor** (egui `TextEdit` over an immutable `&str`) rendered with **12 px mono** (Cascadia Mono/Consolas plus CJK fallback), 22 px horizontal and 14 px vertical inner padding, inside a vertical scroll area that follows the newest lines. The buffer is plain `[HH:MM:SS] message` per entry, joined by newlines. A custom `LayoutJob` only colours the timestamp faint and each message by tone while keeping the buffer text identical; one drag selects arbitrary characters, a phrase, one line or multiple entries across lines, `Ctrl+C` copies only the selection (timestamps included), and `Ctrl+A` selects everything. Copy all logs exports exactly that same plain text; it is not a different format. Tones: Normal muted, Dim faint for parameter/informational lines, Good green for completed files, Bad coral for failures and detail, Accent amber-readout for batch start, resume/settings changes and status switches. Selection uses the theme's tonal amber highlight. Multi-line ffmpeg error details remain one timestamped entry. The obsolete ETA disclaimer (“Time left is a rough estimate and can jump…”) is not written at all; the live estimate lives only in the footer.

### Notices and confirmation
Inline notice banner below the queue header, 42 px minimum height, radius 10, subtle border, 16 px icon, semibold 13 px title and optionally wrapped 12.5 px muted body; 24 px close hit target with hover circle. Info uses raised fill/strong line/primary title; Warn uses amber tint/border/amber readout; Error uses coral tint/border/coral title. Examples: “Output folder problem — Cannot write to the output folder: … Choose another folder and try again.”, missing sources warning, cannot-add-while-busy info. Closing the window while a batch exists—Running **or Paused**, because paused encoders live only in memory—is intercepted; a compact fixed 420 × 170 px centered stock egui window styled from the palette asks “How should this conversion end?” with two choices: coral danger “Stop & quit” (terminates the children, discards unfinished work, keeps published files) and secondary “Keep converting” while Running or “Keep paused” while Paused (cancel close). There is no “Pause & quit” and no automatic closing of a paused batch. After confirmation the viewport closes only when the worker reports cleanup complete. No toast library or modal overlay stack is used. The separate update-result surfaces are described next.

### Update result dialogs

Two centered floating `egui::Window` surfaces carry a one-time result; like the close confirmation they are the only surfaces allowed a shadow and they use the palette rather than stock OS colours. Both set an explicit content width, are non-resizable and non-movable, and use the regular window title typography (semibold 18 px, primary ink).

- **Installed (456 px):** green `success_tint` circular plate with `success_border` hairline and a green hand-drawn check; beside it a monospaced amber-readout route `v1.0.2 → v1.0.3` and one sentence confirming the new version is running. Below, a muted semibold “Release notes / 更新说明 / リリースノート” heading and a recessed `well` panel (hairline `line`, radius 10, 14 px inset) containing wrapped plain-text notes in body 13 px primary ink. The panel scrolls vertically up to 286 px; long notes never grow past the minimum window. A single right-aligned solid amber action “Get started / 开始使用 / 使い始める” sits in a fixed 36 px row with 18 px top gap. Escape and Enter dismiss.
- **Not installed (480 px):** coral `danger_tint` circular plate with `danger_border` hairline and coral alert triangle. The sentence names the target that failed and the current version that is unchanged and still usable. A semibold muted stage label (“Download or verification failed” or “Installation or restart failed”) precedes a recessed `well` with wrapped 11 px mono technical detail, capped at 132 px and scrollable. Digest mismatches print the error, `expected:` and full 64-character digest, and `actual:` with its full digest on separate lines so no hash is broken mid-token. Right-aligned actions: solid amber “Try again / 重试升级 / 再試行” first, then a secondary raised “Close / 关闭 / 閉じる”; both 36 px high, radius 8. Escape closes only. A retry returns to the in-progress capsule and performs the entire download and verification again — nothing unverified is ever reused or launched.

### Empty-state plate and motion grammar
The empty state is not a generic icon in a circle: the code-drawn film strip with three amber-brown frames sags into a developing tray, with a safelight lamp pulsing in opacity; title “Drop videos here / 把视频拖到这里 / ここに動画をドロップ” (18 px semibold), calm explanatory line, three actions and a tiny mono format list. Its slim variant drops the illustration and mono list, keeping a 15.5 px heading, one line and three 34 px actions for short troughs. Motion is deliberate and sparse: per-row/overall progress bars glide toward reported fractions (exponential smoothing ~7/s, finished snaps faster ~14/s); encoder probing rings and “Checking…” text breathe at ~4.5 rad/s with a per-row phase offset; the empty-state lamp breathes at 3 rad/s; no entrance animations, parallax, bouncing or decorative loops. While tasks or probing are active the app repaints at ~20 fps; otherwise it sleeps until input/debounce timers.

## Do's and Don'ts

### Do:
- **Do** take every painted color from `theme::Palette` (dark or light) so both themes stay complete; new semantic colors belong in both palettes.
- **Do** keep filename choices honest: original names are plain `<main>.mp4` when the output is elsewhere, a same-folder conflict forces the whole batch to four lowercase random letters, and clearing the conflict only re-enables Original rather than switching back for the user.
- **Do** keep the primary transport bottom-left as the single bright amber action, switching between Start, Pause and Resume (disabled only while stopping); pair it with the smaller coral-tinted Stop while running or paused.
- **Do** pair every state color with text and a shape/icon: ✓ Completed, ⚠ Failed, a hollow neutral ring + Pending, amber numeral + bar for Running, drawn pause glyph + “Paused” + neutral paper numeral/taupe static track for live encoders frozen in memory.
- **Do** keep waiting work and finished history in their two separate troughs, and keep rows compact (46 px pitch) so both lists stay dense enough for long batches at every supported window size.
- **Do** keep the pending queue as the only thing Start submits, let an empty trough yield its space to a full one, and let failed rows expand only inside the completed history where their error lives.
- **Do** keep the darkroom ruler honest: amber for live work, full green only when every file succeeded, partial amber at `done/total` for partial failure, subdued amber at `done/total` for stop; failed attempts never count as completed work.
- **Do** keep the darkroom material hierarchy — recessed wells for inputs/tracks/log, warm hairline-bordered surfaces, oxide-red label card, amber light — and test both themes at 1040 × 660 as well as the default size.
- **Do** use Segoe UI / YaHei / Yu Gothic for sentences, Bahnschrift 620 for instrument numerals, Cascadia/Consolas for machine annotations; keep Chinese and Japanese strings alongside English with identical placeholders.
- **Do** tolerate longer translations with measured widths, elision and tooltips; a control may become icon-only or scroll its panel rather than overlap or truncate a value unreadably.
- **Do** clip scrollable painted content with the scroll area's own painter and reserve a gutter for its scrollbar so nothing draws over the header or under the thumb.

- **Do** keep the current version visible at all times as quiet mono metadata, and reserve amber tonal styling for the actionable upgrade capsule; within a dialog, use solid amber only for its single confirm/retry action.
- **Do** state both versions in update results, keep release notes plain-text, localized and scrollable, and on failure say plainly that the current version is unchanged. Verification details should expose expected versus actual values rather than a vague “invalid file”.
- **Do** treat offline or failed checks as silent background facts (tooltip only), keep the updater off the UI thread, and let an active conversion always take priority over an update.
### Multi-format branch notes (2026-12-21)
- **Do** keep the oxidized-red card as the only output-template selector; it is both the material accent and the control. Keep H.264 / H.265 / AV1 / VP9 / Apple ProRes order and make H.264 MP4 (AAC, recommended) the default, including for old configs without `output_template`.
- **Do** present each template as one plain pair, `H.264 MP4`, with a space and equal treatment; never draw an arrow between codec and container and never show audio codec, bitrate or depth in the card or picker because audio is fixed. Put the colored 👍 directly after the container on exactly H.264 MP4, H.265 MP4, AV1 MP4 and VP9 MKV; keep it off the other six and keep it beside the selected card label too. This is Occam's-razor UI for newcomers: only choices they can act on.
- **Do** show only the selected codec's backends. Hardware results are per codec family and per machine; never carry an NVENC/QSV selection into a codec whose probe did not pass.
- **Do** let the operator ask for a fresh real trial run with the compact **Re-detect** control at the right of the Acceleration heading, and say “Checking encoders…” there while it works. Keep their chosen backend if it still passes, fall back only after the pass completes, and never disturb a running batch.
- **Do** mark a remembered template with the quiet cream **Last used** tag directly after its title on the red card; leave fresh/old fallback configs untagged, and clear the tag when the operator picks a different template this session.
- **Do** keep WebM paired with Opus only. Never show or construct AAC with WebM. ProRes uses real profile names and PCM; 4444-family output is honestly described as 12-bit 4:4:4 on the bundled FFmpeg.
- **Do** let extensions follow the template everywhere: card label, filename description, planned/completed paths, the renamed work file (`.part`), logs and container-specific finalizing text. MP4/MOV are the only fast-start outputs.
- **Don't** list H.266/VVC in this branch. The product/wordmark is now `Anque Video Converter` (`Anque` in accent, ` Video Converter` in text); the tagline stays neutral. Older screenshots and sections describing a fixed `AV1 MP4` card, a five-row AV1-only encoder list, `.av1part` or always-`.mp4` names are the 1.0.4 baseline.

### Don't:
- **Don't** use green for running/selected or amber for errors, and don't add a second saturated primary or a gradient accent to compete with the safelight. Don't light Paused rows, their track or the paused footer ruler amber: amber is live work; paused is neutral and motionless. Don't move an unfinished paused row into Completed.
- **Don't** replace the ruler or numeric readouts with an unlabelled spinner; indeterminate states say “Measuring speed…” or “Checking…”.
- **Don't** count failed or canceled files as completed in percentage, ruler fills, or time-left estimates.
- **Don't** leave finished rows in the pending queue, re-submit completed rows on the next Start, label not-yet-started tasks as done, light waiting rows amber as if they were running, or make users clear history before adding more work. Don't stack bloated 62 px rows and empty illustrations that leave only a handful of tasks visible.
- **Don't** paint shadows/glows on cards, rows or buttons or use glassmorphism, neon outlines, bevels, emoji or icon fonts; only floating menus/windows/tooltips carry shadow.
- **Don't** use Bahnschrift for paragraphs, monospace for headings, or tiny tracked uppercase “kicker” labels over sections; section headings are plain localized words.
- **Don't** let disabled/unavailable text or faint metadata fall below 4.5:1 on any surface where it appears; the disabled color is for inactive controls, not for hiding information the user needs.
- **Don't** invent new ffmpeg arguments, quality tiers, uploads, accounts, telemetry, or overwrite behavior while styling; the product truth in PRODUCT.md and the byte-exact parameters in tests are fixed. The sole network path is the static HTTPS manifest GET and the user-initiated, hash-verified executable download — never a forge API, never in the UI thread.
- **Don't** translate a bitmap for the brand mark: it is generated from code geometry so the title bar icon, `.ico`, header logo and empty-state drawing share one hand.

### Task workspace revision (2026-12-22, supersedes older layout notes; updated 2026-12-23)

- **Workflow column and copy:** Step 1 (`第一步 · 选模板`) is a compact 30 px row at the top of the main workspace, with the task-template dropdown (current kind + chevron). Both workflow captions share the same optical indent `x0 + 16`: Step 1's text starts there, and so does Step 2's title to the right of the draft fold chevron. Step 2 is one quiet regular-weight 13.5 px sentence in the exact same muted ink as Step 1 (`p.muted`), never bold and never a second amber micro-label: `第二步 · 添加文件并调节参数，然后加入队列。` (English and Japanese carry the same full instruction). Nothing trails the sentence when the draft is empty; the former faint “添加文件，准备下一个任务” hint is gone rather than moved elsewhere. The distinct snapshot-edit state keeps its semibold primary-ink `任务快照 · 输入文件` title. The task-template picker is not in the right sidebar; the oxide-red card there remains the session-only output-template selector with no persisted choice and no Last used tag.
- **Two fixed zones, no ledger:** Below Step 1 the workspace is split in half. While the draft is expanded its trough fills the upper half from the very first frame (`upper trough = room / 2 − 32 px header`); adding or removing draft files changes only the rows inside that fixed rounded trough, never the position of anything below it. `workspace_heights` ignores draft row count for exactly this reason. The task queue occupies the lower half, anchored to the bottom edge just above the footer. There is no completed-ledger section, header, placeholder, or second list anywhere in the main column.
- **Queue grows upward, one card per task:** the queue block is `32 px header + trough`. With the queue collapsed the trough is 0 and only the header rests at the bottom; a fresh launch opens the draft and leaves the task queue collapsed. Enqueue auto-expands it. With N tasks the trough is `N × 56 px + 4 px` padding, so each added task moves the header and every earlier card up by exactly one 56 px slot while the new card takes the vacated bottom slot. The trough height is capped at `room / 2 − 32 px` (block ≤ half the workspace); overflow scrolls inside the same trough. Adding files to the draft never changes these heights. Notices draw inside the draft's upper zone and do not move the bottom-anchored queue. Collapsing the draft hands its upper zone to the queue cap; the draft's own header still reserves its 32 px strip.
- **Density:** draft rows 42 px (32 px badge, name at y 13, secondary line at y 29); task cards 56 px, name baseline at y 17, summary at y 37, badge centred on y 28. Draft rows have no right status column; status belongs only to task cards and reads Pending / 待处理 / 処理待ち. Names stay primary `text`; draft paths and task summaries use `faint` so the hierarchy has a clear centre. A multi-file task card shows its first input's filename in semibold 13 px primary ink followed by the localized additional-file count in regular 12.5 px muted ink — `与额外 153 个文件` for 154 inputs (count = total − 1; English “and 153 more file(s)”, Japanese `と追加 153 ファイル`). The two parts are measured and painted separately: the count's full width plus a 7 px gap is reserved first, and only the first filename is elided (with `…`) to fit. Very long names shorten before the count, never hide or clip the number, and never enter the right status column; when even an ellipsis cannot fit, the intact count stays at the left edge. Log lines still carry one combined display name. The concurrency label uses regular 12 px type and reads 同时处理 in Chinese; Add Files / Add Folder / Load list.txt labels are regular weight in headers and empty states.
- **Add Files is static:** the tonal `添加文件` button in the draft header has no breathing halo, pulse, or other looping highlight. Hover and pressed states are its only feedback. Idle surfaces do not request continuous repaints for an empty draft; the running status-bar sweep is the only endless loop.
- **Task cards and in-place completion:** one click only focuses. No single-click expansion panel. Right-click “编辑任务快照” and F2 remain the explicit edit entry points. Double-click is reserved for opening that task's own output folder: it never enters snapshot editing, never saves/cancels/switches an active edit (clean or dirty), never changes the draft or task state, and never starts a run. The target is always the destination frozen in the task's `params.output_dir`, not the draft's current folder or another task's folder, and it works while a task is queued, running, paused, interrupted or completed. A missing directory raises the localized Info notice with the task's full path instead of spawning Explorer or creating directories. Editing shows one 编辑中 status on the card, one 编辑中 badge on the sidebar title, and the sidebar Update / Cancel actions; there is no full-width edit banner. While the active snapshot is untouched (clean), explicitly editing another card with right-click or F2 follows the inspection straight to that task: the first session closes without a cancel step, toast, or discard prompt, the original un-enqueued draft stays stashed, and the new snapshot loads with its own inputs, recipe and 编辑中 badge. Re-clicking the active task is still a no-op. Only a dirty working copy (changed params, inputs or per-file extras) keeps the current editor when another card is explicitly opened for editing; it neither saves nor discards implicitly and stacks no banner — Update or Cancel decides. A double-click during that dirty edit still just opens the requested task's folder and leaves every unsaved value and the working copy untouched. A finished task remains in its queue slot and order: its checkbox becomes a disabled success check, and the right status column reads green check + Completed / 已完成 / 完了. Partial or total failure uses coral `部分失败` / `失败`; failed-count warning chip and View error details menu item appear for running, interrupted, and completed tasks that actually own a failed file, opening the same inline reason + suggestion + raw-detail panel. Completed cards are skipped by future Starts and excluded from selected counts; right-click Show output reveals a published file, while double-click opens the task's output folder without editing. Editing a completed snapshot explicitly (right-click or F2) requeues the whole task only after Update saves it.
- **Default window size (2026-12-23):** the app opens centered with its content area covering 75% of the primary screen's area. Area grows with the square of an edge, so both logical edges take `sqrt(0.75) ≈ 86.6%` of the primary display rather than 75% each (which would cover only 56% of the area). On the 2560×1440 primary used for verification that is a 2217×1247 logical-point inner size (outer bounds reported 2219×1279 with the Windows frame); a 1920×1080 display gets 1663×935. Screen bounds and DPI are read before winit creates the event loop so high-DPI displays still receive logical points, not raw pixels. The 1040×660 supported minimum remains and wins on very small or 720p panels where 75% would fall below it; the old fixed 1220×920 is now only the fallback when OS metrics are unavailable. The share applies to the initial launch only; resizing stays free.

- **Frame pacing and renderer (2026-12-23 polish pass):** egui is immediate-mode, but it is not a CPU rasteriser here: eframe uses the `glow` OpenGL backend, so layout/tessellation happen on the CPU and rasterisation is GPU work. The judder on the footer ruler and every other animation came from the frame scheduler: while any clock was active `update_ui` called `request_repaint_after(50 ms)`, capping the whole app at about 20 fps regardless of display refresh. Active clocks now call `request_repaint()` and are paced by VSync; the same exponential clocks smooth the ruler fill/cursor at display rate. Running keeps its intentional status sweep, so it asks for frames continuously. Paused work still polls slowly (250 ms), idle surfaces remain static and request nothing, and every finite animation (thumb, tick, panel, shake, transport) settles and stops scheduling. A hidden control can never keep the loop awake.
- **Complete segmented-thumb motion:** every tonal selection track uses its own relative `SlideAnim` on the shared exponential ease and snaps on first observation, so restored preferences never replay a startup slide. Covered tracks: Output content (4), soundtrack/sidecar format (5), encoding mode (2), quality tier (3), ProRes profile grid (3×2, crosses rows), resolution (4), file-name mode (2), and the header language pill 中/日/EN. The separate audio-only quality selector and its `audio_quality` animation were removed: extraction has no tier, only format (default MP3) and naming. The loudness switch's knob and tint use the same easing. Selected labels stay legible on arrival; inactive hover veils never paint over a travelling thumb.
- **State feedback:** task checkboxes ease fill/tint and draw the tick along its stroke (`icons::check_partial`, ~20/s rate); a new task card unfolds with the existing 300 ms soft overshoot plus an opacity fade rather than showing full-strength text in a tiny slot. Inline error panels reveal/collapse their measured height (~16/s rate). The bottom-anchored trough includes the measured reveal height, so a single expanded card lifts the header just enough to show all reason/suggestion/raw text; at the half-workspace cap the same content scrolls. New coral warning elements (failed-count chip and terminal warning badge) receive one decaying horizontal nudge (max 3 px, three cycles, 0.42 s) when a failure arrives; colour and wording remain the persistent signal. Transport morph and lifecycle sweep already existed and simply gain VSync smoothness; the pause button's missing `btn_pause` translation, which rendered as `?`, is fixed.
- **Task summary and menu wording:** the second card line is self-describing: `Intel iGPU (QSV) · H.264 MP4 · 质量中 · 分辨率跟随源文件 · 保持原文件名`. English uses `Quality: Medium · Resolution: follows source · File name: keep original`; target resolutions read `分辨率1080P` / `Resolution: 1080P`. Random naming says `文件名加4位字母随机后缀`; audio-only names only its format and naming (`MP3 · 保持原文件名` / `MP3 · File name: keep original`); ProRes names its profile; remux shows container + naming. Draft-file context menus keep the explicit `打开源文件所在文件夹` wording for locating an input. Sealed task cards no longer offer that action (a task may combine unrelated folders); a completed card's output menu item remains `查看输出文件` and uses Explorer's raw `/select,"<full path>"` form, so spaces, commas and CJK paths open their actual output folder with the published file focused, never Documents. The long English “Additional processing” heading reserves its width and elides only the quiet right-hand summary.
- **Backend truth, 2026-12-23 (updated for Separate fast copy):** `Remux` is a real packet copy for video and audio (`-c copy`), with only target-incompatible text subtitle codecs transcoded. It does not use a video or audio encoder. `VideoOnly` always re-encodes. `Separate` now has two explicit picture routes controlled by its snapshotted `copy_video_stream` boolean: ON (fresh-draft default) copies the source's compressed picture packets with `-c:v copy` and never launches a video encoder; OFF restores the original staged encoder/quality/profile/resolution path. In both routes the independent soundtrack is exported first (default MP3) and the main template audio is encoded in its own tracked pass, then muxed into the main file. Copy mode is gated on the tracked mux's success and a non-empty work file, like Remux; it does not decode the whole result after copying, which would destroy the speed advantage and delay Stop. The remux worker formerly ran untracked full-file decoders after copying, making it look like an encode and ignoring Stop for up to about a minute; those were removed. Every remaining integrity counter in encode paths runs through a tracked, cancellable capture helper sharing the pause/stop registry. Real-media verification: the bundled FFmpeg copied a 12 s H.264/AAC MP4 with all 288 decoded video frame MD5s and compressed AAC packet hash identical; the new Separate copy path kept the source H.264 packet hash and size identical while writing a real encoded AAC main track and MP3 sidecar. Disabling it produced a different compressed hash through the real encoder.
- **Progress is work-weighted and monotonic:** legacy Separate encoding keeps `SEPARATE_SIDECAR` 0–3%, main audio boundary, `SEPARATE_VIDEO` 3–97%, then finalizing 100%. Separate stream copy uses `SEPARATE_COPY_SIDECAR` 0–22%, `SEPARATE_COPY_AUDIO` 22–48% with real progress from the template audio encode, and `SEPARATE_COPY_MUX` 48–97%; finalizing owns the tail. Other modes keep their existing 0–100 picture scale; remux copying spans 0–97, then finalizing. The worker sends whole-file percentages and `poll_worker` takes `max` of the current fraction rather than overwriting. Actual encode-path capture: `[3.0, 3.0, … , 3.0, 96.37]`, then `FileFinalizing`, `Done`; no 100% audio-only spike and no reset to zero. Copy-path real capture advanced through 22 → 48 → 97 before `FileFinalizing` → 100, with no backward tick.
- **Audio extraction quality policy:** the sidebar's dedicated audio-quality block is gone and the general video grade is not drawn at all in AudioOnly. `AudioFormat::DEFAULT` is MP3. Matching source/target codecs still demux with `-c:a copy`; trimmed or processed copies and mismatched codecs encode with `source_preserving_encoder_args`: lossy targets start from a protected 192 kbps floor or the higher probed first-audio-stream bitrate (MP3/AAC capped at 320, Opus at 256); FLAC and WAV remain lossless targets without a bitrate tier. `VideoCodec`/`Quality` snapshot fields remain for other modes and API compatibility, but the AudioOnly branch never reads quality. GUI extraction from AAC ~127 kb/s produced a real 12 s MP3 at 192 kb/s with no video stream; real tests also covered a 256 kb/s source and all five formats.
- **Disambiguated destructive wording:** the draft header and draft-row menu now say `清空文件列表 / Clear file list / ファイル一覧をクリア` and report `文件列表已清空`; the lower task trough keeps `清空任务队列 / Clear tasks / タスクをクリア`. Task-card right-click no longer includes any source-folder reveal and no longer carries a now-unused `RevealTaskSource` action; draft rows keep the accurate source-folder action.
- **Separate fast-copy switch (2026-12-23 latest):** the right sidebar shows a single accent-knob switch row directly under Output content only when `Output content = Separate` is selected. Label, exact Chinese request: `仅复制视频流（高速）`; English `Copy video stream only (fast)`; Japanese `映像ストリームのみコピー（高速）`. Fresh drafts open it ON (amber knob right); the knob eases with `SegmentAnimations.copy_video` using the same 18/s exponential as loudness. It is a draft/snapshot recipe value, not a persistent preference. While ON the template label card changes from the codec template (`H.264 MP4 👍`) to a truthful red `原视频流 · MP4` / `Source video · <container>` with micro caption `目标封装`, because the template now supplies only container + audio layout; hovering explains this. Encoder acceleration rows, re-detect, quality/ProRes grid and resolution all ease to the existing disabled veil and reject input (`ControlState.video_encoder/quality/resolution = false`); their selected values are retained and never appear in a copy-mode task summary, footer readout or start log. Audio format remains fully active on its existing `独立音轨格式` row and keeps its selected/default MP3; loudness is still allowed in Additional processing (audio-only), whose summary reads `视频流直拷 · 响度关/开`. File-name policy and output folder remain active. Turning the switch OFF restores the original H.264/template label, live encoder rows and quality/resolution controls with their previous selections; the task summary then returns to the encoder/grade/resolution format. A running batch latches the old switch value: changing the draft marks the Output content header `下一批生效`, and footer copy for a fast batch reads `视频流直拷 · MP4 · 音频 MP3` rather than pretending an encoder ran. Logs use dedicated truth strings for start/toggle/template-container changes and skip the CPU-encoder-slow warning on copy. Trimming needs re-encoding: opening Trim while copy is ON is blocked with an explicit notice; enabling copy with a trimmed draft file is blocked; entering Separate with an already-trimmed draft automatically turns copy OFF with a notice so the regular encoding controls are usable. Real GUI verification at 2217×1247 logical content: default ON produced the dimmed picture encoder/grade/resolution with bright audio MP3 and completed a 4 s clip in 1 s with identical compressed packet hash; toggling OFF restored controls, allowed clicking Low, showed the encoder/grade summary and completed after a real 4 s re-encode whose compressed hash and stream size differed from the source.

- **Empty and small widths:** an empty draft expanded on a fresh launch fills the whole upper half as the main drop target (above 248 px it shows the drop plate, heading, supporting line and three regular-weight actions; shorter troughs keep the actions and drop the illustration). Populated drafts scroll their rows inside the same upper-half rectangle. The optional mono format list is drawn only when it fits wholly inside the draft rect. The queue keeps its compact placeholder only when expanded while empty; at most the lower half is ever used while the draft is open.
