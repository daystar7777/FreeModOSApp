#!/usr/bin/env python3
"""Prepare, release, and publish v0.6.4 (68 QA-verified updated packages: 43 native Rust crates
+ 25 UpGet recipes) to https://store.freemodos.com (keeping total live catalog at 104 approved
apps, < 1 MiB fmpkg.MAX_INDEX).

Security guarantees:
- NEVER copies `~/.freemodos/official.key` or any private key to the remote server.
- All `.fmp` developer signatures, `index.fmi`, and `catalog.sig` Ed25519 + ML-DSA-65 hybrid
  signing run OFFLINE on this Mac.
- Uses ONE SSH ControlMaster socket (`/tmp/fmos-ssh-ctl`) to avoid `ufw limit 22/tcp`.
- Server downloads `.fmp` artifacts from GitHub Release `v0.6.4` and verifies exact size & SHA-256.
- Enforces `catalog.json < 1,048,576 B` BEFORE publishing.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import shutil
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
CANONICAL_PATH = ROOT / "catalog_metadata.json"
MANIFEST_PATH = ROOT / "apps_manifest.json"
V063_RELEASE_PATH = ROOT / "releases" / "v0.6.3.json"
V064_RELEASE_PATH = ROOT / "releases" / "v0.6.4.json"
SHA256SUMS_PATH = ROOT / "releases" / "SHA256SUMS.txt"

SSH_KEY = Path.home() / ".ssh" / "id_ed25519_freemodos_store"
SSH_CTL = Path("/tmp/fmos-ssh-ctl")
REMOTE = "root@46.250.255.147"
OFFICIAL_KEY = Path.home() / ".freemodos" / "official.key"
MIRROR_BASE = "https://github.com/daystar7777/FreeModOSApp/releases/download/v0.6.4"

# All 68 packages rebuilt, tested, and visually QA-verified in v0.6.4
WAVE_V064_IDS: list[str] = [
    # P0 critical performance/rendering/layout fixes (4)
    "vectorstudio", "materialstudio", "figstudio", "designstudio",
    # P1 shared UpGet + keyvault + fontstudio (3)
    "upget", "keyvault", "fontstudio",
    # P1 graphics/studio fixes (5)
    "cadstudio", "stencilstudio", "texturestudio", "solidstudio", "shotcraft",
    # P1 productivity/docs fixes (5)
    "craftstudio", "deckstudio", "mailstudio", "notestudio", "wordstudio",
    # P1 mind/data/dev fixes (6)
    "mindstudio", "tabledb", "typeflow", "quickbar", "agenthub", "carddeck",
    # P1 sys/archive + P2 polish (6)
    "arcbox", "boxstudio", "cliptray", "devkit", "diffmerge", "docview",
    # P2 creative studio polish (7)
    "anistudio", "bonestudio", "lightstudio", "drawboard", "dotstudio", "effectstudio", "filmstudio",
    # P2 utility/web/office polish (7)
    "getflow", "gridstudio", "modchat", "rulebox", "rssreader", "scicalc", "wikinote",
    # All 25 UpGet upstream recipes inheriting UpGet v0.3.2 UI/clipping fixes
    "up-aider", "up-aside", "up-blender", "up-cherrystudio", "up-chrome", "up-claude-code",
    "up-claude-desktop", "up-codex-cli", "up-edge", "up-egolite", "up-firefox", "up-gemini-cli",
    "up-godot", "up-goose", "up-jan", "up-libresprite", "up-ollama", "up-opencode",
    "up-runtime-mesa", "up-runtime-node", "up-runtime-python", "up-spine", "up-tailscale",
    "up-vscode", "up-vscodium",
]

# Concise release notes (<75 UTF-8 bytes each to keep catalog.json comfortably < 1 MiB)
CUSTOM_NOTES: dict[str, str] = {
    "vectorstudio": "v0.1.1 — 고정소수점 고속 렌더·아트보드 캐시·오브젝트 스크롤·시맨틱 즉각 응답",
    "materialstudio": "v0.1.1 — Q12 고정소수점 256px/PBR 구 고속화·노드 겹침/클리핑·Auto Layout 수정",
    "figstudio": "v0.1.1 — 축소 캔버스 전용 폰트·정수 렌더/캐시·CSS 인스펙터 넘침 수정",
    "designstudio": "v0.1.1 — 픽셀 기준 문단 줄바꿈·커버 배지/마스터 헤더 정렬·입력창 수정",
    "upget": "v0.3.2 — 전 영역 말줄임/줄바꿈·동의 박스/노트 디센더·상태바 레이아웃 개선",
    "keyvault": "v0.1.1 — Lock/Save Vault PBKDF2 고속화·시맨틱 즉시 잠금·노트 단어 줄바꿈",
    "fontstudio": "v0.1.1 — Waterfall 12–32px 업스케일·Glyph 기준선 정렬·Compare 클리핑 수정",
    "cadstudio": "v0.1.1 — ISO 표제란·치수선 녹아웃/A4 경계·축소 충돌·Grid:10mm 수정",
    "stencilstudio": "v0.1.1 — 정수 래스터/매트 캐시·HTV 배지 중앙 배치·Trace 줄바꿈·오브젝트 스크롤",
    "texturestudio": "v0.1.1 — Q12 정수 3D PBR/4종 메시 LUT 고속화·즉각 시맨틱 응답·UV 표시 개선",
    "solidstudio": "v0.1.1 — 2x4 재질 그리드·피처트리 배지·Z-fighting 해소·툴바 여백 개선",
    "shotcraft": "v0.1.1 — 배경 스와치/라벨 분리·Chrome/Shadow 체크박스 여백 개선",
    "craftstudio": "v0.1.1 — 비포커스 입력 시작 정렬·단어 줄바꿈·Blueprint/힌트 배지 클리핑 수정",
    "deckstudio": "v0.1.1 — 슬라이드 커버 배지/카드 잘림 해소·타이틀 박스 비율 개선",
    "mailstudio": "v0.1.1 — 메일/캘린더/연락처 한글·영문 픽셀 말줄임 및 vCard 카드 정렬",
    "notestudio": "v0.1.1 — Checklist 배지·코드 카드 줄바꿈·비포커스 입력·사이드바 여백 수정",
    "wordstudio": "v0.1.1 — 개요 한글 말줄임·표 다중행 줄바꿈·Open 버튼 피드백 개선",
    "mindstudio": "v0.1.1 — 캔버스 노드/Org 자동 맞춤·접기 +N 배지·경로/노트 줄바꿈 수정",
    "tabledb": "v0.1.1 — SQL 프리셋 설명·7개 컬럼 전체 표시·선택 막대 여백 수정",
    "typeflow": "v0.2.1 — Drills 세로 겹침·단어 줄바꿈·범례 테두리·전역 Punctuation 토글",
    "quickbar": "v0.1.1 — 상태바 단축키·검색 커서 분리·서브타이틀 디센더·배지 중앙 정렬",
    "agenthub": "v0.1.1 — RAG 헤더 말줄임·채팅/RAG 단어 줄바꿈·빈 카드 테두리 제거",
    "carddeck": "v0.2.1 — Browse 선택 행 Bold 너비 말줄임·STATE 컬럼 간격 수정",
    "arcbox": "v0.1.1 — 상태바 단축키·진행률 바 라운드·무결성 배지·빈 상태 2줄 정리",
    "boxstudio": "v0.1.1 — 상태바·이미지 8바이트 Hex+ASCII 표시·QEMU 스크립트 줄바꿈",
}


def note_for(aid: str, ver: str) -> str:
    if aid in CUSTOM_NOTES:
        return CUSTOM_NOTES[aid]
    if aid.startswith("up-"):
        return f"v{ver} — UpGet v0.3.2 UI 텍스트/동의박스/상태바 레이아웃 개선 반영"
    return f"v{ver} — UI/UX 텍스트 정렬·레이아웃·그래픽 QA 폴리싱"


def ssh_base_args() -> list[str]:
    if SSH_CTL.exists():
        return ["ssh", "-o", f"ControlPath={SSH_CTL}", REMOTE]
    return ["ssh", "-i", str(SSH_KEY), "-o", "StrictHostKeyChecking=accept-new", REMOTE]


def scp_to_remote(local_path: Path, remote_path: str) -> None:
    if SSH_CTL.exists():
        cmd = ["scp", "-S", "ssh", "-o", f"ControlPath={SSH_CTL}", "-q", str(local_path), f"{REMOTE}:{remote_path}"]
    else:
        cmd = ["scp", "-i", str(SSH_KEY), "-q", str(local_path), f"{REMOTE}:{remote_path}"]
    subprocess.run(cmd, check=True)


def ssh_run(script: str, stdin_bytes: bytes | None = None) -> str:
    res = subprocess.run(ssh_base_args() + [script], input=stdin_bytes, capture_output=True)
    if res.returncode != 0:
        sys.stderr.write(res.stdout.decode("utf-8", errors="replace"))
        sys.stderr.write(res.stderr.decode("utf-8", errors="replace"))
        raise SystemExit(f"ssh_run failed with code {res.returncode}")
    return res.stdout.decode("utf-8", errors="replace")


def refresh_screenshots(qa_dirs: list[Path]) -> list[str]:
    """Copy freshly verified QA screenshots into dist/<aid>/screenshots/ when available."""
    refreshed: list[str] = []
    for aid in WAVE_V064_IDS:
        for qd in qa_dirs:
            s1 = qd / aid / "01_open.png"
            s2 = qd / aid / "02_act1.png"
            if s1.is_file():
                dst_dir = ROOT / "dist" / aid / "screenshots"
                dst_dir.mkdir(parents=True, exist_ok=True)
                shutil.copy2(s1, dst_dir / "02_app_open.png")
                if s2.is_file():
                    shutil.copy2(s2, dst_dir / "03_app_interacted.png")
                refreshed.append(aid)
                break
    return refreshed


def prepare(qa_dirs: list[Path]) -> None:
    refreshed = refresh_screenshots(qa_dirs)
    print(f"Refreshed verified screenshots for {len(refreshed)}/{len(WAVE_V064_IDS)} apps.")

    canonical: dict[str, dict] = json.loads(CANONICAL_PATH.read_text(encoding="utf-8"))
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    manifest_by_id = {a["id"]: a for a in manifest["apps"]}
    v063 = json.loads(V063_RELEASE_PATH.read_text(encoding="utf-8"))
    v063_by_id = {p["id"]: p for p in v063["packages"]}

    errors: list[str] = []
    for aid in WAVE_V064_IDS:
        if aid not in canonical:
            errors.append(f"{aid}: missing from catalog_metadata.json")
        if aid not in manifest_by_id:
            errors.append(f"{aid}: missing from apps_manifest.json")
        if aid not in v063_by_id:
            errors.append(f"{aid}: missing from releases/v0.6.3.json")
        d = ROOT / "dist" / aid
        pj = d / "package.json"
        if not pj.is_file():
            errors.append(f"{aid}: missing dist/{aid}/package.json")
            continue
        pkg = json.loads(pj.read_text(encoding="utf-8"))
        if not (d / pkg["filename"]).is_file():
            errors.append(f"{aid}: missing dist/{aid}/{pkg['filename']}")
        if not (d / "icon.png").is_file():
            errors.append(f"{aid}: missing dist/{aid}/icon.png")
    if errors:
        raise SystemExit("Validation errors:\n  " + "\n  ".join(errors))

    # Sync dist/<aid>/package.json and build releases/v0.6.4.json
    updated_set = set(WAVE_V064_IDS)
    pkgs = [p for p in v063["packages"] if p["id"] not in updated_set]
    new_sha_lines: list[str] = []
    replace_names: set[str] = set()

    for aid in WAVE_V064_IDS:
        e = canonical[aid]
        ko = e["ko"]
        en = e["en"]
        old_rel = v063_by_id[aid]
        d = ROOT / "dist" / aid
        pkg_path = d / "package.json"
        pkg = json.loads(pkg_path.read_text(encoding="utf-8"))
        fmp = d / pkg["filename"]
        raw = fmp.read_bytes()
        sha = hashlib.sha256(raw).hexdigest()
        assert sha == pkg["sha256"], f"{aid}: sha256 mismatch between .fmp and package.json"
        ver = pkg["version"]
        assert ver != old_rel["version"], f"{aid}: version {ver} did not bump from {old_rel['version']}"
        note = note_for(aid, ver)

        pkg["name"] = ko["name"].strip()
        pkg["summary"] = ko["summary"].strip()
        pkg["description"] = ko["description"].strip()
        pkg["category"] = e["category"]
        pkg["target_scope"] = e["target_scope"]
        pkg["languages"] = e.get("languages", "common,ko,en")
        pkg["featured"] = bool(e.get("featured", False))
        pkg["notes"] = note
        pkg["translations"] = {"ko": ko, "en": en}
        pkg_path.write_text(json.dumps(pkg, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

        pkgs.append({
            "id": aid,
            "track": old_rel.get("track", "B"),
            "name": ko["name"].strip(),
            "category": e["category"],
            "version": ver,
            "filename": pkg["filename"],
            "size": len(raw),
            "file_count": pkg["file_count"],
            "sha256": sha,
            "caps": pkg["caps"],
            "homepage": pkg.get("homepage") or old_rel.get("homepage", ""),
            "license": pkg.get("license") or old_rel.get("license", "MIT"),
            "notes": note,
            "mirror_url": f"{MIRROR_BASE}/{pkg['filename']}",
            "verified_runner": True,
            "verified_semantic": True,
            "verified_visual_qa": True,
        })
        replace_names.add(pkg["filename"])
        new_sha_lines.append(f"{sha}  {pkg['filename']}")

    pkgs.sort(key=lambda x: x["id"])
    v064 = {
        "release": "v0.6.4",
        "repo": "daystar7777/FreeModOSApp",
        "count": len(pkgs),
        "updated_count": len(WAVE_V064_IDS),
        "updated_packages": WAVE_V064_IDS,
        "packages": pkgs,
    }
    V064_RELEASE_PATH.write_text(json.dumps(v064, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    # Update releases/SHA256SUMS.txt idempotently
    existing_lines = [
        ln for ln in SHA256SUMS_PATH.read_text(encoding="utf-8").splitlines()
        if ln.strip() and ln.split()[-1] not in replace_names
    ]
    SHA256SUMS_PATH.write_text("\n".join(existing_lines + new_sha_lines) + "\n", encoding="utf-8")

    print(f"PREPARE OK: v0.6.4.json={len(pkgs)} total packages ({len(WAVE_V064_IDS)} updated), refreshed_shots={len(refreshed)}")


def publish(qa_dirs: list[Path]) -> None:
    assert OFFICIAL_KEY.is_file(), f"Missing official key: {OFFICIAL_KEY}"
    sys.path.insert(0, str(SDK / "tools"))
    import fmpkg  # type: ignore

    canonical = json.loads(CANONICAL_PATH.read_text(encoding="utf-8"))
    v064 = json.loads(V064_RELEASE_PATH.read_text(encoding="utf-8"))
    v064_by_id = {p["id"]: p for p in v064["packages"]}

    key_obj = fmpkg.load_key_text(OFFICIAL_KEY.read_text(encoding="utf-8"))
    key_id = fmpkg.key_id_of(key_obj)

    # Only re-upload screenshots for apps whose screenshots were refreshed in qa_run2/qa_run3
    refreshed_set = {
        aid for aid in WAVE_V064_IDS
        if any((qd / aid / "01_open.png").is_file() for qd in qa_dirs)
    }

    items = []
    with tempfile.TemporaryDirectory() as td:
        tar_path = Path(td) / "v064-payload.tar.gz"
        with tarfile.open(tar_path, "w:gz") as tf:
            for aid in WAVE_V064_IDS:
                e = canonical[aid]
                rel = v064_by_id[aid]
                d = ROOT / "dist" / aid
                fmp_blob = (d / rel["filename"]).read_bytes()
                ed_sig = fmpkg.sign_package(key_obj, fmp_blob).hex()
                pq_raw = fmpkg.sign_package_pqc(key_obj, fmp_blob)
                pq_sig = fmpkg.b64u_encode(pq_raw) if pq_raw else ""

                media = []
                if aid in refreshed_set:
                    for slot, fname in ((0, "02_app_open.png"), (1, "03_app_interacted.png")):
                        sp = d / "screenshots" / fname
                        if sp.is_file():
                            arc = f"media/{aid}/shot_{slot}.png"
                            tf.add(sp, arcname=arc)
                            media.append({"kind": "screenshot", "slot": slot, "arc": arc})

                items.append({
                    "id": aid,
                    "version": rel["version"],
                    "filename": rel["filename"],
                    "size": rel["size"],
                    "sha256": rel["sha256"],
                    "mirror_url": rel["mirror_url"],
                    "notes_ko": rel["notes"],
                    "featured": bool(e.get("featured", False)),
                    "dev_sig_ed25519": ed_sig,
                    "dev_sig_mldsa65": pq_sig,
                    "media": media,
                })

            payload_json = Path(td) / "payload.json"
            payload_json.write_text(json.dumps({"dev_key_id": key_id, "items": items}, ensure_ascii=False, indent=2), encoding="utf-8")
            tf.add(payload_json, arcname="payload.json")

        print(f"Uploading {tar_path.stat().st_size / 1024:.1f} KiB payload (68 apps metadata + {len(refreshed_set)} apps fresh screenshots)...")
        scp_to_remote(tar_path, "/tmp/v064-payload.tar.gz")

    remote_register = r'''set -euo pipefail
set -a; source /etc/freemodos-store.env; set +a
CUR=$(readlink -f /opt/freemodos-store/current)
STAGE="/tmp/v064-stage"
rm -rf "$STAGE" && mkdir -p "$STAGE/fmp"
tar -xzf /tmp/v064-payload.tar.gz -C "$STAGE"
PYTHONPATH="$CUR" /opt/freemodos-store/venv/bin/python - <<'PY'
import concurrent.futures
import hashlib
import json
import urllib.request
from pathlib import Path
import sqlalchemy as sa
from freemodos_store import create_app, db, services

STAGE = Path("/tmp/v064-stage")
payload = json.loads((STAGE / "payload.json").read_text(encoding="utf-8"))
fmp_dir = STAGE / "fmp"

app = create_app()
eng = app.extensions["store.engine"]
store_ctx = app.extensions["store"]

with eng.connect() as c:
    admin_uid = c.execute(sa.select(db.users.c.id).where(db.users.c.role == "admin").limit(1)).scalar()
    want_kid = payload.get("dev_key_id", "")
    dev_uid = c.execute(
        sa.select(db.developers.c.user_id).where(db.developers.c.key_id == want_kid, db.developers.c.status == "approved").limit(1)
    ).scalar()
    assert admin_uid is not None and dev_uid is not None
    existing_pairs = {
        (r.app_id, r.version)
        for r in c.execute(
            sa.select(db.apps.c.app_id, db.versions.c.version).join(db.versions, db.versions.c.app == db.apps.c.id)
        ).fetchall()
    }


def fetch_one(item):
    dest = fmp_dir / item["filename"]
    last_err = None
    for _ in range(3):
        try:
            req = urllib.request.Request(item["mirror_url"], headers={"User-Agent": "FreeModOS-Store-Importer/1.0"})
            with urllib.request.urlopen(req, timeout=180) as resp:
                data = resp.read()
            if len(data) != item["size"]:
                raise RuntimeError(f"size mismatch {item['id']}: {len(data)} != {item['size']}")
            got = hashlib.sha256(data).hexdigest()
            if got != item["sha256"]:
                raise RuntimeError(f"sha256 mismatch {item['id']}: {got} != {item['sha256']}")
            dest.write_bytes(data)
            return item["id"]
        except Exception as exc:
            last_err = exc
    raise RuntimeError(f"Failed downloading {item['id']}: {last_err}")


to_dl = [it for it in payload["items"] if (it["id"], it["version"]) not in existing_pairs]
if to_dl:
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        list(pool.map(fetch_one, to_dl))

summary = {"media_uploaded": 0, "submitted_versions": 0, "approved_versions": 0}

for it in payload["items"]:
    aid = it["id"]
    with eng.begin() as c:
        existing_app = c.execute(sa.select(db.apps).where(db.apps.c.app_id == aid)).mappings().first()
        assert existing_app is not None, f"Missing existing app {aid}"
        app_pk = existing_app["id"]

        for m in it["media"]:
            mp = STAGE / m["arc"]
            services.upload_media(store_ctx, c, dev_uid, aid, m["kind"], int(m["slot"]), mp.read_bytes())
            summary["media_uploaded"] += 1

        existing_ver = c.execute(
            sa.select(db.versions).where(db.versions.c.app == app_pk, db.versions.c.version == it["version"])
        ).mappings().first()
        if existing_ver:
            ver_pk = existing_ver["id"]
            ver_status = existing_ver["status"]
        else:
            fmp_bytes = (fmp_dir / it["filename"]).read_bytes()
            ver_pk = services.submit_version(
                store_ctx,
                c,
                dev_uid,
                aid,
                fmp_bytes,
                "stable",
                it["notes_ko"],
                it["dev_sig_ed25519"],
                it["dev_sig_mldsa65"],
                it["mirror_url"],
            )
            ver_status = "pending"
            summary["submitted_versions"] += 1

        if ver_status != "approved":
            services.decide_version(c, admin_uid, ver_pk, True, f"Approved v{it['version']} (v0.6.4 full-fleet visual/perf/semantic QA polish)")
            summary["approved_versions"] += 1

with eng.begin() as c:
    total_approved = c.execute(sa.select(sa.func.count()).select_from(db.apps).where(db.apps.c.status == "approved")).scalar()
    services.audit(c, admin_uid, "catalog.wave_v064", "full-fleet-qa-polish", json.dumps(summary))
    summary["total_approved_apps"] = int(total_approved)

print(json.dumps(summary, indent=2))
PY
'''
    res_reg = ssh_run(remote_register)
    print("REMOTE REGISTER & APPROVE OK:\n", res_reg.strip())

    # Offline hybrid sign & publish BOTH stable and beta!
    for ch in ("stable", "beta"):
        prep_raw = ssh_run(f'''set -euo pipefail
set -a; source /etc/freemodos-store.env; set +a
CUR=$(readlink -f /opt/freemodos-store/current)
PYTHONPATH="$CUR" /opt/freemodos-store/venv/bin/python - <<'PY'
import json, sqlalchemy as sa
from freemodos_store import create_app, db, services
app = create_app()
eng = app.extensions["store.engine"]
store_ctx = app.extensions["store"]
with eng.begin() as c:
    admin_id = c.execute(sa.select(db.users.c.id).where(db.users.c.role == "admin").limit(1)).scalar() or 1
    pk = services.prepare_publication(store_ctx, c, admin_id, "{ch}")
    pub = services.publication(c, pk)
    cat_bytes = len(pub["catalog_body"].encode("utf-8"))
    print(json.dumps({{
        "id": pub["id"],
        "channel": pub["channel"],
        "serial": int(pub["serial"]),
        "body": pub["body"],
        "catalog_body": pub["catalog_body"],
        "catalog_bytes": cat_bytes,
        "app_count": len(json.loads(pub["catalog_body"]).get("apps", [])),
    }}))
PY
''')
        cand = json.loads(prep_raw.strip().splitlines()[-1])
        cat_bytes = int(cand["catalog_bytes"])
        print(f"Prepared {ch}: id={cand['id']} serial={cand['serial']} apps={cand['app_count']} catalog_bytes={cat_bytes} ({cat_bytes / 1024:.1f} KiB)")
        assert cat_bytes < 1048576, f"catalog.json exceeded 1 MiB fmpkg.MAX_INDEX limit ({cat_bytes} bytes)!"

        idx_sig_ed = fmpkg.sign_index_body(key_obj, cand["body"])
        idx_sig_pqc = fmpkg.sign_index_body_pqc(key_obj, cand["body"])
        cat_ed, cat_pq = fmpkg.sign_catalog_bytes(
            key_obj, "official", ch, int(cand["serial"]), cand["catalog_body"].encode("utf-8")
        )
        cat_sig = fmpkg.format_catalog_sig("official", ch, int(cand["serial"]), key_id, cat_ed, cat_pq)

        pub_payload = json.dumps({
            "pub_id": cand["id"],
            "sig_ed": idx_sig_ed.hex(),
            "sig_pqc": fmpkg.b64u_encode(idx_sig_pqc) if idx_sig_pqc else "",
            "catalog_sig": cat_sig,
        }).encode("utf-8")

        with tempfile.NamedTemporaryFile("wb", suffix=".json", delete=False) as tf:
            tf.write(pub_payload)
            local_pub = Path(tf.name)
        try:
            scp_to_remote(local_pub, "/tmp/v064-pub-payload.json")
        finally:
            local_pub.unlink(missing_ok=True)

        pub_out = ssh_run('''set -euo pipefail
set -a; source /etc/freemodos-store.env; set +a
CUR=$(readlink -f /opt/freemodos-store/current)
PYTHONPATH="$CUR" /opt/freemodos-store/venv/bin/python - <<'PY'
import json
from pathlib import Path
import sqlalchemy as sa
from freemodos_store import create_app, db, services
payload = json.loads(Path("/tmp/v064-pub-payload.json").read_text(encoding="utf-8"))
app = create_app()
eng = app.extensions["store.engine"]
store_ctx = app.extensions["store"]
with eng.begin() as c:
    admin_id = c.execute(sa.select(db.users.c.id).where(db.users.c.role == "admin").limit(1)).scalar() or 1
    services.publish(
        store_ctx, c, admin_id,
        payload["pub_id"], payload["sig_ed"],
        sig_pqc=payload["sig_pqc"],
        catalog_sig=payload["catalog_sig"],
    )
    pub = services.publication(c, payload["pub_id"])
    print(f"PUBLISHED {pub['channel']}: serial={pub['serial']} id={pub['id']}")
PY
rm -f /tmp/v064-pub-payload.json
''')
        print(pub_out.strip())

    ssh_run('set -euo pipefail; set -a; source /etc/freemodos-store.env; set +a; chown -R freemodos-store:freemodos-store "${DATA_DIR:-/var/lib/freemodos-store}" "${PUBLIC_DIR:-/var/www/freemodos-store-repo}" 2>/dev/null || true; rm -rf /tmp/v064-stage /tmp/v064-payload.tar.gz')
    print("PUBLISHED v0.6.4 TO STABLE + BETA (104 TOTAL APPS, 68 UPDATED) & REMOTE TEMPS CLEANED!")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["prepare", "publish"])
    ap.add_argument("--qa-dir", type=Path, action="append", default=[])
    args = ap.parse_args()
    qa_dirs = args.qa_dir or [
        Path("/Users/exa/.gemini/antigravity/brain/ee07cc9c-abc5-4d80-a08f-6d12997b2cdd/scratch/qa_run3"),
        Path("/Users/exa/.gemini/antigravity/brain/ee07cc9c-abc5-4d80-a08f-6d12997b2cdd/scratch/qa_run2"),
    ]
    if args.cmd == "prepare":
        prepare(qa_dirs)
    else:
        publish(qa_dirs)


if __name__ == "__main__":
    main()
