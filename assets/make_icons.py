"""Draws every icon the app uses. Needs Pillow: python assets/make_icons.py"""

from pathlib import Path

from PIL import Image, ImageDraw

HERE = Path(__file__).parent
S = 1024  # drawing size; results are scaled down from it


def bell(color, scale=1.0):
    """A bell whose clapper sits below the rim, centred on a transparent square."""
    image = Image.new("RGBA", (S, S))
    d = ImageDraw.Draw(image)
    d.ellipse((452, 70, 572, 190), fill=color)  # knob
    d.pieslice((262, 130, 762, 630), 180, 360, fill=color)  # dome
    d.polygon([(262, 378), (762, 378), (800, 640), (224, 640)], fill=color)  # body
    d.polygon([(224, 636), (800, 636), (890, 760), (134, 760)], fill=color)  # flare
    d.rounded_rectangle((112, 730, 912, 806), 38, fill=color)  # rim
    d.pieslice((402, 742, 622, 962), 0, 180, fill=color)  # clapper
    d.rectangle((380, 806, 644, 846), fill=(0, 0, 0, 0))  # gap above the clapper
    if scale != 1.0:
        size = round(S * scale)
        small = image.resize((size, size), Image.LANCZOS)
        image = Image.new("RGBA", (S, S))
        image.paste(small, ((S - size) // 2, (S - size) // 2))
    return image


def app_icon():
    tile = Image.new("RGBA", (S, S))
    ImageDraw.Draw(tile).rounded_rectangle((64, 64, 960, 960), 200, fill="#1d2433")
    return Image.alpha_composite(tile, bell("#ffb224", 0.62))


def save(image, size, name):
    image.resize((size, size), Image.LANCZOS).save(HERE / name, optimize=True)


icon = app_icon()
save(icon, 1024, "icon-1024.png")
save(icon, 256, "icon-256.png")
icon.save(HERE / "icon.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 48, 64, 128, 256)])
save(bell("#ffb224"), 32, "tray.png")
save(bell("#000000", 0.9), 44, "menubar.png")

store = HERE.parent / "packaging" / "windows-store" / "images"
store.mkdir(parents=True, exist_ok=True)
for name, base in (("StoreLogo", 50), ("Square150x150Logo", 150), ("Square44x44Logo", 44)):
    for scale in (100, 200, 400):
        save(icon, base * scale // 100, store / f"{name}.scale-{scale}.png")
for size in (16, 24, 32, 48, 256):
    for form in ("", "_altform-unplated", "_altform-lightunplated"):
        save(icon, size, store / f"Square44x44Logo.targetsize-{size}{form}.png")

# iPhone icons are full squares without transparency; iOS rounds the corners itself.
square = Image.alpha_composite(Image.new("RGBA", (S, S), "#1d2433"), bell("#ffb224", 0.62))
appicon = HERE.parent / "ios" / "App" / "Assets.xcassets" / "AppIcon.appiconset"
appicon.mkdir(parents=True, exist_ok=True)
square.convert("RGB").save(appicon / "icon.png", optimize=True)
(appicon / "Contents.json").write_text(
    '{"images":[{"filename":"icon.png","idiom":"universal","platform":"ios","size":"1024x1024"}],'
    '"info":{"author":"xcode","version":1}}\n',
    newline="\n",
)
(appicon.parent / "Contents.json").write_text('{"info":{"author":"xcode","version":1}}\n', newline="\n")

# Android cuts its icons to different shapes, which only leaves the middle for the bell.
mipmap = HERE.parent / "android" / "app" / "src" / "main" / "res" / "mipmap-xxxhdpi"
mipmap.mkdir(parents=True, exist_ok=True)
bell("#ffb224", 0.42).resize((432, 432), Image.LANCZOS).save(mipmap / "ic_foreground.png", optimize=True)
