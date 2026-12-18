#!/usr/bin/env python3
"""Generate docs/design/mockups/*.txt and docs/design/mockup.html from one cell model.

Run: python3 docs/design/mockups.py
Every cell is (char, fg role, bg role, bold). Roles are the Theme fields in UI_SPEC §3,
so the .txt files and the HTML preview cannot drift apart. Stdlib only; imports palette.py.
The geometry here IS the spec (UI_SPEC §2): change both together.
"""

import html
import math
import pathlib
import re

import palette

HERE = pathlib.Path(__file__).parent
ROOT = HERE.parent.parent
OUT = HERE / "mockups"

# ---- demo data (illustrative; the app shows real tags) ---------------------------
QUEUE = [
    ("Oblivion", "Grimes", "4:11"), ("Teardrop", "Massive Attack", "5:29"),
    ("Windowlicker", "Aphex Twin", "6:07"), ("Archangel", "Burial", "3:58"),
    ("Kiara", "Bonobo", "3:50"), ("Strobe", "deadmau5", "10:37"),
    ("Innerbloom", "RÜFÜS DU SOL", "9:38"), ("Opus", "Eric Prydz", "9:03"),
    ("Gooey", "Glass Animals", "4:49"), ("Intro", "The xx", "2:07"),
    ("Reunion", "M83", "3:55"), ("Midnight City", "M83", "4:03"),
    ("Wait", "M83", "5:43"), ("Nightcall", "Kavinsky", "4:19"),
    ("Genesis", "Justice", "3:54"), ("Svefn-g-englar", "Sigur Rós", "10:04"),
    ("Roygbiv", "Boards of Canada", "2:31"), ("Pyramid Song", "Radiohead", "4:49"),
]
CUR = 11          # Midnight City (0-based) -> "12 / 248"
CURSOR = 13       # queue cursor (Nightcall)
TOTAL = 248
VIEWS = [("All tracks", 248), ("Albums", 16), ("Artists", 17), ("Genres", 9),
         ("Folders", 6), ("Favorites", 14), ("Recent", 30), ("Playlists", 3)]
ALBUMS = [("Dead Cities, Red Seas & Lost Ghosts", "M83", 2003, 10),
          ("Hurry Up, We're Dreaming", "M83", 2011, 22),
          ("Junk", "M83", 2016, 15), ("Mezzanine", "Massive Attack", 1998, 11),
          ("Untrue", "Burial", 2007, 13), ("Black Sands", "Bonobo", 2010, 12),
          ("For Ever", "Jungle", 2018, 13), ("Visions", "Grimes", 2012, 13),
          ("Random Access Memories", "Daft Punk", 2013, 13),
          ("In Rainbows", "Radiohead", 2007, 10), ("Cross", "Justice", 2007, 12),
          ("OutRun", "Kavinsky", 2013, 13), ("xx", "The xx", 2009, 11),
          ("Ágætis byrjun", "Sigur Rós", 1999, 10), ("Bloom", "RÜFÜS DU SOL", 2016, 12),
          ("Music Has the Right to Children", "Boards of Canada", 1998, 17)]
TITLE, ARTIST, ALBUM, YEAR = "Midnight City", "M83", "Hurry Up, We're Dreaming", 2011
TECH = "FLAC · 44.1 kHz · 16-bit · stereo · 1411 kbps"
POS, DUR = 102, 243   # 01:42 / 04:03
STATUS = "Restored queue (248 tracks)"
HINTS = [("O", "Open"), ("SPACE", "Play"), ("TAB", "Library"), ("/", "Search"),
         ("?", "Help"), ("Q", "Quit"), ("V", "Visualizer")]
RAMP = " .:-=+*#%@"
EIGHTHS = " ▁▂▃▄▅▆▇"


def mmss(s):
    return f"{s // 60:02}:{s % 60:02}"


def help_controls():
    src = (ROOT / "src/ui/help.rs").read_text()
    body = src[src.index("CONTROLS"):src.index("];")]
    return [(bytes(k, "utf-8").decode("unicode_escape").encode("latin-1").decode("utf-8"), d)
            for k, d in re.findall(r'\("((?:[^"\\]|\\.)*)",\s*"((?:[^"\\]|\\.)*)"\)', body)]


# ---- canvas ------------------------------------------------------------------------
class Canvas:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.c = [[[" ", "fg", "bg", False] for _ in range(w)] for _ in range(h)]

    def put(self, x, y, s, fg="fg", bg=None, bold=False):
        for i, ch in enumerate(s):
            if 0 <= x + i < self.w and 0 <= y < self.h:
                cell = self.c[y][x + i]
                cell[0], cell[1], cell[3] = ch, fg, bold
                if bg:
                    cell[2] = bg
        return x + len(s)

    def fill(self, x0, y0, x1, y1, bg):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                self.c[y][x] = [" ", "fg", bg, False]

    def hline(self, x0, x1, y, fg="rule", ch="─"):
        self.put(x0, y, ch * (x1 - x0 + 1), fg)

    def text(self):
        return "\n".join("".join(c[0] for c in row).rstrip() for row in self.c) + "\n"


def fit(s, w):
    return s if len(s) <= w else (s[:max(w - 1, 0)] + "…" if w > 0 else "")


# ---- shared pieces (UI_SPEC §4) ----------------------------------------------------
def frame_top(cv, y, badges_on=True):
    """Row 0: rounded top border carrying wordmark, tagline and state badges (§4.1)."""
    w = cv.w
    cv.put(0, y, "╭" + "─" * (w - 2) + "╮", "rule")
    brand = " ◈ R O O C K "
    tag = " Your music. Your terminal. Your rules. "
    badges = [[("▶ PLAYING", "accent", True)],
              [("⇄ SHUF", "accent2", False)],
              [("↻ OFF", "dim", False)],
              [("●", "accent2", False), (" OFFLINE", "dim", False)]]
    drop = ["offline", "tag", "repeat", "shuffle"]
    show = {"offline": True, "tag": True, "repeat": True, "shuffle": True}

    def right_len():
        n = [badges[0]] + ([badges[1]] if show["shuffle"] else []) + \
            ([badges[2]] if show["repeat"] else [])
        s = 2 + sum(len(p) for b in n for p, _, _ in b) + 3 * (len(n) - 1)
        if show["offline"]:
            s += 1 + 2 + 9
        return s + 2

    def total():
        return 2 + len(brand) + (1 + len(tag) if show["tag"] else 0) + 1 + right_len()

    for d in drop:
        if total() <= w:
            break
        show[d] = False
    x = cv.put(2, y, brand, "accent", bold=True)
    if show["tag"]:
        x = cv.put(x + 1, y, tag, "dim")
    # right side, built right-to-left: "─╮" end, then " ● OFFLINE ", "─", " state / … "
    parts = [badges[0]] + ([badges[1]] if show["shuffle"] else []) + \
        ([badges[2]] if show["repeat"] else [])
    seq = [(" ", "dim", False)]
    for i, b in enumerate(parts):
        if i:
            seq.append((" / ", "dim", False))
        seq += b
    seq.append((" ", "dim", False))
    if show["offline"]:
        seq += [("─", "rule", False), (" ", "dim", False)] + badges[3] + [(" ", "dim", False)]
    x = w - 2 - sum(len(p) for p, _, _ in seq)
    for p, r, b in seq:
        x = cv.put(x, y, p, r, bold=b)


def frame_sides(cv, y0, y1):
    for y in range(y0, y1 + 1):
        cv.put(0, y, "│", "rule")
        cv.put(cv.w - 1, y, "│", "rule")


def full_rule(cv, y):
    cv.put(0, y, "├" + "─" * (cv.w - 2) + "┤", "rule")


def frame_bottom_hints(cv, y):
    w = cv.w
    cv.put(0, y, "╰" + "─" * (w - 2) + "╯", "rule")
    hints = list(HINTS)
    while hints and 3 + sum(len(k) + 3 + len(l) for k, l in hints) + len(hints) - 1 + 2 > w:
        hints.pop()
    x = cv.put(2, y, " ", "dim")
    for i, (k, l) in enumerate(hints):
        if i:
            x = cv.put(x, y, " ", "dim")
        x = cv.put(x, y, f"[{k}]", "accent", bold=True)
        x = cv.put(x, y, f" {l}", "dim")
    cv.put(x, y, " ", "dim")


def status_row(cv, x, y, w):
    """`›` marker in accent2 (bold), message in fg (§4.7)."""
    cv.put(x, y, "›", "accent2", bold=True)
    cv.put(x + 2, y, fit(STATUS, w - 2), "fg")


def section_label(cv, x, y, w, label, focused, right=None, right_role="dim"):
    """Focused: label is a chip in highlight colours (REVERSED in mono). Unfocused: dim."""
    s = fit(f" {label} ", w)
    if focused:
        cv.put(x, y, s, "highlight_fg", "highlight_bg", bold=True)
    else:
        cv.put(x, y, s, "dim")
    if right:
        r = [(p, ro) for p, ro in right] if isinstance(right, list) else [(right, right_role)]
        n = sum(len(p) for p, _ in r)
        xx = x + w - n
        for p, ro in r:
            xx = cv.put(xx, y, p, ro)


def transport(cv, y, x0, x1, playing=True):
    """Two rows (§4.6)."""
    w = x1 - x0 + 1
    t0, t1 = mmss(POS), mmss(DUR)
    x = cv.put(x0, y, t0, "accent", bold=True) + 1
    bw = w - len(t0) - len(t1) - 2
    knob = round(POS / DUR * (bw - 1))
    for i in range(bw):
        if i < knob:
            cv.put(x + i, y, "━", "accent")
        elif i == knob:
            cv.put(x + i, y, "●", "accent2", bold=True)
        else:
            cv.put(x + i, y, "─", "rule")
    cv.put(x1 - len(t1) + 1, y, t1, "dim")
    y += 1
    x = cv.put(x0, y, "VOL ", "dim")
    cv.put(x, y, "70%", "accent", bold=True)
    icons = [("⏮", "fg", False), ("   ", "dim", False),
             ("⏸" if playing else "▶", "accent", True), ("   ", "dim", False), ("⏭", "fg", False)]
    xc = x0 + (w - 7) // 2
    for s, r, b in icons:
        xc = cv.put(xc, y, s, r, bold=b)
    idx, tot = str(CUR + 1), f" / {TOTAL}"
    cv.put(x1 - len(tot) - len(idx) + 1, y, idx, "fg", bold=True)
    cv.put(x1 - len(tot) + 1, y, tot, "dim")


def queue_rows(cv, x, y0, w, n, focused):
    off = max(0, min(CURSOR - n + 1, len(QUEUE) - n)) if CURSOR >= n else 0
    for r in range(n):
        i = off + r
        if i >= len(QUEUE):
            break
        t, a, d = QUEUE[i]
        cur, sel = i == CUR, i == CURSOR
        text = fit(f"{t} — {a}", w - 3 - len(d))
        line = ("▶ " if cur else "  ") + text
        line = line + " " * (w - len(line) - len(d)) + d
        y = y0 + r
        if sel and focused:
            cv.put(x, y, line, "highlight_fg", "highlight_bg", bold=True)
            continue
        cv.put(x, y, line[:-len(d)], "accent" if cur else "fg", bold=cur)
        cv.put(x + w - len(d), y, d, "dim")


def sidebar(cv, x, y, w, focused_root, active=0, cursor=0):
    """LIBRARY grid (2 columns, column-major) + FILESYSTEM (§4.3). 7 rows."""
    section_label(cv, x, y, w, "LIBRARY", focused_root)
    cw = w // 2
    for i, (name, n) in enumerate(VIEWS):
        col, row = divmod(i, 4)
        cx, cy = x + col * cw, y + 1 + row
        cellw = cw - 1 if col == 0 else w - cw
        is_act, is_cur = i == active, focused_root and i == cursor
        label = ("▸ " if is_act else "  ") + name
        cnt = str(n)
        s = label + " " * max(1, cellw - len(label) - len(cnt)) + cnt
        if is_cur:
            cv.put(cx, cy, s, "highlight_fg", "highlight_bg", bold=True)
        else:
            cv.put(cx, cy, label, "accent" if is_act else "fg", bold=is_act)
            cv.put(cx + cellw - len(cnt), cy, cnt, "dim")
    section_label(cv, x, y + 5, w, "FILESYSTEM", False)
    cv.put(x, y + 6, "  Open file or folder", "fg")
    cv.put(x + w - 3, y + 6, "[O]", "accent", bold=True)


def cover(cv, x, y, h):
    """Square tile: h rows x 2h cols, `surface` bg; ASCII burst like ArtMode::Ascii."""
    w = 2 * h
    cv.fill(x, y, x + w - 1, y + h - 1, "surface")
    cx, cy = (w - 1) / 2, (h - 1) / 2
    for j in range(h):
        for i in range(w):
            dx, dy = (i - cx) / (w / 2), (j - cy) / (h / 2)
            r = math.hypot(dx, dy)
            a = math.atan2(dy, dx)
            v = max(0.0, 1 - r) * (0.55 + 0.45 * math.cos(10 * a)) + 0.25 * max(0, 0.35 - r)
            ch = RAMP[min(len(RAMP) - 1, int(v * 1.6 * (len(RAMP) - 1)))]
            cv.put(x + i, y + j, ch, "fg" if v > 0.45 else "dim", "surface")
    cv.put(x + w // 2 - 1, y + h // 2, "●", "accent", "surface", bold=True)


def now_playing(cv, x, y, w, h):
    """§4.4: tall (h>=12) or short (h=6)."""
    ch = h - 1 if h >= 12 else 5
    cover(cv, x, y, ch)
    tx = x + 2 * ch + 3
    tw = w - (tx - x)
    lines = []
    tech1, tech2 = TECH, ""
    if len(TECH) > tw:
        cut = TECH.rfind(" · ", 0, tw)
        tech1, tech2 = TECH[:cut], TECH[cut + 3:]
    if h >= 12:
        lines = [("NOW PLAYING", "dim", False), None, ("♥ " + TITLE, "fg", True),
                 (ARTIST, "fg", False), (f"{ALBUM} ({YEAR})", "dim", False), None,
                 (tech1, "dim", False), (tech2, "dim", False)]
    else:
        lines = [("NOW PLAYING", "dim", False), ("♥ " + TITLE, "fg", True),
                 (f"{ARTIST} · {ALBUM} ({YEAR})", "fg", False),
                 (tech1, "dim", False), (tech2, "dim", False)]
    for i, l in enumerate(lines):
        if l and l[0]:
            s, r, b = l
            if s.startswith("♥ "):
                cv.put(tx, y + i, "♥", "accent", bold=True)
                cv.put(tx + 2, y + i, fit(s[2:], tw - 2), r, bold=b)
            else:
                cv.put(tx, y + i, fit(s, tw), r, bold=b)


def spectrum(cv, x, y, w, h, focused, label=True, bands=64):
    """§4.5: label row, bars (segmented ▇, per-row gradient, ▀ peak caps), axis row."""
    if label:
        section_label(cv, x, y, w, "SPECTRUM / FFT 4096", focused,
                      right=[("●", "accent2"), (" LIVE", "accent2")])
        y, h = y + 1, h - 1
    bh = h - 1
    n = min(bands, w // 2)
    for i in range(n):
        f = i / max(n - 1, 1)
        lvl = 0.95 * math.exp(-2.2 * f) * (0.65 + 0.35 * math.sin(i * 1.3) ** 2) \
            + 0.18 * math.exp(-((f - 0.45) / 0.12) ** 2) + 0.04
        lvl = min(lvl, 0.97)
        pk = min(1.0, lvl + 0.04 + 0.03 * (i % 3))
        e = round(lvl * bh * 8)
        bx = x + 2 * i
        full, part = divmod(e, 8)
        for r in range(bh):
            yy = y + bh - 1 - r
            role = f"g{min(5, int(r / bh * 6))}"
            if r < full:
                cv.put(bx, yy, "▇", role)
            elif r == full and part:
                cv.put(bx, yy, EIGHTHS[part], role)
            elif r == 0:
                cv.put(bx, yy, "▁", "dim")
        top = full if part else full - 1
        pr = math.ceil(pk * bh) - 1
        if pr > top and pr < bh:
            cv.put(bx, y + bh - 1 - pr, "▔", "peak")
    axis(cv, x, y + bh, w)


def axis(cv, x, y, w):
    """Log-frequency labels; placed in priority order, skipping any that would touch."""
    labels = [(20, "20Hz"), (20000, "20kHz"), (1000, "1kHz"), (250, "250"), (5000, "5k"),
              (100, "100"), (2500, "2.5k"), (500, "500")]
    lo, hi = math.log(20), math.log(20000)
    used = []
    for f, s in labels:
        p = round((math.log(f) - lo) / (hi - lo) * (w - 1))
        p = 0 if f == 20 else w - len(s) if f == 20000 else min(max(p - len(s) // 2, 0), w - len(s))
        if all(p + len(s) + 1 < a or p > b + 1 for a, b in used):
            cv.put(x + p, y, s, "dim")
            used.append((p, p + len(s) - 1))


# ---- screens ------------------------------------------------------------------------
def full(w, h, focus="queue", lib_level="views"):
    """Full layout (W>=80, H>=20). focus: queue | vis | library."""
    cv = Canvas(w, h)
    frame_top(cv, 0)
    body0, body1 = 1, h - 7           # body rows
    frame_sides(cv, 1, h - 2)
    full_rule(cv, h - 6)
    transport(cv, h - 5, 2, w - 3)
    full_rule(cv, h - 3)
    status_row(cv, 2, h - 2, w - 4)
    frame_bottom_hints(cv, h - 1)
    inner_x0, inner_x1 = 2, w - 3
    inner = inner_x1 - inner_x0 + 1
    lib = focus == "library"
    lw = (inner - 2) // 2 if lib else (37 if w >= 96 else 28)
    lx = inner_x0
    mx = lx + lw + 2
    mw = inner_x1 - mx + 1
    body_h = body1 - body0 + 1
    nav = w >= 96 and body_h >= 20
    # left column
    y = body0
    if nav:
        sidebar(cv, lx, y, lw, lib and lib_level == "views", active=1 if lib_level != "views" else 0,
                cursor=1)
        cv.hline(lx, lx + lw - 1, y + 7)
        y += 8
    if lib and lib_level != "views":
        n = body1 - y
        section_label(cv, lx, y, lw, f"LIBRARY › Albums · {len(ALBUMS)}", True,
                      right="by Title", right_role="dim")
        for r, (a, ar, yr, k) in enumerate(ALBUMS[:n]):
            s = fit(f"{a} — {ar} ({yr})", lw - 5)
            line = "  " + s
            line += " " * (lw - len(line) - len(str(k))) + str(k)
            if r == 1:
                cv.put(lx, y + 1 + r, line, "highlight_fg", "highlight_bg", bold=True)
            else:
                cv.put(lx, y + 1 + r, line[:-len(str(k))], "fg")
                cv.put(lx + lw - len(str(k)), y + 1 + r, str(k), "dim")
    elif lib and not nav:
        section_label(cv, lx, y, lw, "LIBRARY", True)
        for r, (name, n) in enumerate(VIEWS):
            line = "  " + name
            line += " " * (lw - len(line) - len(str(n))) + str(n)
            if r == 0:
                cv.put(lx, y + 1 + r, line, "highlight_fg", "highlight_bg", bold=True)
            else:
                cv.put(lx, y + 1 + r, line[:-len(str(n))], "fg")
                cv.put(lx + lw - len(str(n)), y + 1 + r, str(n), "dim")
    else:
        section_label(cv, lx, y, lw, f"QUEUE · {TOTAL}", focus == "queue")
        queue_rows(cv, lx, y + 1, lw, body1 - y, focus == "queue")
    # main column
    np_h = 12 if body_h >= 22 else 6
    now_playing(cv, mx, body0, mw, np_h)
    cv.hline(mx, inner_x1, body0 + np_h)
    spectrum(cv, mx, body0 + np_h + 1, mw, body1 - body0 - np_h, focus == "vis")
    return cv


def compact(w, h):
    cv = Canvas(w, h)
    frame_top(cv, 0)
    frame_sides(cv, 1, h - 2)
    x0, x1 = 2, w - 3
    iw = x1 - x0 + 1
    cv.put(x0, 1, "♥", "accent", bold=True)
    cv.put(x0 + 2, 1, fit(f"{TITLE} — {ARTIST}", iw - 2), "fg", bold=True)
    status_row(cv, x0, 2, iw)   # status row: only while a status exists
    body0, body1 = 3, h - 5
    bh = body1 - body0 + 1
    qh = bh // 2
    queue_rows(cv, x0, body0, iw, qh, True)
    spectrum(cv, x0, body0 + qh, iw, bh - qh + 1, False, label=False)
    # spectrum() draws an axis on its last row; compact has no axis row: blank it
    cv.put(x0, body1 + 1, " " * iw)
    full_rule(cv, h - 4)
    transport(cv, h - 3, x0, x1)
    frame_bottom_hints(cv, h - 1)
    return cv


def fullscreen(w, h):
    cv = Canvas(w, h)
    spectrum(cv, 1, 0, w - 2, h - 2, False, label=False, bands=128)
    cv.hline(0, w - 1, h - 2)
    y = h - 1
    x = cv.put(1, y, f"▶ {mmss(POS)} / {mmss(DUR)}", "accent", bold=True)
    cv.put(x + 2, y, f"{TITLE} — {ARTIST}", "fg")
    right = [("SPECTRUM / FFT 4096", "dim"), ("  ", "dim"), ("[F]", "accent"),
             (" exit  ", "dim"), ("[V]", "accent"), (" mode ", "dim")]
    x = w - sum(len(p) for p, _ in right)
    for p, r in right:
        x = cv.put(x, y, p, r, bold=r == "accent")
    return cv


def help_overlay(cv):
    ctr = help_controls()
    key_w = 21
    inner_h = cv.h - 2 - 2
    cols = 2 if len(ctr) > inner_h and cv.w >= 100 else 1
    per = -(-len(ctr) // cols)
    # 2 cols: overlay fills the frame interior (x 1..w-2); 1 col: 56 wide, centred
    pw = cv.w - 2 if cols == 2 else min(56, cv.w - 2)
    col_w = (pw - 5) // 2 if cols == 2 else pw - 4
    ph = min(per + 2, cv.h - 2)
    px, py = (cv.w - pw) // 2, (cv.h - ph) // 2
    cv.fill(px, py, px + pw - 1, py + ph - 1, "surface")
    cv.put(px, py, "╭" + "─" * (pw - 2) + "╮", "accent", "surface")
    for yy in range(py + 1, py + ph - 1):
        cv.put(px, yy, "│", "accent", "surface")
        cv.put(px + pw - 1, yy, "│", "accent", "surface")
    cv.put(px, py + ph - 1, "╰" + "─" * (pw - 2) + "╯", "accent", "surface")
    cv.put(px + 2, py, " HELP · press ? or Esc to close ", "accent", "surface", bold=True)
    for i, (k, d) in enumerate(ctr):
        c, r = divmod(i, per)
        if r >= ph - 2:
            continue
        x, y = px + 2 + c * (col_w + 1), py + 1 + r
        if not k:
            cv.put(x, y, d, "dim", "surface", bold=True)
        else:
            cv.put(x, y, fit(k, key_w - 1), "accent", "surface", bold=True)
            cv.put(x + key_w, y, fit(d, col_w - key_w), "fg", "surface")
    return cv


SCREENS = {
    "110x32_main_playing": lambda: full(110, 32, "queue"),
    "110x32_library_focused": lambda: full(110, 32, "library", "groups"),
    "110x32_visualizer_focused": lambda: full(110, 32, "vis"),
    "110x32_fullscreen_visualizer": lambda: fullscreen(110, 32),
    "110x32_help": lambda: help_overlay(full(110, 32, "queue")),
    "80x24_main_playing": lambda: full(80, 24, "queue"),
    "80x24_library_focused": lambda: full(80, 24, "library", "views"),
    "50x15_compact": lambda: compact(50, 15),
}


def role_css():
    out = []
    for name in palette.ORDER:
        t = palette.THEMES[name]
        vals = {r: t[r] for r in palette.ROLES}
        vals |= {f"g{i}": g for i, g in enumerate(t["gradient"])}
        vals = {k: ("#%02x%02x%02x" % palette.rgb(v)) for k, v in vals.items()}
        out.append(f'[data-theme="{name}"]{{' + ";".join(f"--{k}:{v}" for k, v in vals.items()) + "}")
    return "\n".join(out)


def to_html(cv):
    rows = []
    for row in cv.c:
        spans, prev, buf = [], None, ""
        for ch, fg, bg, b in row:
            key = (fg, bg, b)
            if key != prev and buf:
                spans.append((prev, buf))
                buf = ""
            prev = key
            buf += ch
        spans.append((prev, buf))
        rows.append("".join(
            f'<span style="color:var(--{f});background:var(--{g})'
            + (';font-weight:700' if b else '') + f'">{html.escape(s)}</span>'
            for (f, g, b), s in spans))
    return "\n".join(rows)


def write_html():
    screens = {k: to_html(SCREENS[k]()) for k in
               ["110x32_main_playing", "110x32_library_focused", "110x32_help",
                "110x32_fullscreen_visualizer"]}
    opts = "".join(f'<option value="{n}">{n}</option>' for n in palette.ORDER) + \
        '<option value="catppuccin-mocha">catppuccin (alias → mocha)</option>'
    sopts = "".join(f'<option value="{k}">{k}</option>' for k in screens)
    pres = "".join(f'<pre id="{k}" hidden>{v}</pre>' for k, v in screens.items())
    doc = f"""<!doctype html>
<html lang="en"><meta charset="utf-8">
<title>ROOCK · hybrid AURA layout · 110x32 preview</title>
<meta name="viewport" content="width=device-width,initial-scale=1">
<!-- Generated by docs/design/mockups.py from palette.py. Owner review only; the app is a terminal app. -->
<style>
{role_css()}
body{{margin:0;padding:24px;background:#1b1b1b;color:#ddd;font:14px/1.4 system-ui,sans-serif}}
label{{margin-right:16px}} select{{font:inherit}}
.term{{display:inline-block;margin-top:16px;background:var(--bg);padding:0;box-shadow:0 0 0 1px #444}}
pre{{margin:0;font:15px/1.2 "JetBrains Mono","SF Mono",Menlo,Consolas,monospace;font-variant-ligatures:none;white-space:pre}}
p{{max-width:72ch;color:#aaa}}
</style>
<h1 style="font-size:18px">ROOCK · hybrid AURA layout · 110×32</h1>
<p>Each cell uses a Theme role (UI_SPEC §3), coloured from the same palette table as the spec.
Browser fonts differ from your terminal; judge colour and hierarchy, not exact glyph shapes.</p>
<label>Theme <select id="t">{opts}</select></label>
<label>Screen <select id="s">{sopts}</select></label>
<div class="term" id="term" data-theme="aura">{pres}</div>
<script>
const t=document.getElementById('t'),s=document.getElementById('s'),term=document.getElementById('term');
function show(){{term.dataset.theme=t.value;for(const p of term.children)p.hidden=p.id!==s.value;}}
t.onchange=s.onchange=show;show();
</script>
</html>
"""
    (HERE / "mockup.html").write_text(doc)


if __name__ == "__main__":
    OUT.mkdir(exist_ok=True)
    for name, f in SCREENS.items():
        cv = f()
        txt = cv.text()
        rows = txt.rstrip("\n").split("\n")
        assert len(rows) == cv.h, (name, len(rows))
        assert all(len(r) <= cv.w for r in rows), name
        (OUT / f"{name}.txt").write_text(txt)
    write_html()
    print("wrote", len(SCREENS), "mockups + mockup.html")
