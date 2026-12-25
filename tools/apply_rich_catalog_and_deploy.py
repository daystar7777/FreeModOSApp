#!/usr/bin/env python3
"""Merge, validate, deploy, and publish rich bilingual metadata + media for all 53 FreeModOS Store apps.

Usage:
  # 1. Validate & merge batch_1..5.json into catalog_metadata.json + sync dist/*/package.json
  python3 tools/apply_rich_catalog_and_deploy.py merge

  # 2. Deploy upgraded Store backend (wt-store-upgrade/store) & static SPA (store-web) to live server
  python3 tools/apply_rich_catalog_and_deploy.py deploy-web

  # 3. Apply all 53 apps' categories/descriptions/ko+en translations/notes/media to live DB & sign+publish stable+beta
  python3 tools/apply_rich_catalog_and_deploy.py publish-all
"""
from __future__ import annotations

import argparse
import base64
import json
import os
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RICH_DIR = ROOT / "catalog_rich"
OS_MEDIA_DIR = RICH_DIR / "os_media"
CANONICAL_PATH = ROOT / "catalog_metadata.json"
WT_STORE = ROOT.parent / "wt-store-upgrade"
WT_OS = ROOT.parent / "wt-os-store-ui"
SSH_KEY = Path.home() / ".ssh" / "id_ed25519_freemodos_store"
SSH_CTL = Path("/tmp/fmos-ssh-ctl")
REMOTE = "root@46.250.255.147"
OFFICIAL_KEY = Path.home() / ".freemodos" / "official.key"

VALID_CATEGORIES = {
    "office", "productivity", "graphics", "media", "development",
    "ai", "security", "files", "internet", "utilities",
    "system", "education", "games", "os", "other",
}
VALID_SCOPES = {"common", "os", "game"}
EXPECTED_53 = {
    "apiclient", "arcadepack", "arcbox", "bookread", "browser-engine", "calculator",
    "carddeck", "chess", "cliptray", "codepad", "dayplan", "deckstudio", "devkit",
    "diffmerge", "diskbench", "doc-fonts", "docview", "drawboard", "dualpane",
    "emoji-pack", "freemodos-buildkit", "freemodos-welcome", "getflow", "gitdesk",
    "gridstudio", "hexview", "hidpi-fonts", "imgbatch", "keyvault", "localdrop",
    "mdok", "mediaplay", "modchat", "netprobe", "pdfcraft", "photostudio", "picview",
    "puzzles", "quickfind", "renamer", "rssreader", "scicalc", "sheetlite", "snapnote",
    "snipbox", "soundlab", "spritepad", "tabledb", "treemap", "typeflow", "vectorstudio",
    "wikinote", "wordstudio",
}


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


def merge_and_validate() -> dict:
    merged: dict[str, dict] = {}
    for idx in range(1, 6):
        p = RICH_DIR / f"batch_{idx}.json"
        if not p.exists():
            raise SystemExit(f"Missing batch file: {p}")
        data = json.loads(p.read_text(encoding="utf-8"))
        if not isinstance(data, dict):
            raise SystemExit(f"Batch {p} must be a JSON object keyed by app_id")
        for aid, entry in data.items():
            if aid in merged:
                raise SystemExit(f"Duplicate app_id across batches: {aid}")
            merged[aid] = entry

    missing = sorted(EXPECTED_53 - set(merged.keys()))
    extra = sorted(set(merged.keys()) - EXPECTED_53)
    if missing or extra:
        raise SystemExit(f"App ID mismatch! missing={missing} extra={extra}")

    cat_counts: dict[str, int] = {}
    errors: list[str] = []
    for aid in sorted(merged.keys()):
        e = merged[aid]
        cat = str(e.get("category") or "").strip()
        sc = str(e.get("target_scope") or "").strip()
        if cat not in VALID_CATEGORIES:
            errors.append(f"{aid}: invalid category {cat!r}")
        if sc not in VALID_SCOPES:
            errors.append(f"{aid}: invalid target_scope {sc!r}")
        cat_counts[cat] = cat_counts.get(cat, 0) + 1
        for lang in ("ko", "en"):
            tr = e.get(lang)
            if not isinstance(tr, dict):
                errors.append(f"{aid}: missing {lang} object")
                continue
            nm = (tr.get("name") or "").strip()
            sm = (tr.get("summary") or "").strip()
            ds = (tr.get("description") or "").strip()
            if not (1 <= len(nm) <= 64):
                errors.append(f"{aid}.{lang}.name len={len(nm)} out of 1..64")
            if not (10 <= len(sm) <= 200):
                errors.append(f"{aid}.{lang}.summary len={len(sm)} out of 10..200")
            if not (400 <= len(ds) <= 20000):
                errors.append(f"{aid}.{lang}.description len={len(ds)} out of 400..20000")
            if "## " not in ds:
                errors.append(f"{aid}.{lang}.description missing structured '## ' sections")
            if "- " not in ds and "• " not in ds:
                errors.append(f"{aid}.{lang}.description missing bullet items")
        notes = (e.get("notes_ko") or "").strip()
        if not notes or len(notes) > 500:
            errors.append(f"{aid}.notes_ko invalid len={len(notes)}")

    if errors:
        raise SystemExit("Validation errors:\n  " + "\n  ".join(errors))

    ordered = {aid: merged[aid] for aid in sorted(merged.keys())}
    CANONICAL_PATH.write_text(json.dumps(ordered, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    # Sync local dist/<aid>/package.json metadata for the 46 appstore-apps
    synced = 0
    for aid, e in ordered.items():
        pkg_json = ROOT / "dist" / aid / "package.json"
        if pkg_json.exists():
            doc = json.loads(pkg_json.read_text(encoding="utf-8"))
            doc["category"] = e["category"]
            doc["target_scope"] = e["target_scope"]
            doc["languages"] = e.get("languages", "common,ko,en")
            doc["name"] = e["ko"]["name"]
            doc["summary"] = e["ko"]["summary"]
            doc["description"] = e["ko"]["description"]
            doc["notes"] = e["notes_ko"]
            doc["translations"] = {"ko": e["ko"], "en": e["en"]}
            pkg_json.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            synced += 1

    print(f"MERGED & VALIDATED 53 apps -> {CANONICAL_PATH} (synced {synced} dist/*/package.json)")
    print("Category distribution:", json.dumps(dict(sorted(cat_counts.items())), ensure_ascii=False))
    return ordered


def deploy_web() -> None:
    store_src = WT_STORE / "store"
    web_src = WT_STORE / "store-web"
    assert (store_src / "freemodos_store" / "guests_snapin.py").exists(), "Missing guests_snapin.py in wt-store-upgrade!"
    assert (web_src / "app.js").exists(), "Missing store-web/app.js!"

    with tempfile.TemporaryDirectory() as td:
        tar_path = Path(td) / "store-release.tar.gz"
        with tarfile.open(tar_path, "w:gz") as tf:
            for item in ("freemodos_store", "wsgi.py", "requirements.txt"):
                tf.add(store_src / item, arcname=f"store/{item}")
            tf.add(WT_STORE / "tools" / "fmpkg.py", arcname="store/fmpkg.py")
            for item in ("index.html", "app.js", "styles.css", "config.js", "favicon.svg"):
                tf.add(web_src / item, arcname=f"store-web/{item}")
        scp_to_remote(tar_path, "/tmp/store-release-rich.tar.gz")

    rel_name = "20261225-rich-catalog-v1"
    out = ssh_run(f"""set -euo pipefail
REL="/opt/freemodos-store/releases/{rel_name}"
rm -rf "$REL" /tmp/store-stage-rich
mkdir -p "$REL" /tmp/store-stage-rich
tar -xzf /tmp/store-release-rich.tar.gz -C /tmp/store-stage-rich
cp -a /tmp/store-stage-rich/store/. "$REL/"
chown -R root:freemodos-store "$REL"
chmod -R g+rX,o-rwx "$REL"
# Keep backup of previous store-web & install updated static SPA
cp -a /var/www/freemodos-store-web "/var/www/freemodos-store-web.bak-{rel_name}" 2>/dev/null || true
install -m 0644 -o root -g www-data /tmp/store-stage-rich/store-web/* /var/www/freemodos-store-web/
ln -sfn "$REL" /opt/freemodos-store/current
systemctl restart freemodos-store
sleep 1
systemctl is-active freemodos-store
curl -fsS http://127.0.0.1:4190/healthz
rm -rf /tmp/store-stage-rich /tmp/store-release-rich.tar.gz
""")
    print("DEPLOY WEB OK:\n", out.strip())


def publish_all() -> None:
    if not CANONICAL_PATH.exists():
        raise SystemExit(f"Run `merge` first: {CANONICAL_PATH} missing")
    if not OFFICIAL_KEY.exists():
        raise SystemExit(f"Missing official signing key: {OFFICIAL_KEY}")

    # Load fmpkg from wt-store-upgrade for offline Ed25519 + ML-DSA-65 signing
    sys.path.insert(0, str(WT_OS / "tools"))
    import fmpkg  # type: ignore

    meta = json.loads(CANONICAL_PATH.read_text(encoding="utf-8"))
    # Pack catalog_metadata.json + os_media PNGs into one tarball and upload via ControlMaster
    with tempfile.TemporaryDirectory() as td:
        tar_path = Path(td) / "rich-catalog-payload.tar.gz"
        with tarfile.open(tar_path, "w:gz") as tf:
            tf.add(CANONICAL_PATH, arcname="catalog_metadata.json")
            if OS_MEDIA_DIR.exists():
                tf.add(OS_MEDIA_DIR, arcname="os_media")
        scp_to_remote(tar_path, "/tmp/rich-catalog-payload.tar.gz")

    # Step A: Apply all 53 metadata/categories/translations/notes/media in DB
    apply_script = r'''set -euo pipefail
set -a; source /etc/freemodos-store.env; set +a
CUR=$(readlink -f /opt/freemodos-store/current)
rm -rf /tmp/rich-cat-work && mkdir -p /tmp/rich-cat-work
tar -xzf /tmp/rich-catalog-payload.tar.gz -C /tmp/rich-cat-work
PYTHONPATH="$CUR" /opt/freemodos-store/venv/bin/python - <<'PY'
import json
from pathlib import Path
import sqlalchemy as sa
from freemodos_store import create_app, db, services

app = create_app()
eng = app.extensions["store.engine"]
store_ctx = app.extensions["store"]
meta = json.loads(Path("/tmp/rich-cat-work/catalog_metadata.json").read_text(encoding="utf-8"))
os_media = Path("/tmp/rich-cat-work/os_media")

updated_apps = 0
updated_tr = 0
updated_notes = 0
uploaded_media = 0

with eng.begin() as c:
    admin_row = c.execute(sa.select(db.users).where(db.users.c.role == "admin").limit(1)).mappings().first()
    admin_id = admin_row["id"] if admin_row else 1

    for aid, e in sorted(meta.items()):
        a = services.app_by_id(c, aid)
        if not a or a["status"] != "approved":
            raise RuntimeError(f"Approved app not found in DB: {aid}")
        uid = a["developer_id"]
        ko = e["ko"]
        en = e["en"]
        langs = services.normalize_languages(e.get("languages", "common,ko,en"))
        scope = services.normalize_scope(e["target_scope"], e["category"])
        c.execute(
            db.apps.update().where(db.apps.c.id == a["id"]).values(
                name=ko["name"].strip(),
                summary=ko["summary"].strip(),
                description=ko["description"].strip(),
                category=e["category"],
                target_scope=scope,
                languages=langs,
                featured=bool(e.get("featured", False)),
            )
        )
        updated_apps += 1

        for lang_code, tr in (("ko", ko), ("en", en)):
            services.upsert_translation(c, uid, aid, lang_code, tr["name"], tr["summary"], tr["description"])
            updated_tr += 1

        note_txt = (e.get("notes_ko") or "").strip()
        if note_txt:
            for ch in ("stable", "beta"):
                v_id = c.execute(
                    sa.select(db.versions.c.id)
                    .where(db.versions.c.app == a["id"], db.versions.c.channel == ch, db.versions.c.status == "approved")
                    .order_by(db.versions.c.id.desc())
                    .limit(1)
                ).scalar()
                if v_id:
                    c.execute(db.versions.update().where(db.versions.c.id == v_id).values(notes=note_txt))
                    updated_notes += 1

        mdir = os_media / aid
        if mdir.is_dir():
            ic = mdir / "icon.png"
            if ic.exists():
                services.upload_media(store_ctx, c, uid, aid, "icon", 0, ic.read_bytes())
                uploaded_media += 1
            for slot in range(4):
                sh = mdir / f"shot_{slot}.png"
                if sh.exists():
                    services.upload_media(store_ctx, c, uid, aid, "screenshot", slot, sh.read_bytes())
                    uploaded_media += 1

    services.audit(c, admin_id, "catalog.rich_upgrade", "all-53", f"apps={updated_apps} tr={updated_tr} media={uploaded_media}")

print(json.dumps({
    "updated_apps": updated_apps,
    "updated_tr": updated_tr,
    "updated_notes": updated_notes,
    "uploaded_media": uploaded_media,
}))
PY
'''
    res_apply = ssh_run(apply_script)
    print("DB UPDATE OK:", res_apply.strip())

    # Step B: Prepare -> Offline Sign (Ed25519 + ML-DSA-65) -> Publish BOTH stable and beta channels
    key_obj = fmpkg.load_key_text(OFFICIAL_KEY.read_text(encoding="utf-8"))
    key_id = fmpkg.key_id_of(key_obj)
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
    print(json.dumps({{
        "id": pub["id"],
        "channel": pub["channel"],
        "serial": int(pub["serial"]),
        "body": pub["body"],
        "catalog_body": pub["catalog_body"],
        "catalog_bytes": len(pub["catalog_body"].encode("utf-8")),
    }}))
PY
''')
        cand = json.loads(prep_raw.strip().splitlines()[-1])
        print(f"Prepared {ch}: id={cand['id']} serial={cand['serial']} catalog_bytes={cand['catalog_bytes']} ({cand['catalog_bytes']/1024:.1f} KiB)")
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
            scp_to_remote(local_pub, "/tmp/rich-pub-payload.json")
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
payload = json.loads(Path("/tmp/rich-pub-payload.json").read_text(encoding="utf-8"))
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
rm -f /tmp/rich-pub-payload.json
''')
        print(pub_out.strip())

    # Cleanup remote temp files
    ssh_run("rm -rf /tmp/rich-cat-work /tmp/rich-catalog-payload.tar.gz")
    print("ALL 53 APPS PUBLISHED & REMOTE TEMPS CLEANED!")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("cmd", choices=["merge", "deploy-web", "publish-all"])
    args = ap.parse_args()
    if args.cmd == "merge":
        merge_and_validate()
    elif args.cmd == "deploy-web":
        deploy_web()
    elif args.cmd == "publish-all":
        publish_all()


if __name__ == "__main__":
    main()
