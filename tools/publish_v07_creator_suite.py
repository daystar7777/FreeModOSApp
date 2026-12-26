#!/usr/bin/env python3
"""Prepare, release, and publish Wave v0.7.0 — Creator Suite (12 new MIT native Rust apps
+ UpGet v0.4.0 with 15 new Creator open-source recipes = 40 total recipes) + compacted
catalog metadata for all 116 approved apps on https://store.freemodos.com.

Security guarantees:
- NEVER copies `~/.freemodos/official.key` or any private key to the remote server.
- All `.fmp` developer signatures, `index.fmi`, and `catalog.sig` Ed25519 + ML-DSA-65 hybrid
  signing run OFFLINE on this Mac.
- Uses ONE SSH ControlMaster socket (`/tmp/fmos-ssh-ctl`) to avoid `ufw limit 22/tcp`.
- Server downloads `.fmp` artifacts from GitHub Release `v0.7.0` and verifies exact size & SHA-256.
- Enforces `catalog.json < 1,048,576 B` (1 MiB `fmpkg.MAX_INDEX` limit) BEFORE publishing.

Usage:
  .venv/bin/python tools/publish_v07_creator_suite.py prepare
  .venv/bin/python tools/publish_v07_creator_suite.py publish
"""
from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
CANONICAL_PATH = ROOT / "catalog_metadata.json"
MANIFEST_PATH = ROOT / "apps_manifest.json"
WAVE_DIR = ROOT / "catalog_rich" / "wave_v07"
V064_RELEASE_PATH = ROOT / "releases" / "v0.6.4.json"
V070_RELEASE_PATH = ROOT / "releases" / "v0.7.0.json"
SHA256SUMS_PATH = ROOT / "releases" / "SHA256SUMS.txt"

SSH_KEY = Path.home() / ".ssh" / "id_ed25519_freemodos_store"
SSH_CTL = Path("/tmp/fmos-ssh-ctl")
REMOTE = "root@46.250.255.147"
OFFICIAL_KEY = Path.home() / ".freemodos" / "official.key"
MIRROR_BASE = "https://github.com/daystar7777/FreeModOSApp/releases/download/v0.7.0"

WAVE_V07_NATIVE_IDS = [
    "subcraft",
    "reelstudio",
    "screencraft",
    "colorgrade",
    "storyboard",
    "tileforge",
    "voxelcraft",
    "retrosfx",
    "particlestudio",
    "inkstudio",
    "refboard",
    "posesketch",
]
WAVE_V07_IDS = WAVE_V07_NATIVE_IDS + ["upget"]

VALID_CATEGORIES = {
    "office", "productivity", "graphics", "media", "development",
    "ai", "security", "files", "internet", "utilities",
    "system", "education", "games", "os", "other",
}
VALID_SCOPES = {"common", "os", "game"}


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


def prepare() -> None:
    assert len(WAVE_V07_IDS) == 13
    canonical: dict[str, dict] = json.loads(CANONICAL_PATH.read_text(encoding="utf-8"))
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    manifest_by_id = {a["id"]: a for a in manifest["apps"]}

    errors: list[str] = []
    wave_meta: dict[str, dict] = {}
    for aid in WAVE_V07_IDS:
        p = WAVE_DIR / f"{aid}.json"
        if not p.is_file():
            errors.append(f"Missing {p}")
            continue
        e = json.loads(p.read_text(encoding="utf-8"))
        cat = str(e.get("category") or "").strip()
        sc = str(e.get("target_scope") or "").strip()
        if cat not in VALID_CATEGORIES or cat == "other":
            errors.append(f"{aid}: invalid category {cat!r}")
        if sc not in VALID_SCOPES:
            errors.append(f"{aid}: invalid target_scope {sc!r}")
        for lang in ("ko", "en"):
            tr = e.get(lang)
            if not isinstance(tr, dict):
                errors.append(f"{aid}: missing {lang}")
                continue
            nm = (tr.get("name") or "").strip()
            sm = (tr.get("summary") or "").strip()
            ds = (tr.get("description") or "").strip()
            if not (1 <= len(nm) <= 64):
                errors.append(f"{aid}.{lang}.name len={len(nm)}")
            if not (10 <= len(sm) <= 200):
                errors.append(f"{aid}.{lang}.summary len={len(sm)}")
            if not (400 <= len(ds) <= 20000) or "## " not in ds:
                errors.append(f"{aid}.{lang}.description invalid (len={len(ds)})")
        notes = (e.get("notes_ko") or "").strip()
        if not notes or len(notes) > 500:
            errors.append(f"{aid}.notes_ko invalid")
        if aid not in manifest_by_id:
            errors.append(f"{aid}: missing from apps_manifest.json")
        d = ROOT / "dist" / aid
        for req_file in ("package.json", "icon.png", "screenshots/02_app_open.png", "screenshots/03_app_interacted.png"):
            if not (d / req_file).is_file():
                errors.append(f"{aid}: missing dist/{aid}/{req_file}")
        wave_meta[aid] = e

    if errors:
        raise SystemExit("Validation errors:\n  " + "\n  ".join(errors))

    # 1. Merge into catalog_metadata.json (104 + 12 = 116 total approved Store apps!)
    for aid, e in wave_meta.items():
        canonical[aid] = e
    ordered = {aid: canonical[aid] for aid in sorted(canonical.keys())}
    assert len(ordered) == 116, f"Expected 116 total apps in catalog_metadata.json, got {len(ordered)}"
    CANONICAL_PATH.write_text(json.dumps(ordered, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    # 2. Sync apps_manifest.json & dist/<aid>/package.json for all wave apps + compacted existing entries
    for aid, e in ordered.items():
        ko = e["ko"]
        en = e["en"]
        if aid in manifest_by_id:
            ma = manifest_by_id[aid]
            ma["name"] = ko["name"].strip()
            ma["summary"] = ko["summary"].strip()
            ma["description"] = ko["description"].strip()
            ma["category"] = e["category"]
            ma["target_scope"] = e["target_scope"]
            ma["languages"] = e.get("languages", "common,ko,en")
            ma["featured"] = bool(e.get("featured", False))
            ma["translations"] = {"ko": ko, "en": en}
            if aid in wave_meta:
                ma["notes"] = e["notes_ko"].strip()

        pkg_path = ROOT / "dist" / aid / "package.json"
        if pkg_path.is_file():
            pkg = json.loads(pkg_path.read_text(encoding="utf-8"))
            pkg["name"] = ko["name"].strip()
            pkg["summary"] = ko["summary"].strip()
            pkg["description"] = ko["description"].strip()
            pkg["category"] = e["category"]
            pkg["target_scope"] = e["target_scope"]
            pkg["languages"] = e.get("languages", "common,ko,en")
            pkg["featured"] = bool(e.get("featured", False))
            pkg["translations"] = {"ko": ko, "en": en}
            if aid in wave_meta:
                pkg["notes"] = e["notes_ko"].strip()
            pkg_path.write_text(json.dumps(pkg, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    MANIFEST_PATH.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    # 3. Generate releases/v0.7.0.json (97 existing from v0.6.4 + 12 new = 109 appstore-apps packages!)
    v064 = json.loads(V064_RELEASE_PATH.read_text(encoding="utf-8"))
    pkgs = [p for p in v064["packages"] if p["id"] not in set(WAVE_V07_IDS)]
    new_sha_lines: list[str] = []
    replace_names: set[str] = set()

    for aid in WAVE_V07_IDS:
        e = wave_meta[aid]
        d = ROOT / "dist" / aid
        pkg = json.loads((d / "package.json").read_text(encoding="utf-8"))
        fmp = d / pkg["filename"]
        raw = fmp.read_bytes()
        sha = hashlib.sha256(raw).hexdigest()
        assert sha == pkg["sha256"], f"{aid}: sha256 mismatch between .fmp and package.json"
        pkgs.append({
            "id": aid,
            "track": "U" if aid == "upget" else "B",
            "name": e["ko"]["name"].strip(),
            "category": e["category"],
            "version": pkg["version"],
            "filename": pkg["filename"],
            "size": len(raw),
            "file_count": pkg["file_count"],
            "sha256": sha,
            "caps": pkg["caps"],
            "homepage": pkg["homepage"],
            "license": "MIT",
            "notes": e["notes_ko"].strip(),
            "mirror_url": f"{MIRROR_BASE}/{pkg['filename']}",
            "verified_runner": True,
            "verified_semantic": True,
            "verified_visual_qa": True,
        })
        replace_names.add(pkg["filename"])
        new_sha_lines.append(f"{sha}  {pkg['filename']}")

    pkgs.sort(key=lambda x: x["id"])
    v070 = {
        "release": "v0.7.0",
        "repo": "daystar7777/FreeModOSApp",
        "count": len(pkgs),
        "new_native_apps": WAVE_V07_NATIVE_IDS,
        "updated_apps": ["upget"],
        "packages": pkgs,
    }
    V070_RELEASE_PATH.write_text(json.dumps(v070, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    # 4. Update releases/SHA256SUMS.txt idempotently
    existing_lines = [
        ln for ln in SHA256SUMS_PATH.read_text(encoding="utf-8").splitlines()
        if ln.strip() and ln.split()[-1] not in replace_names
    ]
    SHA256SUMS_PATH.write_text("\n".join(existing_lines + new_sha_lines) + "\n", encoding="utf-8")

    cat_counts: dict[str, int] = {}
    for entry in ordered.values():
        cat_counts[entry["category"]] = cat_counts.get(entry["category"], 0) + 1

    print(
        f"PREPARE OK: catalog_metadata.json={len(ordered)} apps, "
        f"v0.7.0.json={len(pkgs)} packages, SHA256SUMS={len(existing_lines) + len(new_sha_lines)} entries"
    )
    print("116-app category distribution:", json.dumps(dict(sorted(cat_counts.items())), ensure_ascii=False))


def publish() -> None:
    assert OFFICIAL_KEY.is_file(), f"Missing official key: {OFFICIAL_KEY}"
    sys.path.insert(0, str(SDK / "tools"))
    import fmpkg  # type: ignore

    canonical = json.loads(CANONICAL_PATH.read_text(encoding="utf-8"))
    v070 = json.loads(V070_RELEASE_PATH.read_text(encoding="utf-8"))
    v070_by_id = {p["id"]: p for p in v070["packages"]}

    key_obj = fmpkg.load_key_text(OFFICIAL_KEY.read_text(encoding="utf-8"))
    key_id = fmpkg.key_id_of(key_obj)

    items = []
    with tempfile.TemporaryDirectory() as td:
        tar_path = Path(td) / "v070-creator-suite-payload.tar.gz"
        with tarfile.open(tar_path, "w:gz") as tf:
            # Include full compacted catalog_metadata.json so existing 103 apps compact in DB too!
            tf.add(CANONICAL_PATH, arcname="catalog_metadata.json")

            for aid in WAVE_V07_IDS:
                e = canonical[aid]
                rel = v070_by_id[aid]
                d = ROOT / "dist" / aid
                fmp_blob = (d / rel["filename"]).read_bytes()
                ed_sig = fmpkg.sign_package(key_obj, fmp_blob).hex()
                pq_raw = fmpkg.sign_package_pqc(key_obj, fmp_blob)
                pq_sig = fmpkg.b64u_encode(pq_raw) if pq_raw else ""

                media = []
                icon_p = d / "icon.png"
                assert icon_p.is_file(), f"Missing icon: {icon_p}"
                icon_arc = f"media/{aid}/icon.png"
                tf.add(icon_p, arcname=icon_arc)
                media.append({"kind": "icon", "slot": 0, "arc": icon_arc})

                for slot, fname in ((0, "02_app_open.png"), (1, "03_app_interacted.png")):
                    sp = d / "screenshots" / fname
                    assert sp.is_file(), f"Missing screenshot: {sp}"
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
                    "homepage": rel["homepage"],
                    "category": e["category"],
                    "target_scope": e["target_scope"],
                    "languages": e.get("languages", "common,ko,en"),
                    "featured": bool(e.get("featured", False)),
                    "notes_ko": e["notes_ko"].strip(),
                    "ko": e["ko"],
                    "en": e["en"],
                    "dev_sig_ed25519": ed_sig,
                    "dev_sig_mldsa65": pq_sig,
                    "media": media,
                })

            payload_json = Path(td) / "payload.json"
            payload_json.write_text(json.dumps({"dev_key_id": key_id, "items": items}, ensure_ascii=False, indent=2), encoding="utf-8")
            tf.add(payload_json, arcname="payload.json")

        print(f"Uploading {tar_path.stat().st_size / 1024:.1f} KiB payload (116 compacted metadata + 13 icons + 26 screenshots)...")
        scp_to_remote(tar_path, "/tmp/v070-creator-suite-payload.tar.gz")

    remote_register = r'''set -euo pipefail
set -a; source /etc/freemodos-store.env; set +a
CUR=$(readlink -f /opt/freemodos-store/current)
STAGE="/tmp/v070-stage"
rm -rf "$STAGE" && mkdir -p "$STAGE/fmp"
tar -xzf /tmp/v070-creator-suite-payload.tar.gz -C "$STAGE"
PYTHONPATH="$CUR" /opt/freemodos-store/venv/bin/python - <<'PY'
import concurrent.futures
import hashlib
import json
import sys
import urllib.request
from pathlib import Path
import sqlalchemy as sa
from freemodos_store import create_app, db, services

STAGE = Path("/tmp/v070-stage")
payload = json.loads((STAGE / "payload.json").read_text(encoding="utf-8"))
all_meta = json.loads((STAGE / "catalog_metadata.json").read_text(encoding="utf-8"))
wave_ids = {it["id"] for it in payload["items"]}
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
    if dev_uid is None:
        dev_uid = c.execute(sa.select(db.developers.c.user_id).where(db.developers.c.status == "approved").limit(1)).scalar()
    assert admin_uid is not None and dev_uid is not None

    existing_pairs = {
        (r.app_id, r.version)
        for r in c.execute(
            sa.select(db.apps.c.app_id, db.versions.c.version).join(db.versions, db.versions.c.app == db.apps.c.id)
        ).fetchall()
    }


def fetch_one(item):
    dest = fmp_dir / item["filename"]
    if dest.is_file() and dest.stat().st_size == item["size"]:
        if hashlib.sha256(dest.read_bytes()).hexdigest() == item["sha256"]:
            return item["id"], "cached"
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
            return item["id"], "downloaded"
        except Exception as exc:
            last_err = exc
    raise RuntimeError(f"Failed downloading {item['id']} from {item['mirror_url']}: {last_err}")


to_dl = [it for it in payload["items"] if (it["id"], it["version"]) not in existing_pairs]
if to_dl:
    with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
        dl_res = list(pool.map(fetch_one, to_dl))
    print(f"[REMOTE] Downloaded & SHA-256 verified {len(dl_res)} v0.7.0 .fmp files from GitHub Releases", file=sys.stderr)

summary = {
    "compacted_existing": 0,
    "created_apps": 0,
    "existing_apps": 0,
    "media_uploaded": 0,
    "translations": 0,
    "submitted_versions": 0,
    "approved_versions": 0,
}

# Step 1: Compact descriptions/translations on existing 103 apps first for 1 MiB headroom
with eng.begin() as c:
    for aid, e in sorted(all_meta.items()):
        if aid in wave_ids:
            continue
        existing = services.app_by_id(c, aid)
        if not existing or existing["status"] != "approved":
            continue
        uid = existing["developer_id"]
        ko = e["ko"]
        en = e["en"]
        c.execute(
            db.apps.update().where(db.apps.c.id == existing["id"]).values(
                name=ko["name"].strip(),
                summary=ko["summary"].strip(),
                description=ko["description"].strip(),
            )
        )
        for lang_code, tr in (("ko", ko), ("en", en)):
            services.upsert_translation(c, uid, aid, lang_code, tr["name"], tr["summary"], tr["description"])
        summary["compacted_existing"] += 1

# Step 2: Create/update all 13 Wave v0.7.0 apps, upload media, submit & approve versions
for it in payload["items"]:
    aid = it["id"]
    ko = it["ko"]
    en = it["en"]
    langs = services.normalize_languages(it.get("languages", "common,ko,en"))
    scope = services.normalize_scope(it["target_scope"], it["category"])

    with eng.begin() as c:
        existing_app = c.execute(sa.select(db.apps).where(db.apps.c.app_id == aid)).mappings().first()
        if existing_app:
            app_pk = existing_app["id"]
            app_status = existing_app["status"]
            summary["existing_apps"] += 1
            c.execute(
                db.apps.update().where(db.apps.c.id == app_pk).values(
                    name=ko["name"].strip(),
                    summary=ko["summary"].strip(),
                    description=ko["description"].strip(),
                    category=it["category"],
                    target_scope=scope,
                    languages=langs,
                    homepage=it["homepage"],
                )
            )
        else:
            app_pk = services.create_app(
                c,
                dev_uid,
                aid,
                ko["name"].strip(),
                ko["summary"].strip(),
                ko["description"].strip(),
                it["category"],
                it["homepage"],
                target_scope=scope,
                languages=langs.split(","),
            )
            app_status = "pending"
            summary["created_apps"] += 1

        for lang_code, tr in (("ko", ko), ("en", en)):
            services.upsert_translation(c, dev_uid, aid, lang_code, tr["name"], tr["summary"], tr["description"])
            summary["translations"] += 1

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

        if app_status != "approved":
            services.decide_app(c, admin_uid, app_pk, True, "Approved v0.7.0 Creator Suite after native FreeModOS Runner + Visual + Semantic QA")
        if ver_status != "approved":
            services.decide_version(c, admin_uid, ver_pk, True, f"Approved v{it['version']} (Wave v0.7.0 Creator Suite)")
            summary["approved_versions"] += 1
        services.set_app_featured(c, admin_uid, app_pk, bool(it.get("featured", False)))

with eng.begin() as c:
    total_approved = c.execute(sa.select(sa.func.count()).select_from(db.apps).where(db.apps.c.status == "approved")).scalar()
    services.audit(c, admin_uid, "catalog.wave_v070", "creator-suite-12-plus-upget040", json.dumps(summary))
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
            scp_to_remote(local_pub, "/tmp/v070-pub-payload.json")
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
payload = json.loads(Path("/tmp/v070-pub-payload.json").read_text(encoding="utf-8"))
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
rm -f /tmp/v070-pub-payload.json
''')
        print(pub_out.strip())

    ssh_run('set -euo pipefail; set -a; source /etc/freemodos-store.env; set +a; chown -R freemodos-store:freemodos-store "${DATA_DIR:-/var/lib/freemodos-store}" "${PUBLIC_DIR:-/var/www/freemodos-store-repo}" 2>/dev/null || true; rm -rf /tmp/v070-stage /tmp/v070-creator-suite-payload.tar.gz')
    print("PUBLISHED v0.7.0 CREATOR SUITE TO STABLE + BETA (116 TOTAL APPS!) & REMOTE TEMPS CLEANED!")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["prepare", "publish"])
    args = ap.parse_args()
    if args.cmd == "prepare":
        prepare()
    else:
        publish()


if __name__ == "__main__":
    raise SystemExit(main())
