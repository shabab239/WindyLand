"""Microsoft Store art: screenshots (1920 x 1080), 9:16 poster, 1:1 box art
and the app tile icons, from the app's own docs renders.

    python installer/store/make_store_art.py [out_dir]

Needs target/release/windyland.exe (cargo build --release).
"""

import shutil
import sys
from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
sys.path.insert(0, str(ROOT / "docs" / "tools"))
import make_images as mi  # noqa: E402

OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target" / "store" / "art"
TEXT = (245, 245, 247)
DIM = (178, 182, 196)
ACCENT = (255, 159, 28)
BG = (13, 15, 20)


def render():
    mi.WORK.mkdir(exist_ok=True)
    data = mi.WORK / "data"
    mi.seed(data)
    out = mi.WORK / "store_raw"
    if out.exists():
        shutil.rmtree(out)
    mi.run(["--render-docs", str(out)], data)
    return out


def fit(img, w, h):
    k = min(w / img.width, h / img.height, 10.0)
    return img.resize((max(1, round(img.width * k)), max(1, round(img.height * k))), Image.LANCZOS)


def shade(im, y0, y1, a0, a1):
    """Darken a band so text on the wallpaper stays readable."""
    layer = Image.new("RGBA", im.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for y in range(y0, y1):
        a = round(a0 + (a1 - a0) * (y - y0) / max(1, y1 - y0 - 1))
        d.line((0, y, im.width, y), fill=(0, 0, 0, a))
    im.alpha_composite(layer)


def caption(im, title, sub, y):
    d = ImageDraw.Draw(im)
    d.text((im.width // 2, y), title, font=mi.font(64, "bold"), fill=TEXT, anchor="mm")
    d.text((im.width // 2, y + 66), sub, font=mi.font(32), fill=DIM, anchor="mm")


def desktop(seed, windows=True):
    wp = mi.wallpaper(1920, 1080, seed)
    if windows:
        mi.fake_windows(wp)
    return wp


def screen(raw_dir, name, title, sub, seed, max_w=1500, max_h=690):
    """A desktop with the panel dropping from the top edge, captioned."""
    im = desktop(seed)
    p = fit(mi.read_raw(raw_dir / f"{name}.raw"), max_w, max_h)
    im.alpha_composite(p, ((1920 - p.width) // 2, 0))
    shade(im, 760, 1080, 0, 200)
    caption(im, title, sub, 905)
    return im


def stack(raw_dir, names, title, sub, seed, gap=26):
    """Several renders (alerts, closed notches) stacked in the middle."""
    im = desktop(seed, windows=False)
    imgs = [mi.read_raw(raw_dir / f"{n}.raw") for n in names]
    k = min(1.0, 660 / sum(i.height + gap for i in imgs), 1300 / max(i.width for i in imgs))
    imgs = [i.resize((round(i.width * k), round(i.height * k)), Image.LANCZOS) for i in imgs]
    y = 40
    for i in imgs:
        im.alpha_composite(i, ((1920 - i.width) // 2, y))
        y += i.height + gap
    shade(im, 760, 1080, 0, 200)
    caption(im, title, sub, 905)
    return im


def pair(raw_dir, a, b, title, sub, seed):
    """Two panels side by side, each on its own slice of desktop."""
    im = desktop(seed)
    for k, n in enumerate((a, b)):
        p = fit(mi.read_raw(raw_dir / f"{n}.raw"), 900, 620)
        x = 40 + k * 940 + (900 - p.width) // 2
        im.alpha_composite(p, (x, 0))
    shade(im, 760, 1080, 0, 200)
    caption(im, title, sub, 905)
    return im


def styles(raw_dir):
    """The closed notch in each style, big, with its name."""
    im = desktop(4.1, windows=False)
    d = ImageDraw.Draw(im)
    rows = [("collapsed_full_music", "Full"), ("collapsed_compact_music", "Compact"), ("collapsed_pill_music", "Pill")]
    y = 70
    for raw, label in rows:
        n = mi.read_raw(raw_dir / f"{raw}.raw")
        k = min(1100 / n.width, 2.2)
        n = n.resize((round(n.width * k), round(n.height * k)), Image.LANCZOS)
        im.alpha_composite(n, (760 + (1100 - n.width) // 2, y))
        d.text((640, y + n.height // 2), label, font=mi.font(48, "semibold"), fill=TEXT, anchor="rm")
        y += max(n.height, 60) + 90
    d.text((640, y + 30), "Hidden", font=mi.font(48, "semibold"), fill=TEXT, anchor="rm")
    d.text((760, y + 30), "nothing until you rest the mouse at the edge", font=mi.font(34), fill=DIM, anchor="lm")
    shade(im, 760, 1080, 0, 200)
    caption(im, "Four styles, any screen edge", "Top, bottom, left or right, on any monitor. Or a mascot on the taskbar", 905)
    return im


def taskbar(raw_dir):
    """The mascot in the taskbar corner, the panel open above it."""
    im = desktop(2.2)
    bar = 72
    layer = Image.new("RGBA", im.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    d.rectangle((0, 1080 - bar, 1920, 1080), fill=(28, 30, 38, 255))
    d.line((0, 1080 - bar, 1920, 1080 - bar), fill=(70, 74, 88, 255))
    icons = [(0, 120, 215), (240, 240, 240), (255, 185, 0), (16, 124, 16), (232, 17, 35), (125, 85, 199), (0, 183, 195)]
    s, g = 42, 16
    x = (1920 - (len(icons) * s + (len(icons) - 1) * g)) // 2
    for c in icons:
        d.rounded_rectangle((x, 1080 - bar + 15, x + s, 1080 - bar + 15 + s), 10, fill=c + (255,))
        x += s + g
    d.text((1890, 1080 - bar / 2 - 11), "4:20 PM", font=mi.font(19), fill=TEXT, anchor="rm")
    d.text((1890, 1080 - bar / 2 + 12), "9 Nov 2026", font=mi.font(19), fill=DIM, anchor="rm")
    im.alpha_composite(layer)
    m = mi.read_raw(raw_dir / "taskbar_mascot_cat.raw")
    m = fit(m, 200, bar - 10)
    im.alpha_composite(m, (16, 1080 - bar + 5))
    p = fit(mi.read_raw(raw_dir / "edge_bottom_panel.raw"), 1100, 1080 - bar - 360)
    im.alpha_composite(p, (8, 1080 - bar - p.height))
    d = ImageDraw.Draw(im)
    shade_box = Image.new("RGBA", im.size, (0, 0, 0, 0))
    ImageDraw.Draw(shade_box).rounded_rectangle((1180, 120, 1860, 400), 28, fill=(0, 0, 0, 130))
    im.alpha_composite(shade_box)
    d.text((1220, 160), "A mascot on", font=mi.font(60, "bold"), fill=TEXT)
    d.text((1220, 228), "your taskbar", font=mi.font(60, "bold"), fill=ACCENT)
    d.text((1220, 316), "Hover it and the panel opens above.", font=mi.font(30), fill=TEXT)
    return im


def icon(size, pad=0.12):
    src = Image.open(ROOT / "assets" / "windyland.png").convert("RGBA")
    side = round(size * (1 - 2 * pad))
    im = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    im.alpha_composite(src.resize((side, side), Image.LANCZOS), ((size - side) // 2, (size - side) // 2))
    return im


def gradient(w, h):
    im = mi.wallpaper(w, h, 0.9)
    layer = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for y in range(h):
        d.line((0, y, w, y), fill=(8, 9, 14, round(90 + 120 * y / h)))
    im.alpha_composite(layer)
    return im


def poster(raw_dir):
    """9:16 poster art (1440 x 2160): name, tagline and three panels."""
    w, h = 1440, 2160
    im = gradient(w, h)
    im.alpha_composite(icon(300, 0.0), ((w - 300) // 2, 150))
    d = ImageDraw.Draw(im)
    d.text((w // 2, 560), "WindyLand", font=mi.font(150, "bold"), fill=TEXT, anchor="mm")
    d.text((w // 2, 690), "A Dynamic Island for Windows", font=mi.font(62), fill=ACCENT, anchor="mm")
    # Three panels, same width, between the tagline and the footer.
    imgs = [mi.read_raw(raw_dir / f"{n}.raw") for n in ("panel_lyrics", "panel_agents", "panel_tools_color")]
    top, bottom, gap = 790, h - 230, 36
    pw = min(w - 120, min(round((bottom - top - 2 * gap) / sum(i.height / i.width for i in imgs)), 1400))
    y = top
    for i in imgs:
        p = i.resize((pw, round(i.height * pw / i.width)), Image.LANCZOS)
        im.alpha_composite(p, ((w - p.width) // 2, y))
        y += p.height + gap
    d.text((w // 2, h - 120), "Free and open source", font=mi.font(52), fill=DIM, anchor="mm")
    return im


def box(raw_dir):
    """1:1 box art (2160 x 2160): the icon, the name and the closed notch."""
    s = 2160
    im = gradient(s, s)
    n = fit(mi.read_raw(raw_dir / "collapsed_full_music.raw"), 1500, 300)
    im.alpha_composite(n, ((s - n.width) // 2, 0))
    im.alpha_composite(icon(820, 0.0), ((s - 820) // 2, 560))
    d = ImageDraw.Draw(im)
    d.text((s // 2, 1600), "WindyLand", font=mi.font(240, "bold"), fill=TEXT, anchor="mm")
    d.text((s // 2, 1820), "A Dynamic Island for Windows", font=mi.font(96), fill=ACCENT, anchor="mm")
    return im


def main():
    if not mi.EXE.exists():
        sys.exit("build first: cargo build --release")
    raw = render()
    shots = OUT / "Screenshots"
    logos = OUT / "Store logos"
    for d in (shots, logos):
        d.mkdir(parents=True, exist_ok=True)
    items = [
        ("01 music", screen(raw, "panel_lyrics", "Music with synced lyrics", "Spotify, your browser or any player, in a notch at the top of the screen", 0.0)),
        ("02 ai agents", screen(raw, "panel_agents", "Know what your AI agent is doing", "Hermes, Claude Code and Codex: working, needs your OK, or done", 0.5)),
        ("03 tools", pair(raw, "panel_tools_color", "panel_tools_calc", "Tools always at hand", "Color picker, calculator, QR codes, unit converter and world clocks", 1.0)),
        ("04 clipboard", screen(raw, "panel_clipboard", "Clipboard history", "Click to paste, search, pin and snippets. Off until you turn it on", 1.5)),
        ("05 taskbar mascot", taskbar(raw)),
        ("06 alerts", stack(raw, ["toast_notification", "toast_agent", "toast_timer", "toast_copy"], "Alerts drop out of the notch", "Notifications, reminders, timers, agents and what you just copied", 2.6)),
        ("07 monitor", screen(raw, "panel_monitor", "System monitor", "CPU, memory and network speed, with a minute of history", 3.1)),
        ("08 reminders", pair(raw, "panel_todo", "panel_pomodoro", "Stay on track", "To-do reminders, Pomodoro, timers, water and prayer times", 3.6)),
        ("09 styles", styles(raw)),
        ("10 settings", screen(raw, "settings_general", "Make it yours", "8 mascots, sounds, panels to show or hide. Everything stays on your PC", 4.6)),
    ]
    for name, im in items:
        im.convert("RGB").save(shots / f"{name}.png")
    poster(raw).convert("RGB").save(logos / "poster art 1440x2160.png")
    box(raw).convert("RGB").save(logos / "box art 2160x2160.png")
    for s in (300, 150, 71):
        icon(s, 0.06).save(logos / f"app tile icon {s}x{s}.png")
    shutil.rmtree(raw)
    print("store art in", OUT)


if __name__ == "__main__":
    main()
