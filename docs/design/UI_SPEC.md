# ROOCK UI spec: hybrid AURA layout + new themes

Status: design spec, implemented in Rust.
Scope: terminal cell grid (ratatui 0.30). Every element below is a cell, a glyph and a Theme role.

**Sources of truth, in order:**
1. This file.
2. `docs/design/mockups/*.txt`: exact cells.
3. `docs/design/mockup.html`: role colours per theme.

The mockups and the HTML are generated from one model, so they cannot disagree with each other:
- `python3 docs/design/palette.py` holds every colour value and asserts contrast. Exit 1 means a failure. It also rewrites §7.3–§7.8 of this file.
- `python3 docs/design/mockups.py` holds the geometry and rewrites `mockups/*.txt` plus `mockup.html`.

If prose and mockup disagree, the mockup wins (FE card rule). Report the mismatch.

Demo data in the mockups (titles, counts, `248`) is illustrative. The app shows real tags.

---

## 1. Concept: "Night console"

ROOCK keeps its own identity and borrows AURA's calm.

**Feels like:**
- quiet
- precise
- warm-on-dark

**Never feels like:**
- a dashboard of boxes
- neon noise

One rounded frame holds the whole app. Inside it there are no panel boxes, only hairline rules and space. Colour is reserved for state: what plays, what has focus, and what is loud.

### 1.1 Adopted from AURA

| AURA element | How it lands in ROOCK |
|---|---|
| No boxes, only hairline rules | Panel `Block`s go away. Sections are split by `─` rules in the `rule` role (≈1.5:1 against bg, so they are visible but quiet). |
| Left sidebar nav LIBRARY / FILESYSTEM | Sidebar at the top of the left column (W ≥ 96 and body ≥ 20 rows): the 8 library views in a 2×4 grid with counts, plus `Open file or folder [O]`. |
| Big now-playing hierarchy | A square cover tile on `surface`, plus a text stack: dim label, **bold title**, artist (fg), album·year (dim), tech lines (dim). |
| Per-row spectrum gradient + peak caps | Bars are coloured by **row**, not by bar (`gradient[0]` at the bottom to `gradient[5]` at the top). Full rows use `▇` so the bars look segmented. The peak cap is `▔` in the new `peak` role. |
| Log-frequency axis | Kept: it is the existing `freq_axis`. |
| `LIVE SPECTRUM / FFT 4096` label | Section label `SPECTRUM / FFT {fft_size}` on the left, `● LIVE` on the right. |
| 2-row transport | Row 1: `01:42 ━━━━●──── 04:03`. Row 2: `12 / 248` · `⏮ ⏸ ⏭`. `VOL 70%` has its own fixed spot (§4.13). |
| `RUST / NATIVE TUI ● OFFLINE` header | Right side of the top border: `▶ PLAYING / ⇄ SHUF / ↻ OFF ─ ● OFFLINE`. |
| Mint on near-black | Becomes the new default theme `aura`. |

### 1.2 Kept from ROOCK

| ROOCK element | Where it lives now |
|---|---|
| Spaced-letter wordmark `R O O C K` + tagline | In the top border, after a new `◈` mark: `╭─ ◈ R O O C K ─ Your music. Your terminal. Your rules. ──…` |
| Rounded corners | One rounded **outer frame** (`╭╮╰╯`) in `rule`. Inner rules join it with `├ ┤` when they span the full width. |
| Focused-panel accent | The focused section's label is a **chip**: ` QUEUE · 248 ` in `highlight_fg` on `highlight_bg`, bold. In mono it is REVERSED. It replaces the old accent-coloured focus border. |
| Queue panel | Left column, below the sidebar. |
| `● LIVE` badge | Right end of the visualizer label row. |
| Hint bar | In the bottom border: `╰─ [O] Open [SPACE] Play … ──╯`. Items drop from the end when narrow. |
| Status line | Its own row above the bottom border: `› Restored queue (248 tracks)`. |
| Header state badges | `▶ PLAYING` / `❚❚ PAUSED` / `■ STOPPED`, `⇄ SHUF`, `↻ OFF/ALL/ONE`, `⚠ NO AUDIO`. |
| Vinyl placeholder | Drawn inside the cover tile when there is no cover or `artwork = off`. |
| Help and file-browser overlays | Same content. Restyled per §4.9. |

### 1.3 Rejected

- **AURA's proportional big type.** A terminal has one size, so hierarchy comes from bold, role and position.
- **The vertical rule between columns.** A 2-cell gutter only, as in AURA.
- **AURA's circle-button transport.** Glyphs only.

---

## 2. Layout per size

Modes are chosen by the existing constants (`FULL_W = 80`, `FULL_H = 20`, `MIN_W = 20`, `MIN_H = 5`). Order of checks:
1. Below 20×5: the "too small" message (unchanged).
2. `app.fullscreen`: fullscreen visualizer.
3. W ≥ 80 and H ≥ 20: **full**.
4. Otherwise: **compact**.

Overlays (file browser, help) draw last, over any mode.

Coordinates are 0-based. `W`/`H` = terminal size. Every cell is first painted `bg` on `bg` (`theme.base()`), including light themes (§6.3).

### 2.1 Full layout: rows

| Rows | Content |
|---|---|
| 0 | Top border + header (§4.1) |
| 1 … H−7 | **Body** (`body_h = H − 7`) |
| H−6 | Full-width rule `├──…──┤` |
| H−5, H−4 | Transport rows 1 and 2 (§4.6) |
| H−3 | Full-width rule `├──…──┤` |
| H−2 | Status row (§4.7) |
| H−1 | Bottom border + hint bar (§4.8) |

When there is **no status**, rows H−3 and H−2 are removed:
- The transport moves to H−3 and H−2.
- The rule above it moves to H−4.
- The body grows by 2 (`body_h = H − 5`).

Never leave a blank status row.

Size examples:
- 110×32: `body_h` = 25 (27 without status).
- 80×24: 17 (19 without status).

### 2.2 Full layout: columns

| Cells | Content |
|---|---|
| x = 0, x = W−1 | Frame sides `│` (`rule`) |
| x = 1, x = W−2 | 1-cell padding (bg) |
| `inner` = x 2 … W−3 | `inner_w = W − 4` |
| Left column | `x = 2`, width `L` |
| Gutter | 2 cells (bg) |
| Main column | `x = 2 + L + 2` to `W − 3`, width `M = inner_w − L − 2` |

| Condition | `L` | at 110 | at 80 |
|---|---|---|---|
| Library focused | `(inner_w − 2) / 2` | 52 (M 52) | 37 (M 37) |
| W ≥ 96 | 37 | 37 (M 67) | — |
| otherwise | 28 | — | 28 (M 46) |

The old "56% when queue empty" rule is dropped. The empty queue shows the welcome text in the main column instead (§4.10).

### 2.3 Full layout: left column (top to bottom)

1. **Sidebar** (8 rows). Shown only if `W ≥ 96 && body_h ≥ 20`:
   - row +0: label ` LIBRARY ` (chip if the library is focused at the Views level, else dim)
   - rows +1…+4: 8 views in 2 columns, **column-major**:
     - col A: All tracks, Albums, Artists, Genres
     - col B: Folders, Favorites, Recent, Playlists
     - col A width = `L/2 − 1`, col B starts at `x + L/2`
   - row +5: label ` FILESYSTEM ` (dim)
   - row +6: `  Open file or folder` (fg), with `[O]` right-aligned (accent, bold)
   - row +7: rule `─` × L (`rule`), no joins
2. **List section** (the rest of the left column):
   - row +0: section label:
     - ` QUEUE · {n} `, or
     - the library breadcrumb ` LIBRARY › Albums · {n} `, with the sort name right-aligned in dim (e.g. `by Title`)
     - chip if focused
   - rows +1…: queue rows or library rows (§4.2).

Which list shows:
- Library focused: the library at its current Level.
- Otherwise: the queue.

When the sidebar is hidden and the library is focused at the Views level, the 8 views show as a plain list, one per row, with counts (see `80x24_library_focused.txt`). When the sidebar is shown and the library is at Views level, the cursor moves inside the sidebar grid:
- ↑↓ move within a column.
- At a column end the cursor wraps to the other column.
- The list section keeps showing the queue.

### 2.4 Full layout: main column (top to bottom)

- **Now playing** (§4.4), `np_h` rows:
  - `np_h = 12` if `body_h ≥ 22`
  - `np_h = 6` otherwise
- **Rule** `─` × M (`rule`), at body row `np_h`.
- **Visualizer section**, filling the rest of the body (§4.5):
  - 1 label row
  - bars area = `rest − 2` rows
  - 1 axis row, for spectrum-type modes when the bars area is ≥ 3 rows; otherwise the bars take that row

Size examples:
- 110×32: now playing rows 1–12, rule 13, label 14, bars 15–24, axis 25.
- 80×24: now playing rows 1–6, rule 7, label 8, bars 9–16, axis 17.

### 2.5 Compact layout (W < 80 or H < 20), e.g. 50×15

| Row | Content |
|---|---|
| 0 | Top border + header (tagline and OFFLINE dropped by the width rule, §4.1) |
| 1 | Now-playing line: `♥ Title — Artist` (♥ only for favorites; fg bold) |
| 2 | Status row, only while a status exists (§4.7) |
| next `q` rows | Queue rows (or the library list if focused; its first row is then the breadcrumb chip) |
| next `s` rows | Spectrum bars, no label, no axis. The vis mode still follows `v`. While the visualizer has focus, its first row is the focused label chip (` SPECTRUM / FFT 4096 `, `highlight`, no `● LIVE`) and the bars take `s − 1` rows. |
| H−4 | Full-width rule `├──┤` |
| H−3, H−2 | Transport rows 1–2 |
| H−1 | Bottom border + hints |

Body budget:
- `body = H − 5 − 1 − status`
- `q = body / 2` (floor)
- `s = body − q`

Collapse order as H shrinks:
1. If `body < 6`: `s = 0` and the queue takes all of the body.
2. If `H < 10`: transport row 2 and the rule are dropped. Row 1 stays.
3. If `H < 8`: the status row is dropped.
4. Minimum 20×5:
   - header
   - now-playing line
   - 1 queue row
   - transport row 1
   - bottom border

Compact has no sidebar. The library is reached by Tab, as today.

### 2.6 What collapses, by width (full mode)

| W | Header (§4.1) | Left column | Sidebar | Hints |
|---|---|---|---|---|
| ≥ 110 | everything | 37 | yes (if body ≥ 20) | all 7 |
| 96–109 | drops `● OFFLINE` first if needed | 37 | yes | drop from end as needed |
| 80–95 | tagline, then OFFLINE dropped as needed | 28 | **hidden** | 80: drops `[V] Visualizer` |
| < 80 | compact mode | — | — | 50: O, SPACE, TAB only |

Drop order:
- **Header:** `● OFFLINE` → tagline → `↻ repeat` → `⇄ shuffle`. The play-state badge and `⚠ NO AUDIO` never drop. If the brand still does not fit, render `◈ ROOCK` (unspaced).
- **Hints:** remove from the end of `HINTS` until it fits. Unchanged.

### 2.7 Fullscreen visualizer (`f`)

| Rows | Content |
|---|---|
| 0 … H−3 | Visualizer, x 1 … W−2. Spectrum modes put the axis on the last row. |
| H−2 | Full-width rule `─` (no frame) |
| H−1 | Status bar (§4.11) |

No frame and no header: the visualizer gets the screen.

---

## 3. Theme roles

New `Theme` struct fields, in order. Removed: `border`.

| Role | Meaning | Old equivalent |
|---|---|---|
| `bg` | every cell's background | `bg` |
| `fg` | body text, titles | `fg` |
| `dim` | secondary text: labels, durations, tagline, axis, hint labels | `dim` |
| `accent` | brand, play state, current track, keys `[O]`, elapsed progress | `accent` |
| `accent2` | second accent: knob, `● LIVE`, `● OFFLINE`, active toggles, status marker | `accent2` |
| `rule` | hairlines, outer frame, progress track | **replaces `border`** |
| `surface` | cover tile, help and browser overlays: a darker well | **new** |
| `peak` | spectrum peak caps `▔` | **new** (was `accent2`) |
| `warning` | `⚠ NO AUDIO`, errors, `MUTE` | `warning` |
| `highlight_bg` / `highlight_fg` | selection row, focus chip | same |
| `gradient[6]` | spectrum rows bottom→top; vinyl rows; logo | same |

The card's suggested `art_bg` is not added: the cover tile uses `surface`. That is one role fewer, and the art then matches the overlays.

Values for every theme: §7.3.

---

## 4. Elements: glyph, role, behaviour

Role notation: `fg-role on bg-role`. When no bg role is given, the bg is `bg`. **B** = bold.

### 4.1 Header (row 0, inside the top border)

```
╭─ ◈ R O O C K ─ Your music. Your terminal. Your rules. ──── ▶ PLAYING / ⇄ SHUF / ↻ OFF ─ ● OFFLINE ─╮
```

| Part | Glyphs | Role |
|---|---|---|
| Border, joining `─` | `╭ ─ ╮` | `rule` |
| Brand | ` ◈ R O O C K ` | `accent` **B** |
| Tagline | ` Your music. Your terminal. Your rules. ` (1 `─` before it) | `dim` |
| Play state | `▶ PLAYING` / `❚❚ PAUSED` / `■ STOPPED` | `accent` **B** |
| Separators | ` / ` | `dim` |
| Shuffle | `⇄ SHUF`: shown always; `accent2` when on, `dim` when off | |
| Repeat | `↻ OFF` / `↻ ALL` / `↻ ONE`: `accent2` when not OFF, else `dim` | |
| Audio | `● OFFLINE` (dot `accent2`, word `dim`), after a `─`. If there is no output device: `⚠ NO AUDIO` in `warning` **B** in the same slot. That badge never drops. | |

`VOL` leaves the header. It has one fixed spot at the bottom right of every screen (§4.13).

Right edge: the right group ends 2 cells before `╮` (`… OFFLINE ─╮`).

### 4.2 List rows (queue, library lists)

Layout:
- `▶ ` (current) or 2 spaces.
- The text, cut with `…`.
- The right column, right-aligned to the column edge: duration for tracks, count for groups.
- At least 1 space before the right column.

| State | Text | Right column |
|---|---|---|
| normal | `fg` | `dim` |
| current track (`▶ `) | `accent` **B** | `dim` |
| cursor, list focused | the whole row `highlight_fg on highlight_bg` **B**, full width | same |
| cursor, list unfocused | not shown (as today) | |
| favorite | `♥` replaces the 2-space prefix; `accent` **B** (`▶` wins if the row is also current) | |
| filter/search prompt row | `/ ` in `accent` **B**, query in `fg`, cursor `▏` in `accent` | |

Queue text: `{title} — {artist}`.

Library rows keep their current per-level text:
- groups: `{name} — {artist} ({year})` with the count
- tracks: as in the queue

Empty states (text in `dim`):
- queue: `Queue is empty · press O to open files`
- library: today's text

### 4.3 Sidebar items

| Item | Role |
|---|---|
| active view, the one currently listed (`▸ ` prefix) | `accent` **B** |
| other views | `fg` |
| counts, right-aligned in the cell | `dim` |
| cursor (library focused, Views level) | the whole grid cell `highlight_fg on highlight_bg` **B** |
| `Open file or folder` | `fg` |
| `[O]` | `accent` **B** |

Counts come from the existing library counts. For a count that is not ready yet, show `·` in dim.

### 4.4 Now playing

The cover tile:
- size: `c × 2c` cells, where `c = np_h − 1` (11×22 tall, 5×10 short)
- at the main column's x
- top-aligned
- every tile cell painted `surface`

What goes in the tile:
- If a cover exists and `artwork != off`, render it with `artwork::render` into the tile. Aspect-fit and centre; the tile bg shows around it.
- Otherwise draw the `VINYL` art, centred, rows in `gradient` (as today), on `surface`.
- If `M < 40`, skip the tile and give the text the full width.

Text block:
- x = tile right + 3
- width = `M − 2c − 3`
- top-aligned
- each line cut with `…`

| Line | Tall (`np_h = 12`) | Short (`np_h = 6`) |
|---|---|---|
| 0 | `NOW PLAYING` (`dim`) | `NOW PLAYING` (`dim`) |
| 1 | blank | `♥ Title` |
| 2 | `♥ Title` | `Artist · Album (Year)` (`fg`) |
| 3 | `Artist` (`fg`) | tech line 1 (`dim`) |
| 4 | `Album (Year)` (`dim`) | tech line 2 (`dim`) |
| 5 | blank | — |
| 6–7 | tech lines 1–2 (`dim`) | — |

The title is always `fg` **B**. The `♥ ` prefix is `accent` **B** and appears only for favorites.

Tech line:
- Today's `tech_line` content, e.g. `FLAC · 44.1 kHz · 16-bit · stereo · 1411 kbps`.
- If it is wider than the text block, break at the last ` · ` that fits. Line 2 gets the rest, cut with `…`.

`Track N of M` moves to transport row 2 (`12 / 248`).

Nothing playing:
- line 2 `Nothing playing` (`dim`)
- line 3 `Press O to open files` (`dim`)
- the tile shows the vinyl

### 4.5 Visualizer section

Label row:
- Left: ` {VisMode::label()} ` plus ` / FFT {fft_size}` for Spectrum, Mirror, Circular and Waterfall. Waveform and Oscilloscope get no suffix.
  - focused: chip
  - unfocused: `dim`
- Right-aligned: `● LIVE` in `accent2`, while playing. When paused or stopped: `● IDLE` in `dim`.

Spectrum bars:
- Changes to `bars_up`:
  - Full rows draw `▇` (U+2587), not `█`. This leaves the 1/8-cell gap that makes the AURA segmented look.
  - Partial tops use `EIGHTHS[fill]` with fill 1–7.
  - Colour is **per row**: `theme.grad(r / h)`. That is unchanged, `gradient[0]` at the bottom.
- Peak cap:
  - glyph `▔` (U+2594), role **`peak`** (was `accent2`)
  - drawn in the peak row when that cell is empty (unchanged)
- Empty bar bottom: `▁` in `dim` (unchanged).
- Bar width/spacing: `layout_bars` (1-cell bar + 1-cell gap at normal widths). Unchanged.

Axis: `freq_axis`, unchanged, labels in `dim`.

The other 5 modes keep their drawing. Mirror reuses the bars rules above. Where a mode drew `border`, use `rule`; where it drew peaks, use `peak`.

### 4.6 Transport (2 rows, x = inner)

Row 1:
```
01:42 ━━━━━━━━━━━━━━━●──────────────── 04:03
```

| Part | Glyph | Role |
|---|---|---|
| elapsed | `mm:ss` (or `h:mm:ss`) | `accent` **B** |
| filled track | `━` × knob | `accent` |
| knob | `●` | `accent2` **B** |
| rest of track | `─` | `rule` |
| total | `mm:ss`, or `--:--` if unknown | `dim` |

Bar layout:
- width = `inner_w − len(elapsed) − len(total) − 2`
- knob index = `round(ratio × (bw − 1))`
- 1 space on each side

Row 2:
```
12 / 248                ⏮   ⏸   ⏭
```

- **Left:** `{current+1}` in `fg` **B**, then ` / {len}` in `dim`. Empty queue: `– / 0`.
- **Centre:**
  - `⏮   ⏸   ⏭`, 3 spaces between glyphs, 7 cells wide, starting at `inner_x + (inner_w − 7) / 2`
  - the middle glyph is `⏸` while playing, `▶` when paused or stopped
  - `⏮ ⏭` in `fg`; the middle glyph in `accent` **B**
  - hidden when it would touch the position or the volume readout (§4.13)
- The volume is not part of the transport. It has one fixed spot on every screen (§4.13).

Glyphs:
- U+23EE ⏮, U+23F8 ⏸, U+23ED ⏭ are text-presentation, unicode-width 1.
- Never append VS16.
- They are labels, not buttons: no mouse.

### 4.7 Status row

- `›` in `accent2` **B**, then 1 space, then the message in `fg`, cut with `…`.
- The content is today's `status_text()`: scan progress joined with ` · `, or the app status.
- The old status was all `accent2`. It is now `fg` because long text needs 4.5:1; `accent2` only reaches 3:1 on some themes.

### 4.8 Hint bar (in the bottom border)

```
╰─ [O] Open [SPACE] Play [TAB] Library [/] Search [?] Help [Q] Quit [V] Visualizer ───╯
```

- Starts after `╰─`, with 1 space on each side of the group.
- `[K]` in `accent` **B**, ` Label` in `dim`, 1 space between items.
- The rest of the border is `─` in `rule`.
- `HINTS` and the drop rule are unchanged.

### 4.9 Overlays: help and file browser

- Clear the area, fill it with `surface`, and draw a rounded border in `accent` on `surface`.
- Title: ` HELP · press ? or Esc to close ` in `accent` **B** (browser: its current title).

Help geometry:
- 2 columns when `CONTROLS.len() > inner_h` and W ≥ 100.
  - Overlay = x 1…W−2, full frame interior.
  - Height = `per_col + 2`, centred vertically.
  - Column width `(pw − 5) / 2`. Columns start at `px + 2` and `px + 2 + col_w + 1`.
  - `KEY_W = 21`.
- 1 column otherwise: width `min(56, W − 2)`, centred.
- Section headers (`PLAYBACK`, …) in `dim` **B**.
- Keys in `accent` **B**; descriptions in `fg`, cut with `…`.
- All on `surface`.

File browser: same chrome. Its rows follow §4.2; directories use `accent2`.

### 4.10 Welcome (queue empty, nothing playing)

The main column's now-playing area shows:
- the logo, rows in `gradient` (as today)
- `Press O to open files` (`fg`)
- the tagline (`accent2`)
- `by deroock` (`dim`)

All centred. The visualizer section stays below it, showing the baseline.

### 4.11 Fullscreen status bar (row H−1)

```
 ▶ 01:42 / 04:03  Midnight City — M83                SPECTRUM / FFT 4096  [F] exit  [V] mode
```

- **Left:** state icon + times in `accent` **B**; 2 spaces; `Title — Artist` in `fg`, cut with `…`.
- **Right:**
  - the mode label in `dim`
  - `[F]` and `[V]` in `accent` **B**
  - ` exit `, ` mode ` in `dim`
  - 1 space at the right edge

### 4.12 Too-small message

Unchanged text, in `warning` on `bg`.

### 4.13 Volume readout (every screen)

```
│ › Added 3 songs to queue                                   VOL 70%  │
╰─ [d] Remove [c] Mark … ─────────────────────────────────────────────╯
```

- One spot in every layout (Listening, console, compact, fullscreen): row **H−2**, cells
  **W−10 … W−3** (an 8-cell field, ending 2 cells before the right edge).
- `VOL ` in `dim`, then `70%` in `accent` **B**; muted: `VOL ` + `MUTE` in `warning` **B**.
  The text is left-aligned in the field, so `VOL` never moves at 5%, 70% or 100%.
- The cell before the field and any unused field cells are blank (in fullscreen this breaks
  the rule above the status bar).
- Whatever else shares row H−2 (Listening hints, status row, transport row 1 or 2) stops 1
  cell before the field. Only overlays (help, file browser) may cover it.
- Drawn after the layout, before overlays.

---

## 5. Glyph table

| Use | Glyph | Code point |
|---|---|---|
| Frame corners | `╭ ╮ ╰ ╯` | U+256D–2570 |
| Frame sides, hairlines | `│ ─` | U+2502, U+2500 |
| Full-width rule joins | `├ ┤` | U+251C, U+2524 |
| Brand mark | `◈` | U+25C8 |
| Section focus | chip (colour only) plus REVERSED in mono | — |
| Active nav item | `▸` | U+25B8 |
| Current track | `▶` | U+25B6 |
| Favorite | `♥` | U+2665 |
| Progress filled / track / knob | `━ ─ ●` | U+2501, U+2500, U+25CF |
| Transport | `⏮ ⏸ ⏭ ▶` | U+23EE, U+23F8, U+23ED, U+25B6 |
| Spectrum full cell | `▇` | U+2587 |
| Spectrum partial | `▁▂▃▄▅▆▇` | U+2581–2587 |
| Peak cap | `▔` | U+2594 |
| LIVE / OFFLINE dot | `●` | U+25CF |
| Status marker | `›` | U+203A |
| Truncation | `…` | U+2026 |

All glyphs are single-width in `unicode-width`, so no wide glyphs are introduced.

---

## 6. Colour rules

### 6.1 Element → role (summary)

| Element | fg | bg |
|---|---|---|
| Every cell before drawing | — | `bg` |
| Frame, rules, progress track | `rule` | `bg` |
| Brand, play state, keys, current track, elapsed, filled bar, `70%`, ⏸ | `accent` (**B**) | `bg` |
| Knob, `● LIVE`, `● OFFLINE` dot, shuffle/repeat when on, status `›` | `accent2` | `bg` |
| Titles, rows, artist, track index, status text, ⏮ ⏭ | `fg` | `bg` |
| Tagline, labels, durations, counts, album, tech, axis, hint labels, total time, `/ 248` | `dim` | `bg` |
| Focus chip, cursor row | `highlight_fg` **B** | `highlight_bg` |
| Cover tile, overlays | per content | `surface` |
| Spectrum rows | `gradient[i]` | `bg` |
| Peak caps | `peak` | `bg` |
| `⚠ NO AUDIO`, `MUTE`, errors, too-small | `warning` (**B**) | `bg` |

### 6.2 Contrast policy (asserted by `palette.py`, at truecolor, 256 and 16)

- `fg/bg`, `fg/surface`, `highlight_fg/highlight_bg` ≥ **4.5**: body text and selection.
- `dim/bg`, `dim/surface` ≥ **3.0**: dim text.
- `accent`, `accent2`, `warning` on bg, and `accent` on surface ≥ **3.0**. These roles are only used for **bold, short** labels: keys, badges, single words, the current-track row. Long text never uses them; see the status row, §4.7.
- `peak/bg` ≥ 3.0: a non-text mark that carries meaning.
- `rule/bg` and `gradient[0]/bg` are information only. The hairline target is 1.3–2.6. The progress knob and filled bar carry the progress information, not the track.

### 6.3 Light themes

`gruvbox-light` and `catppuccin-latte`:
- `draw_with_theme` already paints `theme.base()` on the full area first. Keep that as the first draw call in every mode, fullscreen included.
- Every widget that sets a style must set the bg too: `theme.fg(c)` must produce `fg(c).bg(theme.bg)`, never `Color::Reset`.
- Overlays fill `surface`.
- Result: no cell shows the terminal's own background. Test: render each light theme into a `TestBackend` at 110×32 and assert no cell has `bg == Color::Reset`.

---

## 7. Palette, downgrade, contrast

### 7.1 Theme list

The `t` cycle order is `config::THEMES`:

`aura` (**new default**), `cyberpunk`, `matrix`, `dracula`, `sunset`, `monochrome`, `nord`, `gruvbox`, `gruvbox-light`, `catppuccin-mocha`, `catppuccin-macchiato`, `catppuccin-frappe`, `catppuccin-latte`.

`catppuccin` is accepted from config as an **alias of `catppuccin-mocha`**:
- It resolves to mocha on load, with no warning.
- It is not in the cycle.
- After `t`, the saved value is whatever theme is then selected.

`Config::default().theme = "aura"`.

Names: 13 themes + 1 alias = 14 accepted names. The card said "15". Every name it listed is covered.

### 7.2 Downgrade rules (per role)

- **Truecolor:** the values in §7.3.
- **256:** the existing `to_256` (nearest of the xterm 6×6×6 cube vs the grey ramp, per role). Results are in §7.7. Contrast after the downgrade is asserted in §7.5.
- **16:** do **not** nearest-match theme roles. Pastels collapse to Gray and lose the hue. Use the explicit per-theme table in §7.8, which encodes this intent per role:
  - `bg`/`surface`: Black (dark themes) or White (light themes). The surface well vanishes, which is acceptable.
  - `fg`: White on dark, Black on light.
  - `dim`: DarkGray. `rule`: DarkGray on dark, Gray on light.
  - `accent`: the theme's signature hue in its bright form (aura Cyan, cyberpunk LightMagenta, nord Cyan, gruvbox Yellow, …).
  - `accent2`: a second hue, distinct from `accent`.
  - `peak`: a hue different from `gradient[5]`, so caps read against the bar tops.
  - `warning`: a red or yellow family colour, distinct from `accent`.
  - `highlight_bg`: = `accent`, with `highlight_fg` Black. Latte uses Gray/Black and gruvbox-light Red/White.
  - `gradient`: 6 hues walking the theme's ramp, repeats allowed.
- **NO_COLOR / mono:** every colour becomes `Reset`. Hierarchy then comes from modifiers only:
  - `highlight_*` → `REVERSED`; this covers the focus chip and the cursor row
  - `accent`/`warning` text stays **B**
  - `dim` → `DIM` modifier
  - `rule` → plain
  - `peak` → plain `▔`
  - the cover tile `surface` → `Reset`

  This matches today's `Mono` path, with the new roles treated the same way.
- **`monochrome` theme:** uses named greys, so it is the same at every depth.

<!-- palette:begin -->
### 7.3 Palette (truecolor source values)

| theme | bg | fg | dim | accent | accent2 | rule | surface | peak | warning | highlight_bg | highlight_fg | gradient[0..5] |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| **aura** | `#0b0e12` | `#e6e8eb` | `#7d848c` | `#6ee0b8` | `#a6e8c4` | `#2c333b` | `#151d24` | `#dcc48e` | `#f0a35e` | `#6ee0b8` | `#0b0e12` | `#2f6e80` `#3b8a8e` `#4aab9c` `#5ccfa8` `#84dcb7` `#a6e8c4` |
| **cyberpunk** | `#0a0814` | `#e6e6ff` | `#7a6ea6` (was `#6e6496`) | `#ff00c8` | `#00f0ff` | `#2b2150` | `#17122e` | `#00f0ff` | `#ffc800` | `#ff00c8` | `#0a0814` | `#00f0ff` `#00a0ff` `#7850ff` `#c828ff` `#ff00c8` `#ffdc00` |
| **matrix** | `#000a02` | `#b4ffb4` | `#007828` | `#00ff46` | `#96ff96` | `#0a2e14` | `#04180a` | `#96ff96` | `#ffdc00` | `#00ff46` | `#000a02` | `#004614` `#007823` `#00aa32` `#00d741` `#00ff50` `#beffbe` |
| **dracula** | `#282a36` | `#f8f8f2` | `#7b88b8` (was `#6272a4`) | `#ff79c6` | `#8be9fd` | `#44475a` | `#21222c` | `#8be9fd` | `#f1fa8c` | `#44475a` | `#f8f8f2` | `#50fa7b` `#8be9fd` `#bd93f9` `#ff79c6` `#ffb86c` `#ff5555` |
| **sunset** | `#190c1e` | `#ffe6d2` | `#a0687e` (was `#8c5a6e`) | `#ff783c` | `#ffc85a` | `#3d2140` | `#2a1530` | `#ffc85a` | `#ffe678` | `#ff783c` | `#190c1e` | `#50288c` `#a0288c` `#e63c6e` `#ff6e46` `#ffaa3c` `#ffe678` |
| **monochrome** | `Black` | `White` | `DarkGray` | `White` | `Gray` | `DarkGray` | `Black` | `Gray` | `White` | `White` | `Black` | `DarkGray` `DarkGray` `Gray` `Gray` `White` `White` |
| **nord** | `#2e3440` | `#d8dee9` | `#8691a8` (was `#616e88`) | `#88c0d0` | `#81a1c1` | `#434c5e` | `#272c36` | `#81a1c1` | `#ebcb8b` | `#88c0d0` | `#2e3440` | `#5e81ac` `#81a1c1` `#88c0d0` `#8fbcbb` `#a3be8c` `#ebcb8b` |
| **gruvbox** | `#282828` | `#ebdbb2` | `#928374` | `#fe8019` | `#b8bb26` | `#504945` | `#1d2021` | `#b8bb26` | `#fabd2f` | `#fe8019` | `#282828` | `#458588` `#689d6a` `#b8bb26` `#fabd2f` `#fe8019` `#fb4934` |
| **gruvbox-light** | `#fbf1c7` | `#3c3836` | `#7c6f64` | `#af3a03` | `#076678` | `#d5c4a1` | `#f2e5bc` | `#076678` | `#9d0006` | `#af3a03` | `#fbf1c7` | `#076678` `#427b58` `#79740e` `#b57614` `#af3a03` `#9d0006` |
| **catppuccin-mocha** | `#1e1e2e` | `#cdd6f4` | `#7f849c` (was `#6c7086`) | `#cba6f7` | `#89b4fa` | `#45475a` | `#181825` | `#fab387` | `#f38ba8` | `#cba6f7` | `#1e1e2e` | `#89b4fa` `#74c7ec` `#89dceb` `#94e2d5` `#a6e3a1` `#f9e2af` |
| **catppuccin-macchiato** | `#24273a` | `#cad3f5` | `#8087a2` | `#c6a0f6` | `#8aadf4` | `#494d64` | `#1e2030` | `#f5a97f` | `#ed8796` | `#c6a0f6` | `#24273a` | `#8aadf4` `#7dc4e4` `#91d7e3` `#8bd5ca` `#a6da95` `#eed49f` |
| **catppuccin-frappe** | `#303446` | `#c6d0f5` | `#949cbb` | `#ca9ee6` | `#8caaee` | `#51576d` | `#292c3c` | `#ef9f76` | `#e78284` | `#ca9ee6` | `#303446` | `#8caaee` `#85c1dc` `#99d1db` `#81c8be` `#a6d189` `#e5c890` |
| **catppuccin-latte** | `#eff1f5` | `#4c4f69` | `#6c6f85` | `#8839ef` | `#1e66f5` | `#bcc0cc` | `#e6e9ef` | `#e64553` | `#d20f39` | `#ccd0da` | `#4c4f69` | `#1e66f5` `#209fb5` `#04a5e5` `#179299` `#40a02b` `#df8e1d` |
| `catppuccin` | alias → **catppuccin-mocha** (identical values) | | | | | | | | | | | |

### 7.4 Contrast, truecolor (WCAG 2.x ratio; ✗ = fails)

Text pairs must pass: body ≥ 4.5, dim ≥ 3.0. `rule`, `peak`, `grad0` are non-text and listed for information (hairline target 1.3–2.6).

| theme | fg/bg | dim/bg | fg/surface | dim/surface | hl_fg/hl_bg | accent/bg | accent2/bg | warning/bg | accent/surf | peak/bg | rule/bg | grad0/bg |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| aura | 15.76 | 5.11 | 13.87 | 4.50 | 11.99 | 11.99 | 13.78 | 9.31 | 10.56 | 11.36 | 1.51 | 3.37 |
| cyberpunk | 16.19 | 4.36 | 14.73 | 3.96 | 5.75 | 5.75 | 14.09 | 12.78 | 5.24 | 14.09 | 1.36 | 14.09 |
| matrix | 17.14 | 3.56 | 15.70 | 3.26 | 14.74 | 14.74 | 16.32 | 14.83 | 13.50 | 16.32 | 1.35 | 1.81 |
| dracula | 13.36 | 4.11 | 14.81 | 4.55 | 8.59 | 5.97 | 10.29 | 12.74 | 6.62 | 10.29 | 1.56 | 10.38 |
| sunset | 15.73 | 4.29 | 14.02 | 3.83 | 7.19 | 7.19 | 12.28 | 15.14 | 6.41 | 12.28 | 1.34 | 1.82 |
| monochrome | 21.00 | 5.24 | 21.00 | 5.24 | 21.00 | 21.00 | 16.67 | 21.00 | 21.00 | 16.67 | 5.24 | 5.24 |
| nord | 9.25 | 3.94 | 10.36 | 4.42 | 6.24 | 6.24 | 4.64 | 8.00 | 7.00 | 4.64 | 1.45 | 3.10 |
| gruvbox | 10.75 | 4.02 | 11.95 | 4.47 | 5.84 | 5.84 | 7.14 | 8.69 | 6.49 | 7.14 | 1.67 | 3.48 |
| gruvbox-light | 10.22 | 4.29 | 9.23 | 3.87 | 5.40 | 5.40 | 5.82 | 7.60 | 4.87 | 5.82 | 1.51 | 5.82 |
| catppuccin-mocha | 11.34 | 4.44 | 12.14 | 4.75 | 8.07 | 8.07 | 7.79 | 7.08 | 8.64 | 9.27 | 1.80 | 7.79 |
| catppuccin-macchiato | 9.92 | 4.14 | 10.85 | 4.53 | 6.84 | 6.84 | 6.57 | 5.96 | 7.48 | 7.62 | 1.77 | 6.57 |
| catppuccin-frappe | 8.06 | 4.53 | 9.04 | 5.09 | 5.60 | 5.60 | 5.34 | 4.65 | 6.28 | 5.80 | 1.72 | 5.34 |
| catppuccin-latte | 7.06 | 4.37 | 6.57 | 4.06 | 5.17 | 4.79 | 4.34 | 4.80 | 4.45 | 3.48 | 1.61 | 4.34 |

### 7.5 Contrast after 256-colour downgrade (`to_256`)

| theme | fg/bg | dim/bg | fg/surface | dim/surface | hl_fg/hl_bg | accent/bg | accent2/bg | warning/bg | accent/surf | peak/bg | rule/bg | grad0/bg |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| aura | 14.73 | 5.21 | 13.40 | 4.74 | 10.55 | 10.55 | 12.06 | 10.30 | 9.60 | 12.45 | 1.42 | 2.66 |
| cyberpunk | 17.26 | 4.09 | 14.69 | 3.48 | 5.94 | 5.94 | 15.97 | 14.28 | 5.06 | 15.97 | 1.52 | 15.97 |
| matrix | 17.75 | 4.47 | 16.92 | 4.26 | 15.47 | 15.47 | 16.68 | 14.97 | 14.75 | 16.68 | 1.23 | 2.64 |
| dracula | 11.38 | 3.84 | 13.04 | 4.41 | 7.17 | 6.10 | 8.29 | 12.51 | 6.99 | 8.29 | 1.59 | 10.14 |
| sunset | 14.23 | 4.29 | 11.50 | 3.47 | 7.92 | 7.92 | 13.50 | 13.67 | 6.40 | 13.50 | 1.42 | 1.64 |
| monochrome | 21.00 | 5.24 | 21.00 | 5.24 | 21.00 | 21.00 | 16.67 | 21.00 | 21.00 | 16.67 | 5.24 | 5.24 |
| nord | 8.95 | 3.31 | 10.38 | 3.84 | 4.95 | 4.95 | 4.76 | 7.56 | 5.75 | 4.76 | 1.37 | 3.02 |
| gruvbox | 10.25 | 3.83 | 11.55 | 4.32 | 6.28 | 6.28 | 6.45 | 8.20 | 7.07 | 6.45 | 1.82 | 3.82 |
| gruvbox-light | 11.12 | 5.14 | 8.44 | 3.90 | 4.61 | 4.61 | 6.88 | 7.28 | 3.50 | 6.88 | 1.44 | 6.88 |
| catppuccin-mocha | 10.85 | 4.41 | 12.22 | 4.96 | 8.26 | 8.26 | 6.92 | 6.73 | 9.30 | 8.46 | 1.82 | 6.92 |
| catppuccin-macchiato | 9.46 | 3.84 | 10.85 | 4.41 | 7.21 | 7.21 | 6.04 | 5.70 | 8.26 | 7.37 | 1.86 | 6.04 |
| catppuccin-frappe | 8.15 | 4.76 | 9.46 | 5.52 | 5.96 | 5.96 | 5.20 | 4.17 | 6.91 | 6.36 | 1.78 | 5.20 |
| catppuccin-latte | 6.13 | 3.91 | 6.13 | 3.91 | 4.61 | 3.54 | 4.44 | 4.46 | 3.54 | 3.18 | 1.47 | 4.44 |

### 7.6 Contrast after 16-colour downgrade (xterm default RGB; real palettes vary)

| theme | fg/bg | dim/bg | fg/surface | dim/surface | hl_fg/hl_bg | accent/bg | accent2/bg | warning/bg | accent/surf | peak/bg | rule/bg | grad0/bg |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| aura | 21.00 | 5.24 | 21.00 | 5.24 | 10.61 | 10.61 | 16.75 | 5.25 | 10.61 | 12.33 | 5.24 | 2.23 |
| cyberpunk | 21.00 | 5.24 | 21.00 | 5.24 | 6.70 | 6.70 | 16.75 | 12.33 | 6.70 | 16.75 | 5.24 | 16.75 |
| matrix | 21.00 | 5.24 | 21.00 | 5.24 | 15.30 | 15.30 | 9.73 | 19.56 | 15.30 | 21.00 | 5.24 | 5.24 |
| dracula | 21.00 | 5.24 | 21.00 | 5.24 | 6.70 | 6.70 | 16.75 | 19.56 | 6.70 | 16.75 | 5.24 | 15.30 |
| sunset | 21.00 | 5.24 | 21.00 | 5.24 | 5.25 | 5.25 | 12.33 | 19.56 | 5.25 | 12.33 | 5.24 | 4.48 |
| monochrome | 21.00 | 5.24 | 21.00 | 5.24 | 21.00 | 21.00 | 16.67 | 21.00 | 21.00 | 16.67 | 5.24 | 5.24 |
| nord | 21.00 | 5.24 | 21.00 | 5.24 | 10.61 | 10.61 | 4.43 | 12.33 | 10.61 | 4.43 | 5.24 | 2.23 |
| gruvbox | 21.00 | 5.24 | 21.00 | 5.24 | 12.33 | 12.33 | 9.73 | 5.25 | 12.33 | 9.73 | 5.24 | 2.23 |
| gruvbox-light | 21.00 | 4.00 | 21.00 | 4.00 | 5.84 | 5.84 | 9.40 | 4.69 | 5.84 | 9.40 | 1.26 | 9.40 |
| catppuccin-mocha | 21.00 | 5.24 | 21.00 | 5.24 | 6.70 | 6.70 | 4.43 | 5.25 | 6.70 | 5.25 | 5.24 | 4.43 |
| catppuccin-macchiato | 21.00 | 5.24 | 21.00 | 5.24 | 6.70 | 6.70 | 4.43 | 5.25 | 6.70 | 5.25 | 5.24 | 4.43 |
| catppuccin-frappe | 21.00 | 5.24 | 21.00 | 5.24 | 6.70 | 6.70 | 4.43 | 5.25 | 6.70 | 5.25 | 5.24 | 4.43 |
| catppuccin-latte | 21.00 | 4.00 | 21.00 | 4.00 | 16.67 | 4.69 | 9.40 | 5.84 | 4.69 | 5.84 | 1.26 | 9.40 |

### 7.7 256-colour indices (`to_256` output)

| theme | bg | fg | dim | accent | accent2 | rule | surface | peak | warning | highlight_bg | highlight_fg | gradient |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| aura | 233 | 254 | 102 | 79 | 152 | 236 | 234 | 186 | 215 | 79 | 233 | 24 66 73 79 115 152 |
| cyberpunk | 232 | 255 | 97 | 200 | 51 | 236 | 234 | 51 | 220 | 200 | 232 | 51 39 99 165 200 220 |
| matrix | 16 | 157 | 28 | 47 | 120 | 234 | 232 | 120 | 220 | 47 | 16 | 22 28 35 41 47 157 |
| dracula | 236 | 255 | 103 | 212 | 117 | 239 | 235 | 117 | 228 | 239 | 255 | 84 117 141 212 215 203 |
| sunset | 233 | 224 | 132 | 209 | 221 | 236 | 235 | 221 | 222 | 209 | 233 | 54 126 167 203 215 222 |
| monochrome | 0 | 15 | 8 | 15 | 7 | 8 | 0 | 7 | 15 | 15 | 0 | 8 8 7 7 15 15 |
| nord | 237 | 254 | 103 | 110 | 109 | 239 | 236 | 109 | 186 | 110 | 237 | 67 109 110 109 144 186 |
| gruvbox | 235 | 187 | 244 | 208 | 142 | 239 | 234 | 142 | 214 | 208 | 235 | 66 71 142 214 208 203 |
| gruvbox-light | 230 | 237 | 242 | 130 | 24 | 187 | 223 | 24 | 124 | 130 | 230 | 24 65 100 136 130 124 |
| catppuccin-mocha | 235 | 189 | 103 | 183 | 111 | 239 | 234 | 216 | 211 | 183 | 235 | 111 117 116 116 151 223 |
| catppuccin-macchiato | 236 | 189 | 103 | 183 | 111 | 240 | 235 | 216 | 210 | 183 | 236 | 111 116 116 116 150 223 |
| catppuccin-frappe | 237 | 189 | 109 | 182 | 111 | 59 | 236 | 216 | 174 | 182 | 237 | 111 110 116 115 150 186 |
| catppuccin-latte | 255 | 240 | 243 | 99 | 27 | 251 | 255 | 167 | 161 | 252 | 240 | 27 37 38 30 70 172 |

### 7.8 16-colour result per role (§7.2 rules applied)

| theme | bg | fg | dim | accent | accent2 | rule | surface | peak | warning | highlight_bg | highlight_fg | gradient |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| aura | Black | White | DarkGray | Cyan | LightCyan | DarkGray | Black | Yellow | LightRed | Cyan | Black | Blue Cyan Cyan Green LightGreen LightCyan |
| cyberpunk | Black | White | DarkGray | LightMagenta | LightCyan | DarkGray | Black | LightCyan | Yellow | LightMagenta | Black | LightCyan Cyan LightBlue Magenta LightMagenta LightYellow |
| matrix | Black | White | DarkGray | LightGreen | Green | DarkGray | Black | White | LightYellow | LightGreen | Black | DarkGray Green Green Green LightGreen White |
| dracula | Black | White | DarkGray | LightMagenta | LightCyan | DarkGray | Black | LightCyan | LightYellow | LightMagenta | Black | LightGreen LightCyan LightBlue LightMagenta Yellow LightRed |
| sunset | Black | White | DarkGray | LightRed | Yellow | DarkGray | Black | Yellow | LightYellow | LightRed | Black | Magenta Magenta LightRed LightRed Yellow LightYellow |
| monochrome | Black | White | DarkGray | White | Gray | DarkGray | Black | Gray | White | White | Black | DarkGray DarkGray Gray Gray White White |
| nord | Black | White | DarkGray | Cyan | LightBlue | DarkGray | Black | LightBlue | Yellow | Cyan | Black | Blue LightBlue Cyan Cyan Green Yellow |
| gruvbox | Black | White | DarkGray | Yellow | Green | DarkGray | Black | Green | LightRed | Yellow | Black | Blue Cyan Green Yellow LightRed Red |
| gruvbox-light | White | Black | DarkGray | Red | Blue | Gray | White | Blue | Magenta | Red | White | Blue Cyan Green Yellow Red Magenta |
| catppuccin-mocha | Black | White | DarkGray | LightMagenta | LightBlue | DarkGray | Black | LightRed | LightRed | LightMagenta | Black | LightBlue LightBlue LightCyan Cyan LightGreen LightYellow |
| catppuccin-macchiato | Black | White | DarkGray | LightMagenta | LightBlue | DarkGray | Black | LightRed | LightRed | LightMagenta | Black | LightBlue LightBlue LightCyan Cyan LightGreen LightYellow |
| catppuccin-frappe | Black | White | DarkGray | LightMagenta | LightBlue | DarkGray | Black | LightRed | LightRed | LightMagenta | Black | LightBlue LightBlue LightCyan Cyan LightGreen LightYellow |
| catppuccin-latte | White | Black | DarkGray | Magenta | Blue | Gray | White | Red | Red | Gray | Black | Blue Cyan Cyan Cyan Green Yellow |
<!-- palette:end -->

---

## 8. Old → new mapping (every current screen element)

| Old element (current UI) | New |
|---|---|
| Rounded panel `Block`s (QUEUE, LIBRARY, NOW PLAYING, SPECTRUM, foot box) | Removed. One rounded outer frame plus `─` rules (§2) |
| `panel()` focused border in accent | Section label chip (§1.2, §5) |
| Panel titles ` QUEUE · 12 ` in accent2/accent **B** | Section label: dim, or a chip when focused |
| Header row ` R O O C K ` + tagline | Inside the top border, `◈ R O O C K` + tagline (§4.1) |
| Header `▶ PLAYING  ⇄ SHUF  ↻ OFF` | Same badges, ` / `-separated, right side of the top border |
| Header `VOL 70%` | Fixed spot, row H−2 at the right (§4.13) |
| Header `⚠ NO AUDIO` | Same text, in the OFFLINE slot, never dropped |
| — | New `● OFFLINE` badge (dot `accent2`) |
| Left column QUEUE 40/50/56% | Fixed `L` = 37/28, or half when library focused (§2.2) |
| LIBRARY panel when focused (Views list) | Sidebar grid when W ≥ 96, else the plain list in the left column |
| Library breadcrumb `LIBRARY › Albums › x` | Left-column section label (chip) |
| Library sort indicator | Right-aligned dim text on the section label row |
| Library search prompt `/ ` | Unchanged; first row of the list section |
| NOW PLAYING half-block cover, `box_w = 2h` | `surface` tile `c × 2c` (§4.4) |
| VINYL placeholder in gradient | Same, centred in the tile |
| Title line (♥ prefix, fg **B**) | Same, plus `NOW PLAYING` dim label above |
| Artist · Album (Year) in accent2 | Tall: artist `fg` and album (year) `dim` on separate lines. Short: one `fg` line. |
| Tech line (dim) | Same, wraps to 2 lines at ` · ` |
| `▶ Track 2 of 12` | Transport row 2 right `12 / 248` |
| SPECTRUM panel title + `● LIVE` | Label row `SPECTRUM / FFT 4096 … ● LIVE` (§4.5) |
| Spectrum `█` bars, per-height gradient | `▇` bars (segmented), same per-row gradient |
| Peak `▔` in accent2 | `▔` in `peak` |
| Frequency axis | Unchanged |
| Foot box status line (accent2) | Status row `› msg` (§4.7) |
| Foot progress `▶ 00:01 ━━●── 00:02   VOL 70%` | Transport rows 1–2 (§4.6); the volume has its own spot (§4.13). The state icon moves to the ⏸/▶ glyph. |
| Foot hint line `[O] Open …` | In the bottom border (§4.8) |
| Compact header / status / progress / list / vis / hints | §2.5 |
| Fullscreen vis + bar `▶ pos / dur  title … MODE  [F] exit  [V] mode` | Same content, with a rule above it (§2.7, §4.11) |
| Help overlay (accent border, base bg) | Accent border on `surface`, full-interior width, KEY_W 21 (§4.9) |
| File browser overlay | Same chrome as help (§4.9) |
| Welcome logo + `Press O…` + tagline + `by deroock` | Main column top (§4.10) |
| Too-small message | Unchanged |
| Theme field `border` | Renamed to `rule`. New fields `surface`, `peak`. |
| Default theme `cyberpunk` | `aura` |

---

## 9. Mockups

| File | Shows |
|---|---|
| `mockups/110x32_main_playing.txt` | Full layout with sidebar, queue focused, playing |
| `mockups/110x32_library_focused.txt` | Library focused at the Groups level (Albums); 52/52 split |
| `mockups/110x32_visualizer_focused.txt` | Tab focus on the visualizer (label chip) |
| `mockups/110x32_fullscreen_visualizer.txt` | `f` |
| `mockups/110x32_help.txt` | `?` over the main screen |
| `mockups/80x24_main_playing.txt` | No sidebar, short now playing, 7th hint dropped |
| `mockups/80x24_library_focused.txt` | Views list in the left column |
| `mockups/50x15_compact.txt` | Compact |
| `mockup.html` | The 110×32 screens coloured by role, with a switcher for all 13 themes and the alias |

The `.txt` files hold characters only. Colour, bold and chips are defined by §4 and §6 and shown in `mockup.html`. Pad characters, such as the spaces inside a chip, are significant.

## 10. Implementation checks

- `TestBackend` at 110×32, 80×24 and 50×15, for `aura` and one light theme:
  - assert the frame corners (`╭` at (0,0), `╯` at (W−1,H−1))
  - assert the `◈ R O O C K` brand
  - assert the `▔` peak style fg = `peak`
  - assert no `Color::Reset` bg in light themes
  - assert the transport `12 / ` text
- `palette.py` values copied into `theme.rs` exactly. A unit test asserts `fg/bg ≥ 4.5` and `dim/bg ≥ 3.0` per theme, a port of `ratio()`.
- `catppuccin` alias: `Config` with `theme = "catppuccin"` loads with no warning and draws as mocha.
