#!/usr/bin/env python3
"""Generate adaptive launcher icons and Play artwork with uv run scripts/android_icon.py."""

import math
import re

import app_icon
from macos_icon import LAYERS

APP = app_icon.ROOT / "apps" / "android" / "app"
RES = APP / "src" / "main" / "res"
VIOLET = app_icon.MOBILE
LIGHT = app_icon.whiten(VIOLET, 0.14)
NS = "http://schemas.android.com/apk/res/android"


def hex_color(rgb):
    return "#{:02x}{:02x}{:02x}".format(*rgb)


def vector(rows, monochrome):
    # 54 grid units at 2 dp each. Even the outer corners must fit the 33 dp radius.
    offset = (54 - app_icon.SIZE) // 2
    paths = []
    for name, chars, color in LAYERS:
        runs = []
        for y, row in enumerate(rows):
            for match in re.finditer(f"[{chars}]+", row):
                start, end = match.span()
                for x in (start, end):
                    for edge in (y, y + 1):
                        if math.hypot(x + offset - 27, edge + offset - 27) * 2 > 33:
                            raise ValueError(f"{name} exceeds the adaptive icon safe zone")
                runs.append(f"M{start + offset} {y + offset}h{end-start}v1h{start-end}z")
        # The launcher tints the alpha mask. Retain the facets and contrast with the glyphs.
        fill = hex_color(color(app_icon.MOBILE))
        if monochrome:
            fill = {"left": "#66ffffff", "right": "#aaffffff"}.get(name, "#ffffff")
        paths.append(f'    <path android:fillColor="{fill}" android:pathData="{"".join(runs)}"/>')
    return (
        f'<vector xmlns:android="{NS}" android:width="108dp" android:height="108dp"\n'
        '    android:viewportWidth="54" android:viewportHeight="54">\n'
        + "\n".join(paths) + "\n</vector>\n"
    )


def play_icon():
    # Play applies its own mask. Centre a 448 px grid on the full-bleed gradient.
    mark = app_icon.scale_up(app_icon.load_grid(app_icon.MOBILE, app_icon.WHITE), 14)
    margin = (512 - len(mark)) // 2
    pixels = []
    for y in range(512):
        rgb = tuple(round(a + (b - a) * y / 511) for a, b in zip(LIGHT, VIOLET))
        row = [(*rgb, 255)] * 512
        if margin <= y < margin + len(mark):
            for x, pixel in enumerate(mark[y - margin], start=margin):
                if pixel[3]:
                    row[x] = pixel
        pixels.append(row)
    return app_icon.png_bytes(pixels)


def main():
    rows = app_icon.LOGO.read_text(encoding="utf-8").splitlines()
    drawable = RES / "drawable"
    mipmap = RES / "mipmap-anydpi"
    for directory in (drawable, mipmap):
        directory.mkdir(parents=True, exist_ok=True)
    (drawable / "ic_launcher_background.xml").write_text(f"""<shape xmlns:android="{NS}" android:shape="rectangle">
    <gradient android:angle="270" android:startColor="{hex_color(LIGHT)}" android:endColor="{hex_color(VIOLET)}"/>
</shape>
""")
    (drawable / "ic_launcher_foreground.xml").write_text(vector(rows, False))
    (drawable / "ic_launcher_monochrome.xml").write_text(vector(rows, True))
    for name in ("ic_launcher", "ic_launcher_round"):
        (mipmap / f"{name}.xml").write_text(f"""<adaptive-icon xmlns:android="{NS}">
    <background android:drawable="@drawable/ic_launcher_background"/>
    <foreground android:drawable="@drawable/ic_launcher_foreground"/>
    <monochrome android:drawable="@drawable/ic_launcher_monochrome"/>
</adaptive-icon>
""")
    (APP / "ic_launcher-playstore.png").write_bytes(play_icon())


if __name__ == "__main__":
    main()
