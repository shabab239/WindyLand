"""Store tile and logo images from the app icon.

    python make_logos.py <icon.png> <Assets folder>

Writes the plain sizes plus scale-200 versions (the Store wants them sharp
on high-DPI screens); the icon is centred on a transparent canvas.
"""

import sys
from pathlib import Path

from PIL import Image

src = Image.open(sys.argv[1]).convert("RGBA")
out = Path(sys.argv[2])
out.mkdir(parents=True, exist_ok=True)

# name: (width, height, share of the shorter side the icon fills)
SIZES = {
    "StoreLogo": (50, 50, 1.0),
    "Square44x44Logo": (44, 44, 1.0),
    "Square150x150Logo": (150, 150, 0.66),
    "Wide310x150Logo": (310, 150, 0.66),
}

for name, (w, h, k) in SIZES.items():
    for scale, suffix in ((1, ""), (2, ".scale-200")):
        W, H = w * scale, h * scale
        side = round(min(W, H) * k)
        icon = src.resize((side, side), Image.LANCZOS)
        canvas = Image.new("RGBA", (W, H), (0, 0, 0, 0))
        canvas.alpha_composite(icon, ((W - side) // 2, (H - side) // 2))
        canvas.save(out / f"{name}{suffix}.png")
print("logos written to", out)
