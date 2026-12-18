#!/usr/bin/env python3
"""ROOCK theme palette: single source for UI_SPEC.md tables and mockup.html.

Run: python3 docs/design/palette.py          # asserts contrast, rewrites the
                                              # generated block in UI_SPEC.md
Stdlib only. Downgrade math mirrors src/ui/theme.rs (to_256 / to_16).
"""

import pathlib
import re

# Role order = column order in the spec tables.
ROLES = ["bg", "fg", "dim", "accent", "accent2", "rule", "surface", "peak",
         "warning", "highlight_bg", "highlight_fg"]
GRAD = 6

# xterm defaults used by theme.rs NAMED (also used for ANSI-16 contrast estimates).
NAMED = {
    "Black": (0, 0, 0), "Red": (205, 0, 0), "Green": (0, 205, 0),
    "Yellow": (205, 205, 0), "Blue": (0, 0, 238), "Magenta": (205, 0, 205),
    "Cyan": (0, 205, 205), "Gray": (229, 229, 229), "DarkGray": (127, 127, 127),
    "LightRed": (255, 0, 0), "LightGreen": (0, 255, 0), "LightYellow": (255, 255, 0),
    "LightBlue": (92, 92, 255), "LightMagenta": (255, 0, 255),
    "LightCyan": (0, 255, 255), "White": (255, 255, 255),
}


def T(bg, fg, dim, accent, accent2, rule, surface, peak, warning, hl_bg, hl_fg, grad):
    return dict(bg=bg, fg=fg, dim=dim, accent=accent, accent2=accent2, rule=rule,
                surface=surface, peak=peak, warning=warning, highlight_bg=hl_bg,
                highlight_fg=hl_fg, gradient=grad)


# Catppuccin flavours: official hexes (github.com/catppuccin/palette v1.x).
def catppuccin(base, mantle, surface0, surface1, text, dimc, mauve, blue, sapphire,
               sky, teal, green, yellow, peach, red):
    # surface = mantle (darker well). Selection keeps ROOCK's old catppuccin look:
    # mauve bar, base text.
    return T(base, text, dimc, mauve, blue, surface1, mantle, peach, red, mauve, base,
             [blue, sapphire, sky, teal, green, yellow])


THEMES = {
    # AURA: sampled from docs/design/reference/aura.png. New default.
    "aura": T("#0b0e12", "#e6e8eb", "#7d848c", "#6ee0b8", "#a6e8c4", "#2c333b",
              "#151d24", "#dcc48e", "#f0a35e", "#6ee0b8", "#0b0e12",
              ["#2f6e80", "#3b8a8e", "#4aab9c", "#5ccfa8", "#84dcb7", "#a6e8c4"]),
    # Existing themes: old role values kept; changed values listed in CHANGED.
    "cyberpunk": T("#0a0814", "#e6e6ff", "#7a6ea6", "#ff00c8", "#00f0ff", "#2b2150",
                   "#17122e", "#00f0ff", "#ffc800", "#ff00c8", "#0a0814",
                   ["#00f0ff", "#00a0ff", "#7850ff", "#c828ff", "#ff00c8", "#ffdc00"]),
    "matrix": T("#000a02", "#b4ffb4", "#007828", "#00ff46", "#96ff96", "#0a2e14",
                "#04180a", "#96ff96", "#ffdc00", "#00ff46", "#000a02",
                ["#004614", "#007823", "#00aa32", "#00d741", "#00ff50", "#beffbe"]),
    "dracula": T("#282a36", "#f8f8f2", "#7b88b8", "#ff79c6", "#8be9fd", "#44475a",
                 "#21222c", "#8be9fd", "#f1fa8c", "#44475a", "#f8f8f2",
                 ["#50fa7b", "#8be9fd", "#bd93f9", "#ff79c6", "#ffb86c", "#ff5555"]),
    "sunset": T("#190c1e", "#ffe6d2", "#a0687e", "#ff783c", "#ffc85a", "#3d2140",
                "#2a1530", "#ffc85a", "#ffe678", "#ff783c", "#190c1e",
                ["#50288c", "#a0288c", "#e63c6e", "#ff6e46", "#ffaa3c", "#ffe678"]),
    "monochrome": T("Black", "White", "DarkGray", "White", "Gray", "DarkGray",
                    "Black", "Gray", "White", "White", "Black",
                    ["DarkGray", "DarkGray", "Gray", "Gray", "White", "White"]),
    "nord": T("#2e3440", "#d8dee9", "#8691a8", "#88c0d0", "#81a1c1", "#434c5e",
              "#272c36", "#81a1c1", "#ebcb8b", "#88c0d0", "#2e3440",
              ["#5e81ac", "#81a1c1", "#88c0d0", "#8fbcbb", "#a3be8c", "#ebcb8b"]),
    "gruvbox": T("#282828", "#ebdbb2", "#928374", "#fe8019", "#b8bb26", "#504945",
                 "#1d2021", "#b8bb26", "#fabd2f", "#fe8019", "#282828",
                 ["#458588", "#689d6a", "#b8bb26", "#fabd2f", "#fe8019", "#fb4934"]),
    # Gruvbox light (morhetz/gruvbox light-mode hexes, dark accents for contrast).
    "gruvbox-light": T("#fbf1c7", "#3c3836", "#7c6f64", "#af3a03", "#076678", "#d5c4a1",
                       "#f2e5bc", "#076678", "#9d0006", "#af3a03", "#fbf1c7",
                       ["#076678", "#427b58", "#79740e", "#b57614", "#af3a03", "#9d0006"]),
    "catppuccin-mocha": catppuccin("#1e1e2e", "#181825", "#313244", "#45475a", "#cdd6f4",
                                   "#7f849c", "#cba6f7", "#89b4fa", "#74c7ec", "#89dceb",
                                   "#94e2d5", "#a6e3a1", "#f9e2af", "#fab387", "#f38ba8"),
    "catppuccin-macchiato": catppuccin("#24273a", "#1e2030", "#363a4f", "#494d64",
                                       "#cad3f5", "#8087a2", "#c6a0f6", "#8aadf4",
                                       "#7dc4e4", "#91d7e3", "#8bd5ca", "#a6da95",
                                       "#eed49f", "#f5a97f", "#ed8796"),
    "catppuccin-frappe": catppuccin("#303446", "#292c3c", "#414559", "#51576d", "#c6d0f5",
                                    "#949cbb", "#ca9ee6", "#8caaee", "#85c1dc", "#99d1db",
                                    "#81c8be", "#a6d189", "#e5c890", "#ef9f76", "#e78284"),
    "catppuccin-latte": catppuccin("#eff1f5", "#e6e9ef", "#ccd0da", "#bcc0cc", "#4c4f69",
                                   "#6c6f85", "#8839ef", "#1e66f5", "#209fb5", "#04a5e5",
                                   "#179299", "#40a02b", "#df8e1d", "#e64553", "#d20f39"),
}
# Latte: mauve bar under base text drops to 3.5:1 at 256 colours, so latte selects with
# the surface0 bar + text instead (5.2:1 truecolor).
THEMES["catppuccin-latte"].update(highlight_bg="#ccd0da", highlight_fg="#4c4f69")

# ANSI-16 table, used verbatim by Theme::adapt(Ansi16) (no nearest-colour guess for
# theme roles; nearest-match maps pastel accents to Gray and loses the hue).
# Structural roles come from STRUCT16; each theme sets hue roles + gradient.
STRUCT16 = {
    False: dict(bg="Black", surface="Black", fg="White", dim="DarkGray", rule="DarkGray"),
    True: dict(bg="White", surface="White", fg="Black", dim="DarkGray", rule="Gray"),
}


def A(accent, accent2, peak, warning, hl_bg, hl_fg, grad):
    return dict(accent=accent, accent2=accent2, peak=peak, warning=warning,
                highlight_bg=hl_bg, highlight_fg=hl_fg, gradient=grad)


CAT16 = A("LightMagenta", "LightBlue", "LightRed", "LightRed", "LightMagenta", "Black",
          ["LightBlue", "LightBlue", "LightCyan", "Cyan", "LightGreen", "LightYellow"])
ANSI16 = {
    "aura": A("Cyan", "LightCyan", "Yellow", "LightRed", "Cyan", "Black",
              ["Blue", "Cyan", "Cyan", "Green", "LightGreen", "LightCyan"]),
    "cyberpunk": A("LightMagenta", "LightCyan", "LightCyan", "Yellow", "LightMagenta", "Black",
                   ["LightCyan", "Cyan", "LightBlue", "Magenta", "LightMagenta", "LightYellow"]),
    "matrix": A("LightGreen", "Green", "White", "LightYellow", "LightGreen", "Black",
                ["DarkGray", "Green", "Green", "Green", "LightGreen", "White"]),
    "dracula": A("LightMagenta", "LightCyan", "LightCyan", "LightYellow", "LightMagenta", "Black",
                 ["LightGreen", "LightCyan", "LightBlue", "LightMagenta", "Yellow", "LightRed"]),
    "sunset": A("LightRed", "Yellow", "Yellow", "LightYellow", "LightRed", "Black",
                ["Magenta", "Magenta", "LightRed", "LightRed", "Yellow", "LightYellow"]),
    "monochrome": A("White", "Gray", "Gray", "White", "White", "Black",
                    ["DarkGray", "DarkGray", "Gray", "Gray", "White", "White"]),
    "nord": A("Cyan", "LightBlue", "LightBlue", "Yellow", "Cyan", "Black",
              ["Blue", "LightBlue", "Cyan", "Cyan", "Green", "Yellow"]),
    "gruvbox": A("Yellow", "Green", "Green", "LightRed", "Yellow", "Black",
                 ["Blue", "Cyan", "Green", "Yellow", "LightRed", "Red"]),
    "gruvbox-light": A("Red", "Blue", "Blue", "Magenta", "Red", "White",
                       ["Blue", "Cyan", "Green", "Yellow", "Red", "Magenta"]),
    "catppuccin-mocha": CAT16, "catppuccin-macchiato": CAT16, "catppuccin-frappe": CAT16,
    "catppuccin-latte": A("Magenta", "Blue", "Red", "Red", "Gray", "Black",
                          ["Blue", "Cyan", "Cyan", "Cyan", "Green", "Yellow"]),
}
ALIASES = {"catppuccin": "catppuccin-mocha"}
# `t` cycle order == config::THEMES (aliases are not in the cycle).
ORDER = ["aura", "cyberpunk", "matrix", "dracula", "sunset", "monochrome", "nord",
         "gruvbox", "gruvbox-light", "catppuccin-mocha", "catppuccin-macchiato",
         "catppuccin-frappe", "catppuccin-latte"]
# Old values for roles whose value changed in an existing theme (spec footnote).
CHANGED = {("nord", "dim"): "#616e88", ("cyberpunk", "dim"): "#6e6496",
           ("dracula", "dim"): "#6272a4", ("sunset", "dim"): "#8c5a6e",
           ("catppuccin-mocha", "dim"): "#6c7086"}
assert sorted(ORDER) == sorted(THEMES) == sorted(ANSI16)


def rgb(c):
    if c in NAMED:
        return NAMED[c]
    return tuple(int(c[i:i + 2], 16) for i in (1, 3, 5))


def lum(c):
    def ch(v):
        v /= 255
        return v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4
    r, g, b = rgb(c) if isinstance(c, str) else c
    return 0.2126 * ch(r) + 0.7152 * ch(g) + 0.0722 * ch(b)


def ratio(a, b):
    la, lb = sorted((lum(a), lum(b)), reverse=True)
    return (la + 0.05) / (lb + 0.05)


def is_light(t):
    return lum(t["bg"]) > 0.4


# --- 256: mirror of theme.rs to_256 ------------------------------------------------
CUBE = [0, 95, 135, 175, 215, 255]
NAMED_IDX = list(NAMED.values())


def indexed_rgb(i):
    if i < 16:
        return NAMED_IDX[i]
    if i < 232:
        i -= 16
        return (CUBE[i // 36], CUBE[(i // 6) % 6], CUBE[i % 6])
    v = 8 + 10 * (i - 232)
    return (v, v, v)


def dist(a, b):
    return sum((x - y) ** 2 for x, y in zip(a, b))


def to_256(c):
    if c in NAMED:
        return list(NAMED).index(c)
    r, g, b = rgb(c)
    q = lambda v: min(range(6), key=lambda i: abs(CUBE[i] - v))
    cube = 16 + 36 * q(r) + 6 * q(g) + q(b)
    avg = (r + g + b) // 3
    grey = 232 + min(max(avg - 3, 0) // 10, 23)
    return grey if dist(indexed_rgb(grey), (r, g, b)) < dist(indexed_rgb(cube), (r, g, b)) else cube


# --- 16: explicit per-theme table (ANSI16 + STRUCT16), UI_SPEC §7.2 ----------------
def nearest16(c):
    if c in NAMED:
        return c
    return min(NAMED, key=lambda n: dist(NAMED[n], rgb(c)))


def table16(name):
    """Full 16-colour theme: every role -> named colour, gradient -> list."""
    return {**STRUCT16[is_light(THEMES[name])], **ANSI16[name]}


def downgraded(name, depth):
    """Theme with every role (gradient as g0..g5) as an (r,g,b) tuple at `depth`."""
    t = THEMES[name] if depth != "16" else table16(name)
    flat = {r: t[r] for r in ROLES} | {f"g{i}": g for i, g in enumerate(t["gradient"])}
    if depth == "256":
        return {k: indexed_rgb(to_256(v)) for k, v in flat.items()}
    return {k: rgb(v) for k, v in flat.items()}


def hexs(v):
    return "#%02x%02x%02x" % v


# --- checks --------------------------------------------------------------------
TEXT_PAIRS = [  # (fg role, bg role, minimum, label)
    # Body text and selection: 4.5. Dim text: 3.0.
    ("fg", "bg", 4.5, "fg/bg"), ("dim", "bg", 3.0, "dim/bg"),
    ("fg", "surface", 4.5, "fg/surface"), ("dim", "surface", 3.0, "dim/surface"),
    ("highlight_fg", "highlight_bg", 4.5, "hl_fg/hl_bg"),
    # Accent roles: only ever drawn BOLD and short (labels, keys, badges, status): 3.0.
    ("accent", "bg", 3.0, "accent/bg"), ("accent2", "bg", 3.0, "accent2/bg"),
    ("warning", "bg", 3.0, "warning/bg"), ("accent", "surface", 3.0, "accent/surf"),
    # Non-text UI that carries meaning (peak cap = level marker): 3.0.
    ("peak", "bg", 3.0, "peak/bg"),
]
HARD_16 = {p[3] for p in TEXT_PAIRS}  # all pairs asserted at 16 too (xterm RGB)
INFO_PAIRS = [("rule", "bg", "rule/bg"), ("g0", "bg", "grad0/bg")]


def check(depth="truecolor"):
    rows, fails = [], []
    for name in ORDER:
        d = downgraded(name, depth)
        r = []
        for a, b, mn, lab in TEXT_PAIRS:
            v = ratio(d[a], d[b])
            r.append(v)
            if v < mn and (depth != "16" or lab in HARD_16):
                fails.append(f"{depth} {name} {lab} {v:.2f} < {mn}")
        for a, b, _ in INFO_PAIRS:
            r.append(ratio(d[a], d[b]))
        rows.append((name, r))
    return rows, fails


def md_palette():
    head = "| theme | " + " | ".join(ROLES) + " | gradient[0..5] |"
    out = [head, "|" + "---|" * (len(ROLES) + 2)]
    for name in ORDER:
        t = THEMES[name]
        cells = []
        for r in ROLES:
            v = f"`{t[r]}`"
            if (name, r) in CHANGED:
                v += f" (was `{CHANGED[(name, r)]}`)"
            cells.append(v)
        out.append(f"| **{name}** | " + " | ".join(cells) + " | "
                   + " ".join(f"`{g}`" for g in t["gradient"]) + " |")
    for a, b in ALIASES.items():
        out.append(f"| `{a}` | alias → **{b}** (identical values) |" + " |" * (len(ROLES)))
    return "\n".join(out)


def md_contrast(depth):
    rows, _ = check(depth)
    labs = [p[3] for p in TEXT_PAIRS] + [p[2] for p in INFO_PAIRS]
    mins = [p[2] if depth != "16" or p[3] in HARD_16 else None for p in TEXT_PAIRS]
    mins += [None] * len(INFO_PAIRS)
    out = ["| theme | " + " | ".join(labs) + " |", "|" + "---|" * (len(labs) + 1)]
    for name, r in rows:
        out.append(f"| {name} | " + " | ".join(
            f"{v:.2f}" + ("" if m is None or v >= m else " ✗") for v, m in zip(r, mins)) + " |")
    return "\n".join(out)


def md_ansi16():
    keys = ROLES + ["gradient"]
    out = ["| theme | " + " | ".join(keys) + " |", "|" + "---|" * (len(keys) + 1)]
    for name in ORDER:
        t = table16(name)
        cells = [t[r] for r in ROLES] + [" ".join(t["gradient"])]
        out.append(f"| {name} | " + " | ".join(cells) + " |")
    return "\n".join(out)


def md_256():
    keys = ROLES + ["gradient"]
    out = ["| theme | " + " | ".join(keys) + " |", "|" + "---|" * (len(keys) + 1)]
    for name in ORDER:
        t = THEMES[name]
        cells = [str(to_256(t[r])) for r in ROLES]
        cells.append(" ".join(str(to_256(g)) for g in t["gradient"]))
        out.append(f"| {name} | " + " | ".join(cells) + " |")
    return "\n".join(out)


def generated_block():
    return "\n\n".join([
        "### 7.3 Palette (truecolor source values)\n\n" + md_palette(),
        "### 7.4 Contrast, truecolor (WCAG 2.x ratio; ✗ = fails)\n\n"
        "Text pairs must pass: body ≥ 4.5, dim ≥ 3.0. `rule`, `peak`, `grad0` are "
        "non-text and listed for information (hairline target 1.3–2.6).\n\n" + md_contrast("truecolor"),
        "### 7.5 Contrast after 256-colour downgrade (`to_256`)\n\n" + md_contrast("256"),
        "### 7.6 Contrast after 16-colour downgrade (xterm default RGB; real palettes vary)\n\n"
        + md_contrast("16"),
        "### 7.7 256-colour indices (`to_256` output)\n\n" + md_256(),
        "### 7.8 16-colour result per role (§7.2 rules applied)\n\n" + md_ansi16(),
    ])


def selftest():
    # Mirrors theme.rs `downgrades` test values.
    assert to_256("#ff0000") == 196 and to_256("#808080") == 244
    assert nearest16("#fa0a0a") == "LightRed"
    assert abs(ratio("#000000", "#ffffff") - 21) < 1e-9


if __name__ == "__main__":
    selftest()
    fails = []
    for depth in ("truecolor", "256", "16"):
        fails += check(depth)[1]
    spec = pathlib.Path(__file__).with_name("UI_SPEC.md")
    if spec.exists():
        txt = spec.read_text()
        new = re.sub(r"(<!-- palette:begin -->\n).*?(\n<!-- palette:end -->)",
                     lambda m: m.group(1) + generated_block() + m.group(2), txt, flags=re.S)
        spec.write_text(new)
    for f in fails:
        print("FAIL", f)
    if "--print" in __import__("sys").argv:
        for (n, r), old in CHANGED.items():
            print(f"{n}.{r}: old {old} {ratio(old, THEMES[n]['bg']):.2f} -> "
                  f"{THEMES[n][r]} {ratio(THEMES[n][r], THEMES[n]['bg']):.2f}")
        print(generated_block())
    print(f"{len(ORDER)} themes + {len(ALIASES)} alias, {len(fails)} contrast failures")
    raise SystemExit(1 if fails else 0)
