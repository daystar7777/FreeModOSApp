#!/usr/bin/env python3
"""Generate crisp, bespoke 64x64 RGBA PNG icons (<= 32 KiB) for FreeModOS App Store apps."""
from __future__ import annotations

import json
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]


def hex_rgb(s: str) -> tuple[int, int, int]:
    s = s.lstrip("#")
    return int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16)


def blend(c1: tuple[int, int, int], c2: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    return (
        int(c1[0] + (c2[0] - c1[0]) * t),
        int(c1[1] + (c2[1] - c1[1]) * t),
        int(c1[2] + (c2[2] - c1[2]) * t),
    )


def render_icon(kind: str, primary: str, accent: str, badge: str) -> Image.Image:
    # Supersample 4x (256x256 -> 64x64) for crisp anti-aliased icons.
    S = 256
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    c1 = hex_rgb(primary)
    c2 = hex_rgb(accent)
    dark = blend(c1, (10, 14, 24), 0.35)

    # Rounded square gradient background
    grad = Image.new("RGBA", (S, S))
    px = grad.load()
    for y in range(S):
        for x in range(S):
            t = (x * 0.35 + y * 0.65) / S
            r, g, b = blend(c1, dark, min(1.0, max(0.0, t)))
            px[x, y] = (r, g, b, 255)

    mask = Image.new("L", (S, S), 0)
    md = ImageDraw.Draw(mask)
    md.rounded_rectangle([12, 12, S - 12, S - 12], radius=52, fill=255)
    img.paste(grad, (0, 0), mask)

    d = ImageDraw.Draw(img)
    # Subtle glossy highlight border
    d.rounded_rectangle([14, 14, S - 14, S - 14], radius=50, outline=(*c2, 180), width=6)

    white = (248, 250, 252, 245)
    soft = (*c2, 235)
    panel = (15, 23, 42, 175)

    # Distinctive vector emblem per app category/type
    if kind == "archive":
        d.rounded_rectangle([46, 52, 210, 198], radius=20, fill=panel, outline=soft, width=8)
        for y in range(66, 170, 20):
            d.rectangle([118, y, 138, y + 10], fill=soft)
        d.rounded_rectangle([106, 152, 150, 184], radius=8, fill=white)
    elif kind == "document":
        d.rounded_rectangle([58, 38, 198, 216], radius=18, fill=white)
        d.polygon([(156, 38), (198, 80), (156, 80)], fill=soft)
        for y in (100, 126, 152, 178):
            d.rounded_rectangle([78, y, 176 if y != 178 else 140, y + 12], radius=6, fill=(*c1, 220))
    elif kind == "code":
        d.rounded_rectangle([40, 48, 216, 208], radius=22, fill=panel, outline=soft, width=6)
        d.line([(92, 96), (64, 128), (92, 160)], fill=soft, width=14, joint="curve")
        d.line([(164, 96), (192, 128), (164, 160)], fill=soft, width=14, joint="curve")
        d.line([(140, 84), (116, 172)], fill=white, width=12)
    elif kind == "lock":
        d.arc([78, 42, 178, 142], start=180, end=360, fill=white, width=18)
        d.rounded_rectangle([54, 108, 202, 214], radius=22, fill=panel, outline=soft, width=8)
        d.ellipse([110, 136, 146, 172], fill=soft)
        d.rectangle([121, 164, 135, 196], fill=soft)
    elif kind == "database":
        for y in (156, 114, 72):
            d.rounded_rectangle([54, y, 202, y + 42], radius=16, fill=panel, outline=soft, width=7)
        d.ellipse([54, 50, 202, 94], fill=soft, outline=white, width=5)
    elif kind == "diff":
        d.rounded_rectangle([40, 56, 122, 200], radius=14, fill=panel, outline=soft, width=6)
        d.rounded_rectangle([134, 56, 216, 200], radius=14, fill=panel, outline=white, width=6)
        d.rectangle([58, 92, 104, 108], fill=(74, 222, 128, 255))
        d.rectangle([58, 124, 96, 140], fill=soft)
        d.rectangle([152, 92, 198, 108], fill=(251, 113, 133, 255))
        d.rectangle([152, 124, 194, 140], fill=white)
    elif kind == "image":
        d.rounded_rectangle([40, 50, 216, 206], radius=20, fill=panel, outline=soft, width=7)
        d.ellipse([70, 74, 108, 112], fill=(253, 224, 71, 255))
        d.polygon([(52, 194), (112, 122), (154, 166), (178, 140), (204, 194)], fill=soft)
    elif kind == "treemap":
        d.rounded_rectangle([44, 44, 144, 144], radius=14, fill=soft)
        d.rounded_rectangle([154, 44, 212, 112], radius=14, fill=white)
        d.rounded_rectangle([154, 122, 212, 212], radius=14, fill=(251, 191, 36, 240))
        d.rounded_rectangle([44, 154, 144, 212], radius=14, fill=(96, 165, 250, 240))
    elif kind == "calc":
        d.rounded_rectangle([54, 38, 202, 218], radius=20, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([70, 54, 186, 98], radius=10, fill=soft)
        for r in range(3):
            for col in range(3):
                bx = 72 + col * 40
                by = 114 + r * 32
                d.rounded_rectangle([bx, by, bx + 30, by + 22], radius=6, fill=white if (r, col) != (2, 2) else (251, 191, 36, 255))
    elif kind == "puzzle":
        coords = [(52, 52, soft), (132, 52, white), (52, 132, white), (132, 132, soft)]
        for x, y, col in coords:
            d.rounded_rectangle([x, y, x + 72, y + 72], radius=14, fill=col)
        d.ellipse([114, 76, 144, 106], fill=soft)
        d.ellipse([76, 114, 106, 144], fill=white)
    elif kind == "tools":
        d.rounded_rectangle([42, 46, 214, 210], radius=22, fill=panel, outline=soft, width=7)
        d.ellipse([72, 76, 142, 146], outline=soft, width=16)
        d.line([(132, 136), (186, 190)], fill=white, width=22)
    elif kind == "clipboard":
        d.rounded_rectangle([58, 52, 198, 216], radius=18, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([92, 34, 164, 68], radius=12, fill=soft)
        for y in (92, 126, 160):
            d.rounded_rectangle([80, y, 176, y + 14], radius=7, fill=white)
    elif kind == "annotate":
        d.rounded_rectangle([42, 46, 214, 210], radius=20, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([66, 72, 152, 142], radius=10, outline=(251, 191, 36, 255), width=10)
        d.line([(122, 174), (190, 96)], fill=white, width=14)
        d.polygon([(194, 90), (168, 96), (186, 116)], fill=white)
    elif kind == "share":
        d.ellipse([54, 104, 102, 152], fill=white)
        d.ellipse([156, 56, 204, 104], fill=soft)
        d.ellipse([156, 152, 204, 200], fill=soft)
        d.line([(96, 118), (162, 86)], fill=white, width=12)
        d.line([(96, 138), (162, 170)], fill=white, width=12)
    elif kind == "cards":
        d.rounded_rectangle([46, 76, 176, 196], radius=18, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([80, 52, 210, 172], radius=18, fill=white, outline=soft, width=6)
        d.rounded_rectangle([104, 86, 186, 102], radius=6, fill=(*c1, 230))
        d.rounded_rectangle([104, 114, 166, 128], radius=6, fill=soft)
    elif kind == "chat":
        d.rounded_rectangle([44, 54, 212, 176], radius=28, fill=panel, outline=soft, width=8)
        d.polygon([(74, 174), (74, 212), (118, 174)], fill=soft)
        for x in (92, 128, 164):
            d.ellipse([x - 12, 103, x + 12, 127], fill=white)
    elif kind == "api":
        d.rounded_rectangle([40, 56, 216, 200], radius=20, fill=panel, outline=soft, width=7)
        d.line([(66, 104), (186, 104)], fill=soft, width=14)
        d.polygon([(196, 104), (168, 84), (168, 124)], fill=soft)
        d.line([(190, 152), (70, 152)], fill=white, width=14)
        d.polygon([(60, 152), (88, 132), (88, 172)], fill=white)
    elif kind == "rss":
        d.ellipse([58, 162, 98, 202], fill=white)
        d.arc([20, 96, 164, 240], start=270, end=360, fill=soft, width=18)
        d.arc([-24, 48, 212, 284], start=270, end=360, fill=white, width=18)
    elif kind == "rename":
        d.rounded_rectangle([40, 74, 216, 182], radius=18, fill=panel, outline=soft, width=7)
        d.rectangle([124, 92, 134, 164], fill=white)
        d.rectangle([108, 88, 150, 98], fill=white)
        d.rectangle([108, 158, 150, 168], fill=white)
        d.rounded_rectangle([58, 114, 110, 142], radius=6, fill=soft)
        d.rounded_rectangle([148, 114, 198, 142], radius=6, fill=(74, 222, 128, 240))
    elif kind == "chess":
        for r in range(4):
            for col in range(4):
                x = 48 + col * 40
                y = 48 + r * 40
                fill = (241, 245, 249, 235) if (r + col) % 2 == 0 else (30, 41, 59, 235)
                d.rectangle([x, y, x + 40, y + 40], fill=fill)
        d.rounded_rectangle([48, 48, 208, 208], radius=10, outline=soft, width=8)
        # Crown silhouette in center
        d.polygon([(82, 166), (76, 106), (108, 132), (128, 86), (148, 132), (180, 106), (174, 166)], fill=soft, outline=panel, width=5)
    elif kind == "mdok":
        d.rounded_rectangle([46, 38, 210, 218], radius=20, fill=white, outline=soft, width=8)
        d.polygon([(70, 168), (70, 88), (94, 88), (128, 134), (162, 88), (186, 88), (186, 168), (162, 168), (162, 122), (128, 164), (94, 122), (94, 168)], fill=(*c1, 245))
    elif kind == "wiki":
        d.ellipse([54, 62, 106, 114], fill=soft)
        d.ellipse([150, 56, 202, 108], fill=white)
        d.ellipse([102, 148, 154, 200], fill=soft)
        d.line([(96, 94), (156, 84)], fill=white, width=10)
        d.line([(86, 108), (118, 156)], fill=white, width=10)
        d.line([(166, 104), (138, 156)], fill=white, width=10)
    elif kind == "calendar":
        d.rounded_rectangle([46, 56, 210, 210], radius=20, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([46, 56, 210, 104], radius=20, fill=soft)
        d.rectangle([82, 38, 98, 72], fill=white)
        d.rectangle([158, 38, 174, 72], fill=white)
        for r in range(2):
            for col in range(3):
                bx = 68 + col * 44
                by = 122 + r * 36
                d.rounded_rectangle([bx, by, bx + 28, by + 22], radius=6, fill=white if (r, col) != (0, 2) else (251, 191, 36, 255))
    elif kind == "sheet":
        d.rounded_rectangle([44, 48, 212, 208], radius=18, fill=panel, outline=soft, width=7)
        d.rectangle([50, 54, 206, 90], fill=soft)
        for x in (102, 154):
            d.line([(x, 54), (x, 202)], fill=white, width=6)
        for y in (128, 166):
            d.line([(50, y), (206, y)], fill=white, width=6)
    elif kind == "pdfcraft":
        d.rounded_rectangle([48, 66, 158, 206], radius=14, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([98, 46, 208, 186], radius=14, fill=white, outline=soft, width=6)
        for y in (84, 112, 140):
            d.rounded_rectangle([116, y, 190, y + 12], radius=5, fill=(*c1, 230))
    elif kind == "hex":
        d.rounded_rectangle([42, 46, 214, 210], radius=20, fill=panel, outline=soft, width=7)
        for r in range(3):
            for col in range(3):
                bx = 62 + col * 48
                by = 72 + r * 42
                d.rounded_rectangle([bx, by, bx + 34, by + 24], radius=6, fill=soft if (r + col) % 2 == 0 else white)
    elif kind == "git":
        d.line([(88, 60), (88, 196)], fill=white, width=14)
        d.line([(88, 128), (168, 92)], fill=soft, width=12)
        d.line([(168, 92), (168, 156)], fill=soft, width=12)
        for cx, cy, col in [(88, 66, soft), (88, 190, white), (168, 92, white), (168, 156, soft)]:
            d.ellipse([cx - 18, cy - 18, cx + 18, cy + 18], fill=col, outline=panel, width=5)
    elif kind == "draw":
        d.rounded_rectangle([46, 48, 210, 208], radius=20, fill=panel, outline=soft, width=7)
        d.ellipse([64, 68, 134, 138], outline=soft, width=10)
        d.rounded_rectangle([118, 114, 192, 186], radius=10, outline=white, width=10)
    elif kind == "sprite":
        grid = [
            "00111100",
            "01111110",
            "11011011",
            "11111111",
            "01100110",
            "00111100",
        ]
        for r, row in enumerate(grid):
            for col, ch in enumerate(row):
                if ch == "1":
                    x = 48 + col * 20
                    y = 68 + r * 20
                    d.rectangle([x, y, x + 18, y + 18], fill=soft if r < 3 else white)
    elif kind == "audio":
        d.rounded_rectangle([42, 48, 214, 208], radius=20, fill=panel, outline=soft, width=7)
        heights = [26, 62, 108, 82, 124, 70, 96, 40]
        for i, hh in enumerate(heights):
            x = 62 + i * 18
            d.rounded_rectangle([x, 128 - hh // 2, x + 10, 128 + hh // 2], radius=5, fill=soft if i % 2 == 0 else white)
    elif kind == "imgbatch":
        d.rounded_rectangle([46, 68, 168, 194], radius=16, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([88, 48, 210, 174], radius=16, fill=panel, outline=white, width=7)
        d.polygon([(100, 162), (138, 108), (168, 142), (186, 120), (200, 162)], fill=soft)
    elif kind == "media":
        d.rounded_rectangle([40, 50, 216, 206], radius=22, fill=panel, outline=soft, width=7)
        d.polygon([(100, 86), (100, 170), (174, 128)], fill=white)
    elif kind == "dualpane":
        d.rounded_rectangle([40, 50, 122, 206], radius=14, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([134, 50, 216, 206], radius=14, fill=panel, outline=white, width=7)
        for y in (80, 112, 144, 176):
            d.rounded_rectangle([54, y, 108, y + 12], radius=5, fill=soft)
            d.rounded_rectangle([148, y, 202, y + 12], radius=5, fill=white)
    elif kind == "search":
        d.ellipse([54, 54, 164, 164], outline=white, width=16, fill=panel)
        d.line([(148, 148), (202, 202)], fill=soft, width=22)
    elif kind == "bench":
        d.rounded_rectangle([42, 48, 214, 208], radius=20, fill=panel, outline=soft, width=7)
        bars = [(72, 120, soft), (112, 82, white), (152, 148, (251, 191, 36, 255))]
        for x, top, col in bars:
            d.rounded_rectangle([x, top, x + 28, 188], radius=6, fill=col)
    elif kind == "download":
        d.line([(128, 52), (128, 152)], fill=white, width=18)
        d.polygon([(82, 128), (174, 128), (128, 178)], fill=soft)
        d.rounded_rectangle([56, 188, 200, 208], radius=8, fill=white)
    elif kind == "netprobe":
        d.ellipse([48, 48, 208, 208], outline=soft, width=10, fill=panel)
        d.ellipse([80, 80, 176, 176], outline=white, width=8)
        d.ellipse([114, 114, 142, 142], fill=soft)
        d.line([(128, 128), (186, 76)], fill=(74, 222, 128, 255), width=10)
    elif kind == "arcade":
        d.rounded_rectangle([44, 46, 212, 210], radius=22, fill=panel, outline=soft, width=7)
        for bx, by, col in [(74, 142, soft), (110, 142, soft), (146, 142, soft), (110, 106, white), (74, 70, (251, 191, 36, 255))]:
            d.rounded_rectangle([bx, by, bx + 32, by + 32], radius=6, fill=col)
    elif kind == "book":
        d.rounded_rectangle([46, 54, 128, 202], radius=14, fill=white, outline=soft, width=6)
        d.rounded_rectangle([128, 54, 210, 202], radius=14, fill=panel, outline=soft, width=6)
        for y in (84, 112, 140):
            d.rounded_rectangle([62, y, 112, y + 10], radius=4, fill=(*c1, 220))
            d.rounded_rectangle([144, y, 194, y + 10], radius=4, fill=soft)
    elif kind == "typing":
        d.rounded_rectangle([38, 66, 218, 190], radius=18, fill=panel, outline=soft, width=7)
        for r in range(2):
            for col in range(5):
                bx = 56 + col * 30
                by = 88 + r * 30
                d.rounded_rectangle([bx, by, bx + 22, by + 20], radius=5, fill=white if (r, col) != (0, 2) else soft)
        d.rounded_rectangle([84, 152, 172, 170], radius=6, fill=soft)
    elif kind == "snippet":
        d.rounded_rectangle([42, 48, 214, 208], radius=20, fill=panel, outline=soft, width=7)
        d.line([(86, 80), (66, 128), (86, 176)], fill=soft, width=14)
        d.line([(170, 80), (190, 128), (170, 176)], fill=soft, width=14)
        d.ellipse([112, 112, 144, 144], fill=white)
    elif kind == "photostudio":
        # Layered creative canvas + aperture brush emblem
        d.rounded_rectangle([40, 46, 216, 210], radius=22, fill=panel, outline=soft, width=7)
        d.polygon([(64, 176), (128, 146), (192, 176), (128, 202)], fill=(*c1, 240), outline=soft, width=4)
        d.polygon([(64, 144), (128, 114), (192, 144), (128, 170)], fill=soft, outline=white, width=4)
        d.polygon([(64, 110), (128, 80), (192, 110), (128, 136)], fill=white)
        d.ellipse([156, 56, 198, 98], fill=(244, 114, 182, 245), outline=white, width=4)
    elif kind == "wordstudio":
        # Rich document page with formatted W header and paragraph lines
        d.rounded_rectangle([52, 36, 204, 220], radius=18, fill=white)
        d.polygon([(158, 36), (204, 82), (158, 82)], fill=soft)
        d.rounded_rectangle([72, 62, 142, 92], radius=8, fill=(*c1, 240))
        for y, w_end in ((110, 184), (132, 184), (154, 160), (176, 184), (196, 136)):
            d.rounded_rectangle([72, y, w_end, y + 10], radius=5, fill=(*c1, 200))
    elif kind == "deckstudio":
        # 16:9 presentation slide with pie chart & bullet bars
        d.rounded_rectangle([34, 52, 222, 190], radius=18, fill=panel, outline=soft, width=7)
        d.rectangle([120, 190, 136, 214], fill=white)
        d.rounded_rectangle([84, 208, 172, 220], radius=6, fill=soft)
        d.pieslice([56, 84, 128, 156], start=0, end=270, fill=soft)
        d.pieslice([62, 78, 134, 150], start=270, end=360, fill=white)
        for y in (88, 114, 140):
            d.rounded_rectangle([144, y, 200, y + 12], radius=6, fill=white)
    elif kind == "gridstudio":
        # Multi-sheet spreadsheet grid with emerald header & mini bar chart
        d.rounded_rectangle([38, 42, 218, 214], radius=18, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([46, 50, 210, 86], radius=10, fill=soft)
        for x in (100, 154):
            d.line([(x, 86), (x, 206)], fill=(*c2, 160), width=4)
        for y in (126, 166):
            d.line([(46, y), (210, y)], fill=(*c2, 160), width=4)
        d.rectangle([162, 152, 174, 196], fill=white)
        d.rectangle([178, 132, 190, 196], fill=(250, 204, 21, 255))
        d.rectangle([194, 112, 204, 196], fill=soft)
    elif kind == "vectorstudio":
        # Bezier curve with control handles & pen nib
        d.rounded_rectangle([40, 44, 216, 212], radius=22, fill=panel, outline=soft, width=7)
        d.arc([58, 76, 198, 216], start=200, end=340, fill=white, width=10)
        d.line([(66, 116), (128, 76)], fill=soft, width=5)
        d.line([(128, 76), (190, 116)], fill=soft, width=5)
        d.ellipse([54, 104, 78, 128], fill=soft, outline=white, width=4)
        d.ellipse([178, 104, 202, 128], fill=soft, outline=white, width=4)
        d.rectangle([116, 64, 140, 88], fill=(251, 191, 36, 255), outline=white, width=4)
        d.polygon([(128, 124), (104, 186), (128, 172), (152, 186)], fill=white)
    elif kind == "subtitle":
        # Video frame with bold CC / kinetic subtitle bars & waveform ticks
        d.rounded_rectangle([38, 48, 218, 176], radius=20, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([62, 118, 134, 138], radius=7, fill=(250, 204, 21, 255))
        d.rounded_rectangle([144, 118, 194, 138], radius=7, fill=white)
        d.rounded_rectangle([78, 148, 178, 162], radius=6, fill=soft)
        for i, h in enumerate([14, 26, 20, 32, 18, 28, 16]):
            x = 58 + i * 22
            d.rounded_rectangle([x, 206 - h, x + 10, 206], radius=4, fill=soft if i % 2 == 0 else white)
    elif kind == "reel":
        # 9:16 vertical shorts phone frame with framing brackets & play triangle
        d.rounded_rectangle([72, 34, 184, 222], radius=24, fill=panel, outline=soft, width=8)
        d.polygon([(108, 92), (108, 148), (156, 120)], fill=white)
        d.rounded_rectangle([92, 168, 164, 184], radius=6, fill=(250, 204, 21, 255))
        d.rounded_rectangle([104, 192, 152, 202], radius=5, fill=soft)
        d.line([(44, 72), (44, 48), (64, 48)], fill=white, width=8)
        d.line([(212, 184), (212, 208), (192, 208)], fill=white, width=8)
    elif kind == "screencast":
        # Studio window with concentric click-ripple halo + crisp cursor arrow
        d.rounded_rectangle([38, 46, 218, 206], radius=22, fill=panel, outline=soft, width=7)
        d.ellipse([58, 66, 158, 166], outline=(250, 204, 21, 230), width=7)
        d.ellipse([80, 88, 136, 144], outline=soft, width=6)
        d.polygon([(112, 112), (112, 194), (138, 168), (162, 196), (176, 184), (152, 156), (186, 154)], fill=white, outline=panel, width=4)
    elif kind == "colorwheel":
        # DaVinci-style 3-way color grading wheels triad
        d.rounded_rectangle([38, 44, 218, 212], radius=22, fill=panel, outline=soft, width=6)
        d.ellipse([96, 56, 160, 120], outline=(56, 189, 248, 255), width=12)
        d.ellipse([54, 128, 118, 192], outline=(251, 146, 60, 255), width=12)
        d.ellipse([138, 128, 202, 192], outline=(244, 114, 182, 255), width=12)
        for cx, cy in ((128, 88), (86, 160), (170, 160)):
            d.ellipse([cx - 8, cy - 8, cx + 8, cy + 8], fill=white)
    elif kind == "storyboard":
        # 2x2 storyboard panels with bold camera pan arrow
        d.rounded_rectangle([38, 44, 218, 212], radius=20, fill=panel, outline=soft, width=7)
        for bx, by in ((52, 60), (134, 60), (52, 134), (134, 134)):
            d.rounded_rectangle([bx, by, bx + 70, by + 54], radius=8, fill=(30, 41, 59, 240), outline=white, width=4)
        d.line([(66, 87), (108, 87)], fill=(250, 204, 21, 255), width=8)
        d.polygon([(114, 87), (98, 76), (98, 98)], fill=(250, 204, 21, 255))
        d.ellipse([156, 74, 182, 100], fill=soft)
        d.polygon([(64, 178), (86, 150), (110, 178)], fill=soft)
        d.rectangle([148, 152, 190, 172], fill=white)
    elif kind == "tilemap":
        # 3x3 crisp RPG pixel tilemap grid
        d.rounded_rectangle([42, 42, 214, 214], radius=20, fill=panel, outline=soft, width=7)
        colors = [
            (74, 222, 128, 245), (74, 222, 128, 245), (56, 189, 248, 245),
            (251, 191, 36, 245), (148, 163, 184, 245), (56, 189, 248, 245),
            (74, 222, 128, 245), (251, 191, 36, 245), (244, 114, 182, 245),
        ]
        for idx, col in enumerate(colors):
            r, col_i = divmod(idx, 3)
            x = 58 + col_i * 48
            y = 58 + r * 48
            d.rounded_rectangle([x, y, x + 42, y + 42], radius=8, fill=col)
    elif kind == "voxel":
        # Shaded 3D isometric voxel cube cluster
        top = [(128, 46), (196, 84), (128, 122), (60, 84)]
        left = [(60, 84), (128, 122), (128, 202), (60, 164)]
        right = [(196, 84), (196, 164), (128, 202), (128, 122)]
        d.polygon(top, fill=white, outline=panel, width=5)
        d.polygon(left, fill=soft, outline=panel, width=5)
        d.polygon(right, fill=(*c1, 245), outline=panel, width=5)
        # Mini stacked voxel highlight
        d.polygon([(128, 46), (162, 65), (128, 84), (94, 65)], fill=(250, 204, 21, 255))
    elif kind == "retrosfx":
        # Glowing retro square-wave chiptune synth pulse
        d.rounded_rectangle([38, 48, 218, 208], radius=22, fill=panel, outline=soft, width=7)
        pts = [(54, 148), (80, 148), (80, 84), (118, 84), (118, 172), (156, 172), (156, 98), (186, 98), (186, 148), (202, 148)]
        d.line(pts, fill=soft, width=12, joint="curve")
        d.line([(54, 128), (202, 128)], fill=(255, 255, 255, 90), width=4)
    elif kind == "particles":
        # Radial glowing VFX burst + spark trails
        d.rounded_rectangle([38, 44, 218, 212], radius=22, fill=panel, outline=soft, width=7)
        d.ellipse([96, 96, 160, 160], fill=(251, 146, 60, 240))
        d.ellipse([110, 110, 146, 146], fill=white)
        for sx, sy, sr, sc in [
            (72, 76, 12, soft), (182, 74, 10, (250, 204, 21, 255)),
            (66, 152, 9, white), (188, 148, 13, soft),
            (128, 58, 10, white), (104, 186, 8, (251, 146, 60, 255)), (164, 186, 9, white),
        ]:
            d.ellipse([sx - sr, sy - sr, sx + sr, sy + sr], fill=sc)
    elif kind == "inkpen":
        # Manga G-Pen nib + sweeping tapered ink stroke & halftone dots
        d.rounded_rectangle([40, 44, 216, 212], radius=22, fill=panel, outline=soft, width=7)
        d.polygon([(128, 52), (170, 138), (142, 198), (114, 198), (86, 138)], fill=white, outline=soft, width=6)
        d.line([(128, 56), (128, 132)], fill=panel, width=7)
        d.ellipse([118, 124, 138, 144], fill=panel)
        for dx in (62, 194):
            for dy in (78, 104, 130):
                d.ellipse([dx - 6, dy - 6, dx + 6, dy + 6], fill=soft)
    elif kind == "moodboard":
        # Overlapping pinned reference cards + color swatch dots
        d.rounded_rectangle([38, 44, 218, 212], radius=20, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([54, 58, 134, 128], radius=10, fill=soft, outline=white, width=4)
        d.rounded_rectangle([118, 78, 202, 154], radius=10, fill=white, outline=soft, width=5)
        d.rounded_rectangle([62, 138, 138, 182], radius=8, fill=(250, 204, 21, 240))
        for i, col in enumerate([(56, 189, 248, 255), (244, 114, 182, 255), (74, 222, 128, 255)]):
            cx = 152 + i * 20
            d.ellipse([cx - 7, 174, cx + 7, 188], fill=col)
    elif kind == "mannequin":
        # Articulated 3D artist pose figure with glowing joints
        d.rounded_rectangle([40, 44, 216, 212], radius=22, fill=panel, outline=soft, width=7)
        d.ellipse([110, 56, 146, 92], fill=white)
        d.line([(128, 92), (128, 144)], fill=white, width=14)
        d.line([(128, 106), (82, 122)], fill=soft, width=11)
        d.line([(128, 106), (176, 90)], fill=soft, width=11)
        d.line([(128, 144), (96, 194)], fill=white, width=12)
        d.line([(128, 144), (164, 192)], fill=white, width=12)
        for cx, cy in ((128, 106), (128, 144), (82, 122), (176, 90), (96, 194), (164, 192)):
            d.ellipse([cx - 8, cy - 8, cx + 8, cy + 8], fill=(250, 204, 21, 255))
    elif kind == "totp":
        # 2FA security shield with radial 30s countdown ring & 6-dot OTP grid
        d.polygon([(128, 38), (204, 68), (192, 166), (128, 218), (64, 166), (52, 68)], fill=panel, outline=soft, width=8)
        d.arc([76, 72, 180, 176], start=270, end=170, fill=(74, 222, 128, 255), width=12)
        for dx in (104, 128, 152):
            for dy in (110, 136):
                d.ellipse([dx - 7, dy - 7, dx + 7, dy + 7], fill=white)
    elif kind == "filecrypt":
        # Encrypted file vault with padlock & gold AEAD authentication seal
        d.rounded_rectangle([46, 40, 184, 212], radius=18, fill=panel, outline=soft, width=7)
        for y in (72, 98, 124):
            d.rounded_rectangle([66, y, 158, y + 12], radius=5, fill=(*c2, 170))
        d.arc([128, 114, 192, 178], start=180, end=360, fill=white, width=12)
        d.rounded_rectangle([116, 144, 204, 214], radius=16, fill=(250, 204, 21, 245), outline=panel, width=5)
        d.ellipse([150, 166, 170, 186], fill=panel)
    elif kind == "cert":
        # X.509 certificate document with verified rosette badge
        d.rounded_rectangle([42, 46, 214, 184], radius=18, fill=panel, outline=soft, width=7)
        for y, endx in ((72, 190), (98, 164), (124, 142)):
            d.rounded_rectangle([64, y, endx, y + 12], radius=5, fill=white)
        d.polygon([(148, 166), (140, 218), (164, 202), (188, 218), (180, 166)], fill=soft)
        d.ellipse([136, 122, 194, 180], fill=(74, 222, 128, 255), outline=white, width=6)
        d.line([(152, 152), (162, 164), (180, 140)], fill=panel, width=8, joint="curve")
    elif kind == "kanban":
        # 3-column kanban board with priority colored task cards
        d.rounded_rectangle([36, 44, 220, 212], radius=20, fill=panel, outline=soft, width=7)
        cols = [
            (50, [(62, 100, soft), (110, 146, white), (156, 192, (251, 191, 36, 255))]),
            (104, [(62, 108, (244, 114, 182, 255)), (118, 158, white)]),
            (158, [(62, 98, (74, 222, 128, 255)), (108, 144, (74, 222, 128, 255)), (154, 188, soft)]),
        ]
        for cx, cards in cols:
            for y0, y1, col in cards:
                d.rounded_rectangle([cx, y0, cx + 46, y1], radius=8, fill=col)
    elif kind == "diagram":
        # Flowchart nodes (rounded + diamond + DB cylinder) with connectors
        d.rounded_rectangle([38, 44, 218, 212], radius=20, fill=panel, outline=soft, width=6)
        d.line([(92, 92), (128, 128)], fill=white, width=7)
        d.line([(128, 128), (172, 168)], fill=white, width=7)
        d.line([(128, 128), (176, 86)], fill=soft, width=7)
        d.rounded_rectangle([50, 62, 114, 102], radius=12, fill=soft, outline=white, width=4)
        d.polygon([(128, 98), (158, 128), (128, 158), (98, 128)], fill=(250, 204, 21, 255), outline=white, width=4)
        d.rounded_rectangle([148, 148, 204, 192], radius=14, fill=(74, 222, 128, 255), outline=white, width=4)
        d.ellipse([158, 62, 200, 104], fill=white)
    elif kind == "dataplot":
        # Analytics bars + glowing regression trendline & scatter points
        d.rounded_rectangle([38, 44, 218, 212], radius=20, fill=panel, outline=soft, width=7)
        for bx, top, col in ((58, 148, soft), (94, 120, soft), (130, 134, soft), (166, 92, white)):
            d.rounded_rectangle([bx, top, bx + 24, 192], radius=6, fill=col)
        d.line([(62, 142), (106, 110), (142, 118), (186, 74)], fill=(250, 204, 21, 255), width=9, joint="curve")
        for px, py in ((62, 142), (106, 110), (142, 118), (186, 74)):
            d.ellipse([px - 9, py - 9, px + 9, py + 9], fill=white, outline=(250, 204, 21, 255), width=4)
    elif kind == "promptbench":
        # A/B LLM prompt benchmark split cards + winning score meter
        d.rounded_rectangle([38, 48, 122, 186], radius=16, fill=panel, outline=soft, width=6)
        d.rounded_rectangle([134, 48, 218, 186], radius=16, fill=panel, outline=(74, 222, 128, 255), width=7)
        for y in (72, 98, 124):
            d.rounded_rectangle([54, y, 106, y + 12], radius=5, fill=soft)
            d.rounded_rectangle([150, y, 202, y + 12], radius=5, fill=white)
        d.rounded_rectangle([54, 152, 94, 168], radius=6, fill=(251, 191, 36, 255))
        d.rounded_rectangle([150, 152, 204, 168], radius=6, fill=(74, 222, 128, 255))
        d.rounded_rectangle([56, 198, 200, 212], radius=6, fill=soft)
    elif kind == "logscope":
        # Stacked green/amber/crimson severity histogram + structured log lines
        d.rounded_rectangle([38, 44, 218, 212], radius=20, fill=panel, outline=soft, width=7)
        bars = [
            (58, 44, 16, 0), (80, 56, 24, 12), (102, 34, 14, 0),
            (124, 40, 26, 36), (146, 48, 20, 18), (168, 52, 12, 0), (190, 38, 14, 8),
        ]
        for x, g_h, a_h, r_h in bars:
            y = 148
            d.rectangle([x, y - g_h, x + 14, y], fill=(74, 222, 128, 255))
            y -= g_h
            if a_h:
                d.rectangle([x, y - a_h, x + 14, y], fill=(250, 204, 21, 255))
                y -= a_h
            if r_h:
                d.rectangle([x, y - r_h, x + 14, y], fill=(244, 63, 94, 255))
        d.rounded_rectangle([56, 162, 144, 174], radius=5, fill=white)
        d.rounded_rectangle([56, 182, 196, 194], radius=5, fill=soft)
    elif kind == "goban":
        # Wooden Go board grid with shaded black & white stones
        d.rounded_rectangle([40, 40, 216, 216], radius=20, fill=(217, 167, 96, 255), outline=white, width=6)
        for i in range(4):
            pos = 68 + i * 40
            d.line([(68, pos), (188, pos)], fill=(60, 40, 20, 230), width=4)
            d.line([(pos, 68), (pos, 188)], fill=(60, 40, 20, 230), width=4)
        for cx, cy in ((108, 108), (148, 148), (108, 188)):
            d.ellipse([cx - 18, cy - 18, cx + 18, cy + 18], fill=(18, 22, 32, 255), outline=(100, 116, 139, 255), width=3)
        for cx, cy in ((148, 108), (108, 148), (188, 148)):
            d.ellipse([cx - 18, cy - 18, cx + 18, cy + 18], fill=(248, 250, 252, 255), outline=(148, 163, 184, 255), width=3)
    elif kind == "dungeon":
        # Roguelike glowing dungeon arch + crossed sword & ruby gem
        d.rounded_rectangle([40, 42, 216, 214], radius=22, fill=panel, outline=soft, width=7)
        d.chord([64, 56, 192, 184], start=180, end=360, fill=(30, 41, 59, 240), outline=soft, width=7)
        d.rectangle([64, 120, 192, 196], fill=(30, 41, 59, 240), outline=soft, width=6)
        d.line([(86, 174), (170, 90)], fill=white, width=14)
        d.line([(86, 90), (170, 174)], fill=white, width=14)
        d.polygon([(128, 96), (154, 132), (128, 168), (102, 132)], fill=(244, 63, 94, 255), outline=(250, 204, 21, 255), width=5)
    elif kind == "qrcode":
        # Crisp high-contrast QR code with 3 finder squares & data modules
        d.rounded_rectangle([38, 38, 218, 218], radius=22, fill=white, outline=soft, width=7)
        ink = (15, 23, 42, 255)
        for fx, fy in ((54, 54), (154, 54), (54, 154)):
            d.rectangle([fx, fy, fx + 48, fy + 48], outline=ink, width=9)
            d.rectangle([fx + 16, fy + 16, fx + 32, fy + 32], fill=ink)
        for mx, my in ((114, 62), (128, 84), (114, 114), (138, 114), (164, 114), (184, 128), (116, 146), (144, 154), (176, 154), (128, 178), (162, 182), (186, 182)):
            d.rectangle([mx, my, mx + 16, my + 16], fill=ink)
    elif kind == "pomodoro":
        # Glowing emerald circular Pomodoro focus ring + timer hand + streak dots
        d.rounded_rectangle([38, 42, 218, 214], radius=22, fill=panel, outline=soft, width=6)
        d.ellipse([60, 56, 196, 192], outline=(51, 65, 85, 230), width=14)
        d.arc([60, 56, 196, 192], start=270, end=195, fill=(52, 211, 153, 255), width=14)
        d.line([(128, 124), (128, 84)], fill=white, width=10)
        d.line([(128, 124), (160, 124)], fill=(250, 204, 21, 255), width=10)
        d.ellipse([118, 114, 138, 134], fill=white)
    elif kind == "ledger":
        # Envelope budget bars + golden coin emblem
        d.rounded_rectangle([38, 48, 218, 208], radius=22, fill=panel, outline=soft, width=7)
        d.rounded_rectangle([56, 70, 140, 88], radius=7, fill=(74, 222, 128, 255))
        d.rounded_rectangle([56, 102, 122, 120], radius=7, fill=soft)
        d.rounded_rectangle([56, 134, 152, 152], radius=7, fill=white)
        d.rounded_rectangle([56, 166, 108, 184], radius=7, fill=(250, 204, 21, 255))
        d.ellipse([142, 68, 202, 128], fill=(250, 204, 21, 255), outline=white, width=5)
        d.ellipse([156, 82, 188, 114], outline=panel, width=5)
    elif kind == "invoice":
        # Crisp white A4 invoice sheet with header bar, line items, and PAID badge
        d.rounded_rectangle([50, 36, 206, 220], radius=18, fill=white, outline=soft, width=6)
        d.rounded_rectangle([66, 54, 190, 84], radius=8, fill=(*c1, 240))
        for y, endx in ((102, 184), (126, 166), (150, 184)):
            d.rounded_rectangle([68, y, endx, y + 12], radius=5, fill=(100, 116, 139, 210))
        d.rounded_rectangle([118, 174, 190, 204], radius=9, fill=(34, 197, 94, 255))
        d.line([(134, 190), (146, 198), (174, 180)], fill=white, width=7, joint="curve")
    elif kind == "graphfunc":
        # Coordinate axes + glowing sine curve + parabola + intersection dot
        d.rounded_rectangle([38, 42, 218, 214], radius=22, fill=panel, outline=soft, width=6)
        d.line([(54, 128), (202, 128)], fill=(148, 163, 184, 170), width=5)
        d.line([(128, 56), (128, 200)], fill=(148, 163, 184, 170), width=5)
        sine = [(56, 128), (74, 86), (92, 74), (110, 96), (128, 128), (146, 160), (164, 182), (182, 166), (200, 128)]
        d.line(sine, fill=soft, width=10, joint="curve")
        parab = [(68, 72), (98, 136), (128, 164), (158, 136), (188, 72)]
        d.line(parab, fill=(250, 204, 21, 255), width=8, joint="curve")
        d.ellipse([142, 146, 164, 168], fill=white, outline=(244, 114, 182, 255), width=5)
    elif kind == "circuit":
        # PCB logic gate + glowing emerald copper traces + amber LED
        d.rounded_rectangle([38, 44, 218, 212], radius=22, fill=panel, outline=soft, width=7)
        d.line([(54, 96), (94, 96)], fill=(74, 222, 128, 255), width=9)
        d.line([(54, 160), (94, 160)], fill=(74, 222, 128, 255), width=9)
        d.line([(162, 128), (196, 128)], fill=(250, 204, 21, 255), width=9)
        d.rounded_rectangle([88, 76, 150, 180], radius=16, fill=(30, 41, 59, 255), outline=white, width=7)
        d.chord([112, 76, 172, 180], start=270, end=90, fill=(30, 41, 59, 255), outline=white, width=7)
        d.ellipse([180, 112, 208, 144], fill=(250, 204, 21, 255), outline=white, width=4)
    elif kind == "atom":
        # Luminous Bohr electron shell orbits + glowing nucleus
        d.rounded_rectangle([38, 42, 218, 214], radius=22, fill=panel, outline=soft, width=6)
        d.ellipse([54, 54, 202, 202], outline=(*c2, 170), width=6)
        d.ellipse([80, 80, 176, 176], outline=white, width=6)
        d.ellipse([110, 110, 146, 146], fill=(250, 204, 21, 255), outline=white, width=4)
        for ex, ey, col in ((128, 54, soft), (202, 128, (74, 222, 128, 255)), (54, 128, (244, 114, 182, 255)), (176, 128, white), (96, 92, soft)):
            d.ellipse([ex - 10, ey - 10, ex + 10, ey + 10], fill=col)
    elif kind == "citation":
        # Scholarly book + bold quotation badge + gold bookmark ribbon
        d.rounded_rectangle([46, 40, 210, 216], radius=20, fill=panel, outline=soft, width=7)
        d.rectangle([68, 40, 82, 216], fill=soft)
        d.polygon([(156, 40), (186, 40), (186, 108), (171, 92), (156, 108)], fill=(250, 204, 21, 255))
        d.ellipse([98, 106, 126, 134], fill=white)
        d.polygon([(112, 134), (126, 134), (110, 162), (100, 156)], fill=white)
        d.ellipse([142, 106, 170, 134], fill=white)
        d.polygon([(156, 134), (170, 134), (154, 162), (144, 156)], fill=white)
    elif kind == "feather":
        # Manuscript sheet with sweeping golden quill feather nib
        d.rounded_rectangle([46, 40, 198, 216], radius=18, fill=panel, outline=soft, width=7)
        for y, endx in ((76, 156), (104, 142), (132, 126), (160, 156)):
            d.rounded_rectangle([68, y, endx, y + 11], radius=5, fill=(148, 163, 184, 210))
        d.polygon([(206, 56), (144, 116), (118, 186), (166, 158), (212, 92)], fill=(250, 204, 21, 245), outline=white, width=4)
        d.line([(122, 182), (198, 74)], fill=panel, width=5)
    elif kind == "musicnote":
        # 5-line musical staff + beamed eighth notes
        d.rounded_rectangle([38, 44, 218, 212], radius=22, fill=panel, outline=soft, width=7)
        for y in (84, 106, 128, 150, 172):
            d.line([(54, y), (202, y)], fill=(148, 163, 184, 160), width=4)
        d.line([(106, 158), (106, 76)], fill=white, width=10)
        d.line([(168, 140), (168, 66)], fill=white, width=10)
        d.polygon([(102, 74), (172, 62), (172, 82), (102, 94)], fill=soft)
        d.ellipse([78, 144, 112, 172], fill=white)
        d.ellipse([140, 128, 174, 156], fill=(250, 204, 21, 255))
    elif kind == "regex":
        # Glowing regex slashes, dot-star badge & colored capture highlight bars
        d.rounded_rectangle([38, 48, 218, 208], radius=22, fill=panel, outline=soft, width=7)
        d.line([(74, 158), (94, 86)], fill=soft, width=12)
        d.line([(166, 158), (186, 86)], fill=soft, width=12)
        d.ellipse([98, 134, 116, 152], fill=white)
        d.line([(136, 94), (136, 134)], fill=(250, 204, 21, 255), width=9)
        d.line([(118, 104), (154, 124)], fill=(250, 204, 21, 255), width=9)
        d.line([(154, 104), (118, 124)], fill=(250, 204, 21, 255), width=9)
        d.rounded_rectangle([62, 174, 122, 190], radius=6, fill=(74, 222, 128, 255))
        d.rounded_rectangle([132, 174, 194, 190], radius=6, fill=(244, 114, 182, 255))
    elif kind == "numpad":
        # Split natural-language calc sheet with glowing emerald right answers
        d.rounded_rectangle([38, 44, 218, 212], radius=20, fill=panel, outline=soft, width=7)
        d.line([(138, 56), (138, 200)], fill=(148, 163, 184, 140), width=4)
        for y, lw, rw in ((72, 68, 48), (108, 54, 54), (144, 72, 44), (178, 58, 56)):
            d.rounded_rectangle([54, y, 54 + lw, y + 14], radius=5, fill=white)
            d.rounded_rectangle([148, y, 148 + rw, y + 14], radius=5, fill=(74, 222, 128, 255))
    elif kind == "playingcard":
        # Fanned ivory playing cards with crimson heart & obsidian spade pips
        d.rounded_rectangle([42, 60, 146, 202], radius=16, fill=(226, 232, 240, 240), outline=soft, width=5)
        d.rounded_rectangle([108, 44, 214, 196], radius=16, fill=white, outline=soft, width=6)
        # Crimson diamond on front card
        d.polygon([(161, 88), (189, 122), (161, 156), (133, 122)], fill=(239, 68, 68, 255))
        # Dark pip on back card
        d.ellipse([66, 98, 98, 130], fill=(15, 23, 42, 240))
    elif kind == "picross":
        # 4x4 crisp Nonogram/Sudoku logic grid with filled cobalt cells & X mark
        d.rounded_rectangle([40, 40, 216, 216], radius=20, fill=panel, outline=soft, width=7)
        filled = {(0, 1), (0, 2), (1, 0), (1, 1), (1, 2), (1, 3), (2, 1), (2, 2), (3, 1), (3, 2)}
        for r in range(4):
            for col in range(4):
                x = 56 + col * 36
                y = 56 + r * 36
                if (r, col) in filled:
                    d.rounded_rectangle([x, y, x + 30, y + 30], radius=6, fill=soft if r < 2 else white)
                else:
                    d.rounded_rectangle([x, y, x + 30, y + 30], radius=6, fill=(30, 41, 59, 230), outline=(71, 85, 105, 200), width=2)
                    if (r, col) in ((0, 0), (3, 3)):
                        d.line([(x + 8, y + 8), (x + 22, y + 22)], fill=(250, 204, 21, 240), width=4)
                        d.line([(x + 22, y + 8), (x + 8, y + 22)], fill=(250, 204, 21, 240), width=4)
    elif kind == "ontology":
        # Crash-safe dual-file storage base + glowing 3-node directed ontology knowledge graph
        d.rounded_rectangle([36, 36, 220, 220], radius=24, fill=panel, outline=soft, width=7)
        # Dual-file vault cylinder discs at bottom (.FM0 / .FM1)
        d.rounded_rectangle([62, 162, 194, 196], radius=14, fill=(16, 56, 46, 240), outline=(52, 211, 153, 255), width=5)
        d.line([(78, 179), (178, 179)], fill=(56, 189, 248, 220), width=4)
        # Ontology graph edges (directed + golden transitive inference arc)
        n_top = (128, 72)
        n_left = (78, 130)
        n_right = (178, 130)
        d.line([n_left, n_top], fill=soft, width=7)
        d.line([n_top, n_right], fill=soft, width=7)
        d.line([n_left, n_right], fill=(250, 204, 21, 255), width=7)
        d.line([n_left, (96, 162)], fill=(52, 211, 153, 200), width=5)
        d.line([n_right, (160, 162)], fill=(52, 211, 153, 200), width=5)
        # Glowing entity nodes
        for (cx, cy), fill_c in ((n_top, (56, 189, 248, 255)), (n_left, (52, 211, 153, 255)), (n_right, (167, 139, 250, 255))):
            d.ellipse([cx - 20, cy - 20, cx + 20, cy + 20], fill=fill_c, outline=white, width=5)
    elif kind == "agentherd":
        # Mission Control multi-agent swarm cockpit: central orchestrator hub + 4 colored lane rings + bus rails
        d.rounded_rectangle([32, 32, 224, 224], radius=28, fill=panel, outline=soft, width=7)
        # Bus rail lines radiating from central hub to 4 satellite worker lanes
        hub = (128, 128)
        sats = [
            ((72, 76), (56, 189, 248, 255)),    # Sky: Done / Planner
            ((184, 76), (167, 139, 250, 255)),  # Violet: Architect / DAG
            ((72, 180), (251, 191, 36, 255)),   # Amber: Working / Coder
            ((184, 180), (52, 211, 153, 255)),  # Emerald: Ready / fmonto
        ]
        # Outer ring connecting lanes (AgentBus loop)
        d.rounded_rectangle([68, 72, 188, 184], radius=22, outline=(71, 85, 105, 210), width=5)
        for pos, col in sats:
            d.line([hub, pos], fill=col, width=7)
        # Satellite worker nodes
        for (sx, sy), col in sats:
            d.ellipse([sx - 20, sy - 20, sx + 20, sy + 20], fill=col, outline=white, width=5)
        # Central golden-cyan orchestrator core
        d.ellipse([100, 100, 156, 156], fill=(15, 23, 42, 255), outline=(56, 189, 248, 255), width=7)
        d.ellipse([113, 113, 143, 143], fill=(250, 204, 21, 255))
    elif kind == "keyflux":
        # Redis-compatible KeyFlux emblem: 3 stacked crimson-coral in-memory KV discs + lightning bolt + stream sparks
        d.rounded_rectangle([32, 32, 224, 224], radius=28, fill=panel, outline=soft, width=7)
        # 3 layered diamond/slab tiers (bottom -> top)
        tiers = [
            (172, (153, 27, 27, 245), (248, 113, 113, 255)),
            (136, (185, 28, 28, 245), (252, 165, 165, 255)),
            (100, (220, 38, 38, 250), white),
        ]
        for cy, fill_c, out_c in tiers:
            poly = [(128, cy - 26), (198, cy), (128, cy + 26), (58, cy)]
            d.polygon(poly, fill=fill_c, outline=out_c)
            d.line(poly + [poly[0]], fill=out_c, width=4)
        # High-speed golden lightning bolt overlay (in-memory speed + flux)
        bolt = [(138, 52), (98, 128), (130, 128), (114, 202), (166, 114), (134, 114)]
        d.polygon(bolt, fill=(250, 204, 21, 255), outline=(15, 23, 42, 255))
        d.line(bolt + [bolt[0]], fill=(15, 23, 42, 255), width=4)
        # Accent stream/pubsub dots
        d.ellipse([54, 54, 72, 72], fill=(56, 189, 248, 255), outline=white, width=3)
        d.ellipse([184, 184, 202, 202], fill=(52, 211, 153, 255), outline=white, width=3)
    elif kind == "retromod":
        # MAME/Retro arcade gamepad + golden coin slot emblem
        d.rounded_rectangle([32, 42, 224, 152], radius=22, fill=panel, outline=soft, width=7)
        # Pixel screen scanlines inside cabinet bezel
        for y in range(62, 134, 14):
            d.line([(48, y), (208, y)], fill=(56, 189, 248, 100), width=4)
        # Arcade pixel invader/paddle motif
        d.rectangle([62, 82, 74, 116], fill=(52, 211, 153, 255))
        d.ellipse([118, 86, 138, 106], fill=(250, 204, 21, 255))
        d.rectangle([182, 74, 194, 108], fill=(251, 113, 133, 255))
        # Bottom arcade deck: D-pad left, coin slot center, 4 colored buttons right
        d.rounded_rectangle([36, 162, 220, 220], radius=16, fill=(20, 27, 45, 230), outline=white, width=4)
        d.rectangle([64, 174, 80, 208], fill=white)
        d.rectangle([55, 183, 89, 199], fill=white)
        d.rounded_rectangle([114, 174, 142, 208], radius=6, fill=(250, 204, 21, 255))
        d.ellipse([162, 174, 180, 192], fill=(52, 211, 153, 255))
        d.ellipse([186, 174, 204, 192], fill=(56, 189, 248, 255))
        d.ellipse([162, 194, 180, 212], fill=(251, 191, 36, 255))
        d.ellipse([186, 194, 204, 212], fill=(251, 113, 133, 255))
    else:
        d.rounded_rectangle([44, 44, 212, 212], radius=24, fill=panel, outline=soft, width=8)

    out = img.resize((64, 64), Image.Resampling.LANCZOS)
    return out


def generate_one(app: dict, out_path: Path) -> Path:
    kind, primary, accent, badge = app["icon_style"]
    out_path.parent.mkdir(parents=True, exist_ok=True)
    im = render_icon(kind, primary, accent, badge)
    im.save(out_path, format="PNG", optimize=True)
    size = out_path.stat().st_size
    if size > 32 * 1024:
        raise RuntimeError(f"Icon {out_path} exceeds 32 KiB ({size} B)")
    return out_path


def main(argv: list[str]) -> int:
    manifest = json.loads((ROOT / "apps_manifest.json").read_text(encoding="utf-8"))
    target_ids = set(argv[1:]) if len(argv) > 1 else None
    count = 0
    for app in manifest["apps"]:
        if target_ids and app["id"] not in target_ids:
            continue
        out = ROOT / "dist" / app["id"] / "icon.png"
        generate_one(app, out)
        count += 1
        print(f"icon: {app['id']} -> {out} ({out.stat().st_size} B)")
    print(f"Generated {count} icons.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
