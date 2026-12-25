#!/usr/bin/env python3
"""Independent external Python industry-parser verification for all 17 v0.5.0 ArtCraft-inspired Studio apps."""
from __future__ import annotations

import email
import json
import struct
import sys
import wave
from pathlib import Path

from lxml import etree
from PIL import Image
from pypdf import PdfReader

BASE = Path("/tmp/fmos_interop_v05")


def check_gif(path: Path) -> str:
    img = Image.open(path)
    assert img.format == "GIF", f"{path}: expected GIF, got {img.format}"
    n_frames = getattr(img, "n_frames", 1)
    assert n_frames >= 2, f"{path}: expected animated GIF >=2 frames, got {n_frames}"
    img.seek(0)
    f0 = img.convert("RGB").tobytes()
    img.seek(min(1, n_frames - 1))
    f1 = img.convert("RGB").tobytes()
    return f"GIF {img.size[0]}x{img.size[1]} frames={n_frames} animated_diff={f0 != f1}"


def check_png(path: Path) -> str:
    img = Image.open(path)
    assert img.format == "PNG", f"{path}: expected PNG, got {img.format}"
    w, h = img.size
    assert w >= 16 and h >= 16, f"{path}: tiny PNG {w}x{h}"
    colors = len(set(img.convert("RGB").getdata()))
    return f"PNG {w}x{h} mode={img.mode} colors={colors}"


def check_pdf(path: Path) -> str:
    reader = PdfReader(str(path))
    assert len(reader.pages) >= 1, f"{path}: 0 pages"
    return f"PDF pages={len(reader.pages)}"


def check_xml_svg(path: Path, expected_root: str = "svg") -> str:
    tree = etree.parse(str(path))
    root = tree.getroot()
    tag = etree.QName(root).localname.lower()
    assert tag == expected_root, f"{path}: root={tag}, expected {expected_root}"
    return f"XML<{tag}> elems={len(list(root.iter()))}"


def check_wav(path: Path) -> str:
    with wave.open(str(path), "rb") as w:
        ch, sw, sr, nf = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        raw = w.readframes(nf)
    assert sw == 2 and sr >= 8000 and nf > 100, f"{path}: bad wav {ch}ch {sw}B {sr}Hz {nf}f"
    samples = struct.unpack(f"<{len(raw)//2}h", raw)
    peak = max(abs(s) for s in samples)
    assert peak > 100, f"{path}: WAV is silent (peak={peak})"
    return f"WAV {ch}ch {sr}Hz {nf}f peak={peak}"


def check_midi(path: Path) -> str:
    b = path.read_bytes()
    assert b[:4] == b"MThd" and b"MTrk" in b, f"{path}: invalid SMF header"
    fmt, ntrks, ppq = struct.unpack(">HHH", b[8:14])
    assert ppq > 0 and ntrks >= 1
    return f"MIDI SMF fmt={fmt} tracks={ntrks} ppq={ppq} bytes={len(b)}"


def check_dxf(path: Path) -> str:
    txt = path.read_text(encoding="utf-8", errors="replace")
    assert "SECTION" in txt and "ENTITIES" in txt and "EOF" in txt, f"{path}: missing DXF sections"
    lines = [l.strip() for l in txt.splitlines()]
    ent_types = {lines[i + 1] for i in range(len(lines) - 1) if lines[i] == "0" and lines[i + 1] in {"LINE", "CIRCLE", "ARC", "LWPOLYLINE", "POLYLINE", "TEXT"}}
    assert ent_types, f"{path}: no DXF entities found"
    return f"DXF entities={sorted(ent_types)} lines={len(lines)}"


def check_stl_bin(path: Path) -> str:
    b = path.read_bytes()
    assert len(b) >= 84, f"{path}: short binary STL"
    tri_count = struct.unpack("<I", b[80:84])[0]
    assert tri_count >= 12 and len(b) == 84 + tri_count * 50, f"{path}: bad STL size len={len(b)} tris={tri_count}"
    return f"STL-BIN tris={tri_count} bytes={len(b)}"


def check_stl_ascii(path: Path) -> str:
    txt = path.read_text(encoding="utf-8", errors="replace")
    facets = txt.count("facet normal")
    assert txt.strip().startswith("solid") and "endsolid" in txt and facets >= 12
    return f"STL-ASCII facets={facets}"


def check_obj(path: Path) -> str:
    lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
    vs = sum(1 for l in lines if l.startswith("v "))
    fs = sum(1 for l in lines if l.startswith("f "))
    assert vs >= 8 and fs >= 6, f"{path}: bad OBJ v={vs} f={fs}"
    return f"OBJ v={vs} f={fs}"


def check_gcode(path: Path) -> str:
    txt = path.read_text(encoding="utf-8", errors="replace")
    assert ("G21" in txt or "G20" in txt) and "G90" in txt and ("G1 " in txt or "G01 " in txt), f"{path}: missing G-Code ops"
    return f"G-CODE lines={len(txt.splitlines())}"


def check_eml(path: Path) -> str:
    msg = email.message_from_bytes(path.read_bytes())
    assert msg["From"] and msg["Subject"], f"{path}: missing EML headers"
    return f"EML subject={msg['Subject'][:32]!r}"


def check_ics(path: Path) -> str:
    txt = path.read_text(encoding="utf-8", errors="replace")
    assert "BEGIN:VCALENDAR" in txt and "BEGIN:VEVENT" in txt and "END:VCALENDAR" in txt
    return f"ICS events={txt.count('BEGIN:VEVENT')}"


def check_vcf(path: Path) -> str:
    txt = path.read_text(encoding="utf-8", errors="replace")
    assert "BEGIN:VCARD" in txt and "FN:" in txt and "END:VCARD" in txt
    return f"VCF cards={txt.count('BEGIN:VCARD')}"


def verify_app(aid: str) -> list[str]:
    d = BASE / aid
    if not d.is_dir():
        raise AssertionError(f"Missing interop artifact dir: {d}")
    files = sorted(p for p in d.iterdir() if p.is_file())
    if not files:
        raise AssertionError(f"No interop artifacts in {d}")
    results = []
    for p in files:
        suf = p.suffix.lower()
        name = p.name.lower()
        if suf == ".gif":
            results.append(f"{p.name}: {check_gif(p)}")
        elif suf == ".png":
            results.append(f"{p.name}: {check_png(p)}")
        elif suf == ".pdf":
            results.append(f"{p.name}: {check_pdf(p)}")
        elif suf == ".svg":
            results.append(f"{p.name}: {check_xml_svg(p, 'svg')}")
        elif suf == ".xmp":
            root = etree.parse(str(p)).getroot()
            results.append(f"{p.name}: XMP<{etree.QName(root).localname}> elems={len(list(root.iter()))}")
        elif suf == ".wav":
            results.append(f"{p.name}: {check_wav(p)}")
        elif suf == ".mid":
            results.append(f"{p.name}: {check_midi(p)}")
        elif suf == ".dxf":
            results.append(f"{p.name}: {check_dxf(p)}")
        elif suf == ".stl":
            if "ascii" in name or p.read_bytes()[:5] == b"solid":
                results.append(f"{p.name}: {check_stl_ascii(p)}")
            else:
                results.append(f"{p.name}: {check_stl_bin(p)}")
        elif suf == ".obj":
            results.append(f"{p.name}: {check_obj(p)}")
        elif suf in (".gcode", ".nc"):
            results.append(f"{p.name}: {check_gcode(p)}")
        elif suf == ".eml":
            results.append(f"{p.name}: {check_eml(p)}")
        elif suf == ".ics":
            results.append(f"{p.name}: {check_ics(p)}")
        elif suf == ".vcf":
            results.append(f"{p.name}: {check_vcf(p)}")
        elif suf == ".html":
            txt = p.read_text(encoding="utf-8", errors="replace")
            assert "<html" in txt.lower() and "</html>" in txt.lower()
            results.append(f"{p.name}: HTML bytes={len(txt)}")
        elif suf == ".css":
            txt = p.read_text(encoding="utf-8", errors="replace")
            assert "@font-face" in txt or "{" in txt
            results.append(f"{p.name}: CSS bytes={len(txt)}")
        elif suf == ".json":
            obj = json.loads(p.read_text(encoding="utf-8"))
            results.append(f"{p.name}: JSON type={type(obj).__name__} bytes={p.stat().st_size}")
        else:
            sz = p.stat().st_size
            assert sz > 16, f"{p}: unexpectedly tiny ({sz}B)"
            results.append(f"{p.name}: OK bytes={sz}")
    return results


ALL_17 = [
    "filmstudio", "lightstudio", "effectstudio", "anistudio", "designstudio",
    "figstudio", "cadstudio", "solidstudio", "texturestudio",
    "materialstudio", "loopstudio", "fontstudio", "stencilstudio",
    "mailstudio", "notestudio", "craftstudio", "boxstudio",
]


def main() -> None:
    targets = sys.argv[1:] or ALL_17
    failed = []
    for aid in targets:
        try:
            res = verify_app(aid)
            print(f"[PASS] {aid:15s} -> " + " | ".join(res))
        except Exception as e:
            print(f"[FAIL] {aid:15s} -> {e}")
            failed.append((aid, str(e)))
    if failed:
        sys.exit(f"\n{len(failed)} app(s) failed external format interop checks!")
    print(f"\nALL {len(targets)}/{len(targets)} APPS PASSED EXTERNAL PYTHON FORMAT INTEROP!")


if __name__ == "__main__":
    main()
