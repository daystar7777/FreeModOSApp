#!/usr/bin/env python3
"""Reusable Semantic v3 Wave Publisher for FreeModOS App Store (`https://store.freemodos.com`).

Publishes any wave of upgraded apps cleanly & incrementally:
  1. `prepare`: updates `releases/<tag>.json`, `releases/SHA256SUMS.txt`, and `apps_manifest.json` notes.
  2. `github`: creates/updates GitHub Release `<tag>` on `daystar7777/FreeModOSApp` with all wave `.fmp` files.
  3. `publish`: opens/reuses ONE SSH ControlMaster (`/tmp/fmos-ssh-ctl`), uploads metadata + screenshots,
     verifies SHA-256 on remote after fetching from GitHub Release, registers & approves new versions,
     signs `index.fmi` & `catalog.sig` OFFLINE on Mac (`~/.freemodos/official.key`, Ed25519 + ML-DSA-65),
     enforces `catalog.json < 1 MiB` (`fmpkg.MAX_INDEX`), publishes `stable` + `beta`, and cleans remote `/tmp`.

NEVER copies private keys to the remote server.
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
SHA256SUMS_PATH = ROOT / "releases" / "SHA256SUMS.txt"

SSH_KEY = Path.home() / ".ssh" / "id_ed25519_freemodos_store"
SSH_CTL = Path("/tmp/fmos-ssh-ctl")
REMOTE = "root@46.250.255.147"
OFFICIAL_KEY = Path.home() / ".freemodos" / "official.key"
V3_NOTES_KO = "Semantic Control v3 (전 기능 커맨드·컨트롤·스키마 노출) 및 OS 바운드 시멘틱 로그 통합"


def ensure_ssh_ctl() -> None:
    if SSH_CTL.exists():
        chk = subprocess.run(
            ["ssh", "-O", "check", "-o", f"ControlPath={SSH_CTL}", REMOTE],
            capture_output=True,
        )
        if chk.returncode == 0:
            return
        SSH_CTL.unlink(missing_ok=True)
    subprocess.run(
        [
            "ssh", "-fNM", "-o", "BatchMode=yes",
            "-i", str(SSH_KEY),
            "-o", "StrictHostKeyChecking=accept-new",
            "-o", "ServerAliveInterval=30",
            "-o", "ServerAliveCountMax=6",
            "-o", f"ControlPath={SSH_CTL}",
            "-o", "ControlPersist=60m",
            REMOTE,
        ],
        check=True,
    )


def ssh_base_args() -> list[str]:
    ensure_ssh_ctl()
    return [
        "ssh", "-o", "BatchMode=yes",
        "-i", str(SSH_KEY),
        "-o", "StrictHostKeyChecking=accept-new",
        "-o", f"ControlPath={SSH_CTL}",
        REMOTE,
    ]


def ssh_run(script: str, stdin_bytes: bytes | None = None) -> str:
    res = subprocess.run(ssh_base_args() + [script], input=stdin_bytes, capture_output=True)
    if res.returncode != 0:
        sys.stderr.write(res.stdout.decode("utf-8", errors="replace"))
        sys.stderr.write(res.stderr.decode("utf-8", errors="replace"))
        raise SystemExit(f"ssh_run failed with code {res.returncode}")
    return res.stdout.decode("utf-8", errors="replace")


def scp_to_remote(local_path: Path, remote_path: str) -> None:
    ssh_run(f"cat > {remote_path}", stdin_bytes=local_path.read_bytes())


def prepare(tag: str, prev_release: Path, target_ids: list[str], notes: str) -> None:
    canonical: dict[str, dict] = json.loads(CANONICAL_PATH.read_text(encoding="utf-8"))
    prev = json.loads(prev_release.read_text(encoding="utf-8"))
    mirror_base = f"https://github.com/daystar7777/FreeModOSApp/releases/download/{tag}"

    pkgs_by_id = {p["id"]: p for p in prev["packages"]}
    existing_sums = {}
    if SHA256SUMS_PATH.is_file():
        for ln in SHA256SUMS_PATH.read_text(encoding="utf-8").splitlines():
            parts = ln.strip().split()
            if len(parts) >= 2:
                existing_sums[parts[-1]] = parts[0]

    for aid in target_ids:
        assert aid in canonical, f"Unknown app id in catalog_metadata.json: {aid}"
        d = ROOT / "dist" / aid
        pkg_path = d / "package.json"
        assert pkg_path.is_file(), f"Missing {pkg_path}"
        pkg = json.loads(pkg_path.read_text(encoding="utf-8"))
        fmp = d / pkg["filename"]
        assert fmp.is_file(), f"Missing {fmp}"
        raw = fmp.read_bytes()
        sha = hashlib.sha256(raw).hexdigest()
        assert sha == pkg["sha256"], f"{aid}: sha256 mismatch"
        e = canonical[aid]
        prev_entry = pkgs_by_id.get(aid, {})
        pkgs_by_id[aid] = {
            "id": aid,
            "track": pkg.get("track", prev_entry.get("track", "B")),
            "name": e["ko"]["name"].strip(),
            "category": e["category"],
            "version": pkg["version"],
            "filename": pkg["filename"],
            "size": len(raw),
            "file_count": pkg["file_count"],
            "sha256": sha,
            "caps": pkg.get("caps", prev_entry.get("caps", [])),
            "homepage": pkg.get("homepage", prev_entry.get("homepage", "")),
            "license": pkg.get("license", prev_entry.get("license", "MIT")),
            "notes": notes,
            "mirror_url": f"{mirror_base}/{pkg['filename']}",
            "verified_runner": True,
            "verified_semantic": True,
            "verified_semantic_v3": True,
            "verified_visual_qa": True,
        }
        # Remove old filename for this aid from SHA256SUMS if superseded
        prefix = f"{aid}-"
        for k in list(existing_sums.keys()):
            if k.startswith(prefix) and k.endswith(".fmp") and k != pkg["filename"]:
                del existing_sums[k]
        existing_sums[pkg["filename"]] = sha

    pkgs = sorted(pkgs_by_id.values(), key=lambda x: x["id"])
    rel = {
        "release": tag,
        "repo": "daystar7777/FreeModOSApp",
        "count": len(pkgs),
        "new_native_apps": [],
        "updated_apps": target_ids,
        "packages": pkgs,
    }
    out_rel = ROOT / "releases" / f"{tag}.json"
    out_rel.write_text(json.dumps(rel, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

    sum_lines = [f"{sha}  {fname}" for fname, sha in sorted(existing_sums.items())]
    SHA256SUMS_PATH.write_text("\n".join(sum_lines) + "\n", encoding="utf-8")
    print(f"PREPARE {tag} OK: updated={len(target_ids)} apps, total_packages={len(pkgs)}, sha256sums={len(sum_lines)}")


def upload_github(tag: str, target_ids: list[str], title: str) -> None:
    rel_doc = json.loads((ROOT / "releases" / f"{tag}.json").read_text(encoding="utf-8"))
    rel_by_id = {p["id"]: p for p in rel_doc["packages"]}
    files = [str(ROOT / "dist" / aid / rel_by_id[aid]["filename"]) for aid in target_ids]
    chk = subprocess.run(["gh", "release", "view", tag, "--repo", "daystar7777/FreeModOSApp"], capture_output=True)
    if chk.returncode != 0:
        subprocess.run(
            [
                "gh", "release", "create", tag,
                "--repo", "daystar7777/FreeModOSApp",
                "--title", title,
                "--notes", f"{title}\n\nApps ({len(target_ids)}): {', '.join(target_ids)}\n\n{V3_NOTES_KO}",
                *files,
            ],
            check=True,
        )
    else:
        subprocess.run(
            ["gh", "release", "upload", tag, "--repo", "daystar7777/FreeModOSApp", "--clobber", *files],
            check=True,
        )
    print(f"GITHUB RELEASE {tag} OK: uploaded {len(files)} .fmp packages")


def publish(tag: str, target_ids: list[str], notes: str) -> None:
    assert OFFICIAL_KEY.is_file(), f"Missing official key: {OFFICIAL_KEY}"
    sys.path.insert(0, str(SDK / "tools"))
    import fmpkg  # type: ignore

    canonical = json.loads(CANONICAL_PATH.read_text(encoding="utf-8"))
    rel_doc = json.loads((ROOT / "releases" / f"{tag}.json").read_text(encoding="utf-8"))
    rel_by_id = {p["id"]: p for p in rel_doc["packages"]}

    key_obj = fmpkg.load_key_text(OFFICIAL_KEY.read_text(encoding="utf-8"))
    key_id = fmpkg.key_id_of(key_obj)

    items = []
    safe_tag = tag.replace(".", "_")
    with tempfile.TemporaryDirectory() as td:
        tar_path = Path(td) / f"{safe_tag}-payload.tar.gz"
        with tarfile.open(tar_path, "w:gz") as tf:
            for aid in target_ids:
                e = canonical[aid]
                rel = rel_by_id[aid]
                d = ROOT / "dist" / aid
                fmp_blob = (d / rel["filename"]).read_bytes()
                ed_sig = fmpkg.sign_package(key_obj, fmp_blob).hex()
                pq_raw = fmpkg.sign_package_pqc(key_obj, fmp_blob)
                pq_sig = fmpkg.b64u_encode(pq_raw) if pq_raw else ""

                media = []
                icon_p = d / "icon.png"
                if icon_p.is_file():
                    icon_arc = f"media/{aid}/icon.png"
                    tf.add(icon_p, arcname=icon_arc)
                    media.append({"kind": "icon", "slot": 0, "arc": icon_arc})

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
                    "homepage": rel["homepage"],
                    "category": e["category"],
                    "target_scope": e["target_scope"],
                    "languages": e.get("languages", "common,ko,en"),
                    "featured": bool(e.get("featured", False)),
                    "notes_ko": notes,
                    "ko": e["ko"],
                    "en": e["en"],
                    "dev_sig_ed25519": ed_sig,
                    "dev_sig_mldsa65": pq_sig,
                    "media": media,
                })

            payload_json = Path(td) / "payload.json"
            payload_json.write_text(
                json.dumps({"tag": tag, "dev_key_id": key_id, "items": items}, ensure_ascii=False, indent=2),
                encoding="utf-8",
            )
            tf.add(payload_json, arcname="payload.json")

        remote_tar = f"/tmp/{safe_tag}-payload.tar.gz"
        print(f"Uploading {tar_path.stat().st_size / 1024:.1f} KiB payload ({len(items)} apps)...")
        scp_to_remote(tar_path, remote_tar)

    remote_register = f'''set -euo pipefail
set -a; source /etc/freemodos-store.env; set +a
CUR=$(readlink -f /opt/freemodos-store/current)
STAGE="/tmp/{safe_tag}-stage"
rm -rf "$STAGE" && mkdir -p "$STAGE/fmp"
tar -xzf /tmp/{safe_tag}-payload.tar.gz -C "$STAGE"
PYTHONPATH="$CUR" /opt/freemodos-store/venv/bin/python - <<'PY'
import hashlib, json, sys, urllib.request
from pathlib import Path
import sqlalchemy as sa
from freemodos_store import create_app, db, services

STAGE = Path("/tmp/{safe_tag}-stage")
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
    if dev_uid is None:
        dev_uid = c.execute(sa.select(db.developers.c.user_id).where(db.developers.c.status == "approved").limit(1)).scalar()
    assert admin_uid is not None and dev_uid is not None

summary = {{"updated_apps": 0, "created_apps": 0, "submitted_versions": 0, "approved_versions": 0, "media_uploaded": 0}}

for it in payload["items"]:
    aid = it["id"]
    ko = it["ko"]
    en = it["en"]
    langs = services.normalize_languages(it.get("languages", "common,ko,en"))
    scope = services.normalize_scope(it["target_scope"], it["category"])
    req = urllib.request.Request(it["mirror_url"], headers={{"User-Agent": "FreeModOS-Store-Importer/1.0"}})
    with urllib.request.urlopen(req, timeout=180) as resp:
        data = resp.read()
    assert len(data) == it["size"], f"{{aid}}: size mismatch {{len(data)}} != {{it['size']}}"
    got = hashlib.sha256(data).hexdigest()
    assert got == it["sha256"], f"{{aid}}: sha256 mismatch"
    print(f"[REMOTE] Verified {{it['filename']}} ({{len(data):,}} B)", file=sys.stderr)

    with eng.begin() as c:
        existing_app = c.execute(sa.select(db.apps).where(db.apps.c.app_id == aid)).mappings().first()
        if existing_app is None:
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
        else:
            app_pk = existing_app["id"]
            app_status = existing_app["status"]
            summary["updated_apps"] += 1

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
            ver_pk = services.submit_version(
                store_ctx, c, dev_uid, aid, data, "stable",
                it["notes_ko"], it["dev_sig_ed25519"], it["dev_sig_mldsa65"], it["mirror_url"],
            )
            ver_status = "pending"
            summary["submitted_versions"] += 1

        if app_status != "approved":
            services.decide_app(c, admin_uid, app_pk, True, f"Approved {{aid}} (Semantic Control v3 + Bounded Log {{payload['tag']}})")
        if ver_status != "approved":
            services.decide_version(c, admin_uid, ver_pk, True, f"Approved {{aid}} v{{it['version']}} (Semantic Control v3 + Bounded Log {{payload['tag']}})")
            summary["approved_versions"] += 1
        if existing_app is None:
            services.set_app_featured(c, admin_uid, app_pk, bool(it.get("featured", False)))

with eng.begin() as c:
    total_approved = c.execute(sa.select(sa.func.count()).select_from(db.apps).where(db.apps.c.status == "approved")).scalar()
    services.audit(c, admin_uid, f"catalog.{{payload['tag']}}", f"{{len(payload['items'])}}_apps_semantic_v3", json.dumps(summary))
    summary["total_approved_apps"] = int(total_approved)

print(json.dumps(summary, indent=2))
PY
'''
    res_reg = ssh_run(remote_register)
    print("REMOTE REGISTER & APPROVE OK:\n", res_reg.strip())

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
            scp_to_remote(local_pub, f"/tmp/{safe_tag}-pub-payload.json")
        finally:
            local_pub.unlink(missing_ok=True)

        pub_out = ssh_run(f'''set -euo pipefail
set -a; source /etc/freemodos-store.env; set +a
CUR=$(readlink -f /opt/freemodos-store/current)
PYTHONPATH="$CUR" /opt/freemodos-store/venv/bin/python - <<'PY'
import json
from pathlib import Path
import sqlalchemy as sa
from freemodos_store import create_app, db, services
payload = json.loads(Path("/tmp/{safe_tag}-pub-payload.json").read_text(encoding="utf-8"))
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
    print(f"PUBLISHED {{pub['channel']}}: serial={{pub['serial']}} id={{pub['id']}}")
PY
rm -f /tmp/{safe_tag}-pub-payload.json
''')
        print(pub_out.strip())

    ssh_run(f'set -euo pipefail; set -a; source /etc/freemodos-store.env; set +a; chown -R freemodos-store:freemodos-store "${{DATA_DIR:-/var/lib/freemodos-store}}" "${{PUBLIC_DIR:-/var/www/freemodos-store-repo}}" 2>/dev/null || true; rm -rf /tmp/{safe_tag}-stage /tmp/{safe_tag}-payload.tar.gz')
    print(f"PUBLISHED {tag} ({len(target_ids)} apps) TO STABLE + BETA & CLEANED REMOTE TEMPS!")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("cmd", choices=["prepare", "github", "publish", "all"])
    ap.add_argument("--tag", required=True)
    ap.add_argument("--prev-release", type=Path, required=True)
    ap.add_argument("--ids", nargs="+", required=True)
    ap.add_argument("--title", default="")
    ap.add_argument("--notes", default=V3_NOTES_KO)
    args = ap.parse_args()
    title = args.title or f"{args.tag} — Semantic Control v3 & OS Bounded Semantic Log ({len(args.ids)} apps)"
    if args.cmd in ("prepare", "all"):
        prepare(args.tag, args.prev_release, args.ids, args.notes)
    if args.cmd in ("github", "all"):
        upload_github(args.tag, args.ids, title)
    if args.cmd in ("publish", "all"):
        publish(args.tag, args.ids, args.notes)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
