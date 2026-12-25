#!/usr/bin/env python3
"""External Python industry-parser verifier for all Wave v0.6.0 exported format artifacts."""
from __future__ import annotations

import json
import struct
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

from PIL import Image
from pypdf import PdfReader

BASE = Path("/tmp/fmos_interop_v06")

EXPECTED = {
    "dotstudio": ["sprite.gif", "spritesheet.png", "atlas.json", "palette.gpl", "project.dot.json"],
    "iconstudio": ["app.ico", "app.icns", "icon.svg", "icon_256.png", "icon.icon.json"],
    "bonestudio": ["rig.skel.json", "rig.atlas", "rig.png", "anim.gif", "sheet.png"],
    "quickbar": ["config.json", "workflows.md"],
    "shotcraft": ["annotated.png", "annotated.pdf", "project.shot.json"],
    "mindstudio": ["map.opml", "map.mmd", "map.svg", "map.png", "map.pdf", "map.mind.json"],
    "rulebox": ["rules.json", "audit.md", "audit.csv"],
    "agenthub": ["chat.md", "chat.pdf", "workspace.agent.json"],
    "upget": ["recipes_catalog.json", "extract_test.txt"],
}


def verify_ico(path: Path) -> str:
    raw = path.read_bytes()
    assert len(raw) >= 22, "ICO too short"
    reserved, typ, count = struct.unpack_from("<HHH", raw, 0)
    assert reserved == 0 and typ == 1 and count >= 3, f"Bad ICO header: {(reserved, typ, count)}"
    sizes = []
    for i in range(count):
        w, h, _, _, _, bpp, sz, off = struct.unpack_from("<BBBBHHII", raw, 6 + i * 16)
        rw, rh = (256 if w == 0 else w), (256 if h == 0 else h)
        assert off + sz <= len(raw) and sz > 16, f"Bad ICO entry {i}"
        sizes.append(f"{rw}x{rh}")
    im = Image.open(path)
    im.load()
    return f"ICO entries={count} sizes={sizes}"


def verify_icns(path: Path) -> str:
    raw = path.read_bytes()
    assert raw[:4] == b"icns", f"Bad ICNS magic: {raw[:4]!r}"
    total_len = struct.unpack_from(">I", raw, 4)[0]
    assert total_len == len(raw), f"ICNS length mismatch: {total_len} != {len(raw)}"
    pos = 8
    chunks = []
    while pos + 8 <= len(raw):
        tag = raw[pos:pos + 4].decode("ascii", errors="replace")
        clen = struct.unpack_from(">I", raw, pos + 4)[0]
        assert clen >= 8 and pos + clen <= len(raw), f"Bad ICNS chunk {tag}"
        chunks.append(tag)
        pos += clen
    assert len(chunks) >= 2, f"Expected >=2 ICNS chunks, got {chunks}"
    return f"ICNS chunks={chunks} bytes={len(raw)}"


def verify_file(path: Path) -> str:
    assert path.is_file() and path.stat().st_size > 0, f"Missing/empty: {path}"
    name = path.name.lower()
    if name.endswith(".ico"):
        return verify_ico(path)
    if name.endswith(".icns"):
        return verify_icns(path)
    if name.endswith(".gif"):
        im = Image.open(path)
        n = getattr(im, "n_frames", 1)
        assert im.format == "GIF" and n >= 2, f"Expected animated GIF, got format={im.format} frames={n}"
        im.seek(0)
        f0 = im.convert("RGB").tobytes()
        im.seek(n // 2)
        fm = im.convert("RGB").tobytes()
        assert f0 != fm, "GIF frames identical (not animated)"
        return f"GIF {im.size[0]}x{im.size[1]} frames={n} animated_diff=True"
    if name.endswith(".png"):
        im = Image.open(path)
        im.load()
        assert im.format == "PNG" and im.size[0] > 0 and im.size[1] > 0
        return f"PNG {im.size[0]}x{im.size[1]} mode={im.mode}"
    if name.endswith(".pdf"):
        r = PdfReader(str(path))
        assert len(r.pages) >= 1
        return f"PDF pages={len(r.pages)}"
    if name.endswith(".svg") or name.endswith(".opml"):
        root = ET.fromstring(path.read_text(encoding="utf-8"))
        tag = root.tag.split("}")[-1]
        elems = sum(1 for _ in root.iter())
        assert elems >= 4, f"Too few XML elems in {path}"
        return f"XML<{tag}> elems={elems}"
    if name.endswith(".json"):
        obj = json.loads(path.read_text(encoding="utf-8"))
        assert isinstance(obj, (dict, list))
        extra = ""
        if name.endswith(".skel.json"):
            assert "skeleton" in obj and "bones" in obj and "animations" in obj
            extra = f" bones={len(obj['bones'])} anims={len(obj['animations'])}"
        return f"JSON type={type(obj).__name__}{extra} bytes={path.stat().st_size}"
    if name.endswith(".gpl"):
        txt = path.read_text(encoding="utf-8")
        assert txt.startswith("GIMP Palette"), "Missing GIMP Palette header"
        return f"GPL lines={len(txt.splitlines())}"
    if name.endswith(".atlas"):
        txt = path.read_text(encoding="utf-8")
        assert "size:" in txt and "xy:" in txt
        return f"ATLAS bytes={len(txt)}"
    if name.endswith(".mmd"):
        txt = path.read_text(encoding="utf-8")
        assert "mindmap" in txt or "graph" in txt or "flowchart" in txt
        return f"MERMAID lines={len(txt.splitlines())}"
    return f"OK bytes={path.stat().st_size}"


def main() -> int:
    targets = sys.argv[1:] or list(EXPECTED.keys())
    for aid in targets:
        d = BASE / aid
        assert d.is_dir(), f"Missing interop dir: {d}"
        res = []
        for fname in EXPECTED[aid]:
            res.append(f"{fname}: {verify_file(d / fname)}")
        print(f"[PASS] {aid:14s} -> " + " | ".join(res))
    print(f"\nALL {len(targets)}/{len(targets)} v0.6.0 APPS PASSED EXTERNAL PYTHON FORMAT INTEROP!")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
