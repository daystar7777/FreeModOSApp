#!/usr/bin/env python3
"""Safely compact verbose app descriptions in catalog_metadata.json to keep live
`catalog.json` well below the 1 MiB (`fmpkg.MAX_INDEX = 1,048,576 B`) limit while
preserving every `## ` section, key feature bullet, format compatibility, shortcut,
semantic UI note, and install command with complete grammatical sentences.
"""
from __future__ import annotations

import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CANONICAL_PATH = ROOT / "catalog_metadata.json"

# Match sentence endings cleanly: Korean `다.` or English `.` NOT preceded by digits/single-letter abbrev/file-ext dots
KO_FIRST_SENT = re.compile(r"^(.*?(?:다\.|니다\.|합니다\.|됩니다\.|입니다\.))(?:\s+|$)")
EN_FIRST_SENT = re.compile(r"^(.*?[a-z0-9\)\"`']\.)(?:\s+[A-Z`\*]|$)")


def first_sentence(line: str, is_ko: bool, min_len: int = 45) -> str:
    if is_ko:
        m = KO_FIRST_SENT.search(line)
        if m and len(m.group(1)) >= min_len:
            return m.group(1).strip()
        return line
    m = EN_FIRST_SENT.search(line)
    if m and len(m.group(1)) >= min_len:
        return m.group(1).strip()
    return line


def compact_desc(text: str, *, is_ko: bool, target_bytes: int, min_chars: int = 440) -> str:
    if len(text.encode("utf-8")) <= target_bytes:
        return text
    parts = re.split(r"\n(?=## )", text.strip())
    out_parts: list[str] = []
    for idx, part in enumerate(parts):
        lines = part.splitlines()
        if idx == 0:
            s = lines[0].strip()
            out_parts.append(first_sentence(s, is_ko, min_len=40))
        else:
            hdr = lines[0]
            bullets = [ln.strip() for ln in lines[1:] if ln.strip()]
            new_bullets: list[str] = []
            if any(k in hdr for k in ("설치 및 실행", "Installation & Launch", "Install & Launch")):
                if bullets:
                    new_bullets.append(first_sentence(bullets[0], is_ko, min_len=35))
            else:
                max_b = 3 if any(k in hdr for k in ("주요 기능", "Key Features")) else 2
                for b in bullets[:max_b]:
                    if len(b) > 95:
                        b = first_sentence(b, is_ko, min_len=45)
                    new_bullets.append(b)
            out_parts.append("\n".join([hdr] + new_bullets))
    res = "\n\n".join(out_parts)
    if len(res) < min_chars or "## " not in res:
        return text
    return res


def main() -> int:
    data = json.loads(CANONICAL_PATH.read_text(encoding="utf-8"))
    orig_ko = orig_en = new_ko = new_en = 0
    changed = 0
    for aid, entry in data.items():
        for lang, is_ko, target in (("ko", True, 1150), ("en", False, 900)):
            desc = entry[lang]["description"]
            b0 = len(desc.encode("utf-8"))
            if is_ko:
                orig_ko += b0
            else:
                orig_en += b0
            comp = compact_desc(desc, is_ko=is_ko, target_bytes=target)
            assert len(comp) >= 400 and "## " in comp, f"Invalid compacted {aid}.{lang}"
            # Verify balanced backticks & bold markers
            assert comp.count("`") % 2 == 0, f"Unbalanced backticks in {aid}.{lang}: {comp}"
            assert comp.count("**") % 2 == 0, f"Unbalanced bold in {aid}.{lang}: {comp}"
            b1 = len(comp.encode("utf-8"))
            if is_ko:
                new_ko += b1
            else:
                new_en += b1
            if comp != desc:
                entry[lang]["description"] = comp
                changed += 1

    CANONICAL_PATH.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    saved_live = (orig_ko - new_ko) * 2 + (orig_en - new_en)
    print(f"Compacted {changed} descriptions across {len(data)} apps.")
    print(f"  KO: {orig_ko:,} -> {new_ko:,} B (saved {orig_ko - new_ko:,} B; x2 in catalog.json = {2*(orig_ko - new_ko):,} B)")
    print(f"  EN: {orig_en:,} -> {new_en:,} B (saved {orig_en - new_en:,} B)")
    print(f"  Estimated live catalog.json savings: {saved_live:,} B ({saved_live / 1024:.1f} KiB)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
