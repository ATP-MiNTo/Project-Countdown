"""Draws the app icons. Run: python3 scripts/make-icons.py (needs Pillow)."""
from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"
S = 1024


def app_icon():
    image = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    draw.rounded_rectangle((32, 32, S - 32, S - 32), radius=200, fill="#15181d")
    ring = (192, 192, S - 192, S - 192)
    draw.arc(ring, 0, 360, fill="#363c47", width=80)
    draw.arc(ring, -90, 180, fill="#4fd08a", width=80)
    draw.line((S / 2, S / 2, S / 2, 340), fill="#f1f3f6", width=64)
    draw.line((S / 2, S / 2, 640, S / 2), fill="#f1f3f6", width=64)
    draw.ellipse((S / 2 - 48, S / 2 - 48, S / 2 + 48, S / 2 + 48), fill="#f1f3f6")
    return image


def warning_icon():
    image = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    draw = ImageDraw.Draw(image)
    draw.polygon(((S / 2, 80), (S - 48, 920), (48, 920)), fill="#ffc34d")
    draw.rounded_rectangle((462, 360, 562, 670), radius=50, fill="#15181d")
    draw.ellipse((452, 730, 572, 850), fill="#15181d")
    return image


def save(image, name, size):
    image.resize((size, size), Image.LANCZOS).save(OUT / name)


OUT.mkdir(parents=True, exist_ok=True)
icon = app_icon()
save(icon, "32x32.png", 32)
save(icon, "128x128.png", 128)
save(icon, "128x128@2x.png", 256)
save(icon, "icon.png", 512)
icon.save(OUT / "icon.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])
save(warning_icon(), "warning.png", 96)
