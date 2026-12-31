"""Generate the DL8 application icon and toolbar icons (embedded via assets/dl8.rc).

Run:  python tools/gen_icons.py
Outputs:
  assets/app.ico
  assets/icons/<name>.ico  (multi-size ICO with exact pixel sizes for 100%-200% DPI)

Design notes: flat, high-contrast shapes with thick strokes and no gradients/soft shadows, so
every rendered size stays crisp. Each ICO contains exact pixel sizes used by the UI at 100%,
125%, 150%, 175% and 200% DPI (16..256 px), so Windows never has to rescale a bitmap.
"""
import math
import os
from PIL import Image, ImageDraw

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets")
ICONS = os.path.join(ROOT, "icons")
os.makedirs(ICONS, exist_ok=True)

S = 1024  # master canvas
ICO_SIZES = [16, 20, 24, 28, 30, 32, 36, 40, 42, 48, 56, 64, 72, 84, 96, 128, 256]
ICON_SIZES = [16, 20, 24, 28, 30, 32, 36, 40, 42, 48, 56, 64, 72, 84, 96, 128, 256]


def rgb(hexstr, a=255):
    hexstr = hexstr.lstrip("#")
    return (int(hexstr[0:2], 16), int(hexstr[2:4], 16), int(hexstr[4:6], 16), a)


def new():
    return Image.new("RGBA", (S, S), (0, 0, 0, 0))


def save(img, path, sizes):
    img.save(path, format="ICO", sizes=[(s, s) for s in sizes])


def circle_icon(fill, outline, glyph):
    """Flat coloured circle with a white glyph drawn by `glyph(d, cx, cy, w, h)`."""
    img = new()
    d = ImageDraw.Draw(img)
    m = 24
    d.ellipse((m, m, S - m, S - m), fill=fill, outline=outline, width=56)
    # subtle inner top-left highlight arc is avoided: flat only
    glyph(d)
    return img


def app_icon():
    img = new()
    d = ImageDraw.Draw(img)
    # rounded blue tile with darker border
    m = 24
    d.rounded_rectangle((m, m, S - m, S - m), radius=190, fill=rgb("#1565c0"), outline=rgb("#0d3f7a"), width=34)
    # white download arrow (thick shaft + wide head)
    cx = S // 2
    shaft_w = 96
    d.rounded_rectangle((cx - shaft_w, 150, cx + shaft_w, 470), radius=18, fill=rgb("#ffffff"))
    d.polygon([(cx - 230, 420), (cx + 230, 420), (cx, 700)], fill=rgb("#ffffff"))
    # tray bar at the bottom
    d.rounded_rectangle((200, 780, S - 200, 870), radius=34, fill=rgb("#ffffff"))
    return img


def icon_add():
    def g(d):
        c = S // 2
        d.rounded_rectangle((c - 54, 190, c + 54, S - 190), radius=22, fill=rgb("#ffffff"))
        d.rounded_rectangle((190, c - 54, S - 190, c + 54), radius=22, fill=rgb("#ffffff"))
    return circle_icon(rgb("#2e9e4f"), rgb("#1b6b35"), g)


def icon_start():
    def g(d):
        d.polygon([(330, 250), (330, S - 250), (S - 250, S // 2)], fill=rgb("#ffffff"))
    return circle_icon(rgb("#2e9e4f"), rgb("#1b6b35"), g)


def icon_pause():
    def g(d):
        d.rounded_rectangle((262, 240, 432, S - 240), radius=40, fill=rgb("#ffffff"))
        d.rounded_rectangle((S - 432, 240, S - 262, S - 240), radius=40, fill=rgb("#ffffff"))
    return circle_icon(rgb("#e08a1e"), rgb("#9c5a0f"), g)


def icon_start_all():
    def g(d):
        d.polygon([(190, 290), (190, S - 290), (520, S // 2)], fill=rgb("#ffffff"))
        d.polygon([(500, 290), (500, S - 290), (830, S // 2)], fill=rgb("#ffffff"))
    return circle_icon(rgb("#2e9e4f"), rgb("#1b6b35"), g)


def icon_pause_all():
    def g(d):
        for x in (170, 420, 670):
            d.rounded_rectangle((x, 250, x + 170, S - 250), radius=34, fill=rgb("#ffffff"))
    return circle_icon(rgb("#e08a1e"), rgb("#9c5a0f"), g)


def icon_delete():
    def g(d):
        w = 86
        for x1, y1, x2, y2 in ((280, 280, S - 280, S - 280), (S - 280, 280, 280, S - 280)):
            d.line((x1, y1, x2, y2), fill=rgb("#ffffff"), width=w)
            r = w // 2
            d.ellipse((x1 - r, y1 - r, x1 + r, y1 + r), fill=rgb("#ffffff"))
            d.ellipse((x2 - r, y2 - r, x2 + r, y2 + r), fill=rgb("#ffffff"))
    return circle_icon(rgb("#d64541"), rgb("#8f2523"), g)


def icon_folder():
    img = new()
    d = ImageDraw.Draw(img)
    dark = rgb("#a86b0d")
    back = rgb("#e39a1a")
    front = rgb("#f7bd3a")
    # back plate with tab
    d.rounded_rectangle((70, 190, 430, 330), radius=46, fill=back, outline=dark, width=30)
    d.rounded_rectangle((70, 250, S - 70, S - 170), radius=60, fill=back, outline=dark, width=30)
    # front flap (lighter) drawn on top with outline
    d.polygon([(180, 360), (S - 70, 360), (S - 130, S - 150), (70, S - 150)], fill=front)
    d.line([(180, 360), (70, S - 150), (S - 130, S - 150), (S - 70, 360)], fill=dark, width=30, joint="curve")
    return img


def icon_options():
    img = new()
    d = ImageDraw.Draw(img)
    cx = cy = S / 2
    col = rgb("#55657c")
    dark = rgb("#374357")
    r_outer = 330
    tooth = 108
    for i in range(8):
        a = i * math.pi / 4 + math.pi / 8
        x = cx + math.cos(a) * r_outer
        y = cy + math.sin(a) * r_outer
        d.ellipse((x - tooth, y - tooth, x + tooth, y + tooth), fill=col, outline=dark, width=24)
    d.ellipse((cx - 360, cy - 360, cx + 360, cy + 360), fill=col, outline=dark, width=30)
    for i in range(8):
        a = i * math.pi / 4 + math.pi / 8
        x = cx + math.cos(a) * r_outer
        y = cy + math.sin(a) * r_outer
        # redraw teeth fill over the ring outline so teeth look joined
        d.ellipse((x - tooth + 16, y - tooth + 16, x + tooth - 16, y + tooth - 16), fill=col)
    d.ellipse((cx - 330, cy - 330, cx + 330, cy + 330), fill=col)
    # white hub with slate center
    d.ellipse((cx - 190, cy - 190, cx + 190, cy + 190), fill=rgb("#ffffff"))
    d.ellipse((cx - 95, cy - 95, cx + 95, cy + 95), fill=col)
    return img


def icon_refresh():
    img = new()
    d = ImageDraw.Draw(img)
    col = rgb("#3478c8")
    # circular arrow: thick arc + triangle head
    d.arc((150, 150, S - 150, S - 150), start=40, end=330, fill=col, width=110)
    d.polygon([(S - 110, 230), (S - 70, 500), (S - 330, 360)], fill=col)
    return img


if __name__ == "__main__":
    save(app_icon(), os.path.join(ROOT, "app.ico"), ICO_SIZES)
    save(icon_add(), os.path.join(ICONS, "add.ico"), ICON_SIZES)
    save(icon_start(), os.path.join(ICONS, "start.ico"), ICON_SIZES)
    save(icon_pause(), os.path.join(ICONS, "pause.ico"), ICON_SIZES)
    save(icon_start_all(), os.path.join(ICONS, "start_all.ico"), ICON_SIZES)
    save(icon_pause_all(), os.path.join(ICONS, "pause_all.ico"), ICON_SIZES)
    save(icon_delete(), os.path.join(ICONS, "delete.ico"), ICON_SIZES)
    save(icon_folder(), os.path.join(ICONS, "folder.ico"), ICON_SIZES)
    save(icon_options(), os.path.join(ICONS, "options.ico"), ICON_SIZES)
    save(icon_refresh(), os.path.join(ICONS, "refresh.ico"), ICON_SIZES)
    # Also export PNG brand assets used by the website and the Chrome extension.
    brand = os.path.join(ROOT, "brand")
    os.makedirs(brand, exist_ok=True)
    app = app_icon()
    app.resize((256, 256), Image.LANCZOS).save(os.path.join(brand, "logo.png"))
    app.resize((64, 64), Image.LANCZOS).save(os.path.join(brand, "logo-64.png"))
    app.resize((180, 180), Image.LANCZOS).save(os.path.join(brand, "apple-touch-icon.png"))
    app.resize((128, 128), Image.LANCZOS).save(os.path.join(brand, "icon128.png"))
    app.resize((48, 48), Image.LANCZOS).save(os.path.join(brand, "icon48.png"))
    app.resize((16, 16), Image.LANCZOS).save(os.path.join(brand, "icon16.png"))
    print("icons written to", ROOT)
