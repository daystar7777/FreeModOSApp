#!/usr/bin/env python3
"""Production SSH orchestrator for publishing all 41 verified FreeModOS App Store apps.

Security guarantees:
- NEVER copies `~/.freemodos/official.key` or any private key to the remote server.
- All `index.fmi` and `catalog.sig` cryptographic signing happens OFFLINE on this Mac.
- Uses official `freemodos_store.services` business logic (never raw SQL table hacks).
- Downloads new/updated `.fmp` files on the server from GitHub Release (`--mirror-base`) and verifies exact SHA-256.
- Publishes `stable` first, then `beta` (so both channels include all 43 approved apps).
"""
from __future__ import annotations

import argparse
import base64
import json
import shlex
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
STORE_LOCAL = (
    ROOT.parent / "store-portal-latest/store"
    if (ROOT.parent / "store-portal-latest/store").is_dir()
    else ROOT.parent / "FreeModOSSevice/store"
)
sys.path.insert(0, str(STORE_LOCAL))
sys.path.insert(0, str(SDK / "tools"))

from freemodos_store.pkgformat import fmpkg as store_fmpkg  # noqa: E402
import fmpkg as sdk_fmpkg  # noqa: E402

DEFAULT_SSH_KEY = Path.home() / ".ssh/id_ed25519_freemodos_store"
DEFAULT_OFFICIAL_KEY = Path.home() / ".freemodos/official.key"
DEFAULT_MIRROR_BASE = "https://github.com/daystar7777/FreeModOSApp/releases/download/v0.2.0"
FEATURED_IDS = (
    "photostudio",
    "wordstudio",
    "deckstudio",
    "gridstudio",
    "vectorstudio",
    "mdok",
    "devkit",
    "codepad",
    "keyvault",
    "docview",
    "tabledb",
    "picview",
    "wikinote",
    "drawboard",
    "arcadepack",
    "chess",
)


def ssh_base(target: str, port: int, ssh_key: Path) -> list[str]:
    return [
        "ssh",
        "-i", str(ssh_key),
        "-p", str(port),
        "-o", "BatchMode=yes",
        "-o", "StrictHostKeyChecking=accept-new",
        "-o", "ConnectTimeout=15",
        target,
    ]


def run_ssh(target: str, port: int, ssh_key: Path, remote_cmd: str, stdin_bytes: bytes | None = None) -> str:
    cmd = ssh_base(target, port, ssh_key) + [remote_cmd]
    proc = subprocess.run(cmd, input=stdin_bytes, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if proc.returncode != 0:
        raise RuntimeError(
            f"SSH command failed (rc={proc.returncode}):\n"
            f"STDOUT:\n{proc.stdout.decode('utf-8', 'replace')}\n"
            f"STDERR:\n{proc.stderr.decode('utf-8', 'replace')}"
        )
    return proc.stdout.decode("utf-8", "replace")


REMOTE_INSPECT_PY = r"""
import json, os, sys
sys.path.insert(0, os.environ.get("STORE_CURRENT", "/opt/freemodos-store/current"))
from sqlalchemy import select
from freemodos_store import config, db

cfg = config.load()
engine = db.make_engine(cfg["DATABASE_URL"])
out = {
    "repo_name": cfg.get("REPO_NAME"),
    "public_dir": str(cfg.get("PUBLIC_DIR")),
    "trusted_keys": str(cfg.get("TRUSTED_KEYS")),
    "max_upload": cfg.get("MAX_UPLOAD"),
}
with engine.connect() as conn:
    out["schema_version"] = conn.execute(
        select(db.meta.c.value).where(db.meta.c.key == "schema_version")
    ).scalar()
    out["admins"] = [
        dict(r._mapping)
        for r in conn.execute(
            select(db.users.c.id, db.users.c.email, db.users.c.display_name, db.users.c.role, db.users.c.disabled)
            .where(db.users.c.role == "admin")
        ).fetchall()
    ]
    out["developers"] = [
        {
            "user_id": r.user_id,
            "email": r.email,
            "name": r.name,
            "key_id": r.key_id,
            "status": r.status,
            "ed_prefix": (r.public_key or "")[:16],
            "has_pqc": bool(r.pqc_public_key),
        }
        for r in conn.execute(
            select(
                db.developers.c.user_id,
                db.users.c.email,
                db.developers.c.name,
                db.developers.c.key_id,
                db.developers.c.status,
                db.developers.c.public_key,
                db.developers.c.pqc_public_key,
            ).join(db.users, db.users.c.id == db.developers.c.user_id)
        ).fetchall()
    ]
    out["existing_apps"] = [
        {"id": r.id, "app_id": r.app_id, "name": r.name, "status": r.status, "developer_id": r.developer_id}
        for r in conn.execute(
            select(db.apps.c.id, db.apps.c.app_id, db.apps.c.name, db.apps.c.status, db.apps.c.developer_id)
            .order_by(db.apps.c.app_id)
        ).fetchall()
    ]
    out["publications"] = [
        dict(r._mapping)
        for r in conn.execute(
            select(db.publications.c.id, db.publications.c.channel, db.publications.c.serial, db.publications.c.status)
            .order_by(db.publications.c.id.desc())
            .limit(10)
        ).fetchall()
    ]
engine.dispose()
print(json.dumps(out, indent=2, default=str))
"""


REMOTE_REGISTER_AND_APPROVE_PY = r"""
import concurrent.futures
import hashlib
import json
import os
import sys
import urllib.request
from pathlib import Path

sys.path.insert(0, os.environ.get("STORE_CURRENT", "/opt/freemodos-store/current"))
import sqlalchemy as sa
from freemodos_store import config, db, services, storage

STAGE_DIR = Path(os.environ["STAGE_DIR"])
payload = json.loads((STAGE_DIR / "payload.json").read_text(encoding="utf-8"))
fmp_dir = STAGE_DIR / "fmp"
fmp_dir.mkdir(parents=True, exist_ok=True)


def fetch_one(item):
    dest = fmp_dir / item["filename"]
    if dest.is_file() and dest.stat().st_size == item["size"]:
        if hashlib.sha256(dest.read_bytes()).hexdigest() == item["sha256"]:
            return item["id"], len(dest.read_bytes()), "cached"
    last_err = None
    for attempt in range(3):
        try:
            req = urllib.request.Request(item["mirror_url"], headers={"User-Agent": "FreeModOS-Store-Importer/1.0"})
            with urllib.request.urlopen(req, timeout=180) as resp:
                data = resp.read()
            if len(data) != item["size"]:
                raise RuntimeError(f"size mismatch for {item['id']}: got {len(data)}, expected {item['size']}")
            got_sha = hashlib.sha256(data).hexdigest()
            if got_sha != item["sha256"]:
                raise RuntimeError(f"sha256 mismatch for {item['id']}: got {got_sha}, expected {item['sha256']}")
            dest.write_bytes(data)
            return item["id"], len(data), "downloaded"
        except Exception as exc:
            last_err = exc
    raise RuntimeError(f"Failed downloading {item['id']} from {item['mirror_url']}: {last_err}")


cfg = config.load()
engine = db.make_engine(cfg["DATABASE_URL"])
store = services.Store(
    cfg,
    storage.LocalBlobStore(cfg["DATA_DIR"]),
    storage.LocalPublicRepo(cfg["PUBLIC_DIR"]),
)

with engine.connect() as conn:
    existing_pairs = {
        (r.app_id, r.version)
        for r in conn.execute(
            sa.select(db.apps.c.app_id, db.versions.c.version).join(
                db.versions, db.versions.c.app == db.apps.c.id
            )
        ).fetchall()
    }

to_download = [
    item for item in payload["items"] if (item["id"], item["version"]) not in existing_pairs
]
if to_download:
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
        dl_results = list(pool.map(fetch_one, to_download))
else:
    dl_results = []

print(
    f"[REMOTE] Verified {len(dl_results)} new/updated .fmp packages from GitHub Releases "
    f"({len(payload['items']) - len(to_download)} already in DB)",
    file=sys.stderr,
)

admin_uid = int(payload["admin_uid"])
dev_uid = int(payload["dev_uid"])
summary = {"created_apps": 0, "existing_apps": 0, "media_uploaded": 0, "submitted_versions": 0, "existing_versions": 0, "approved_versions": 0}

for item in payload["items"]:
    aid = item["id"]
    with engine.begin() as conn:
        existing_app = conn.execute(sa.select(db.apps).where(db.apps.c.app_id == aid)).mappings().first()
        if existing_app:
            app_pk = existing_app["id"]
            app_status = existing_app["status"]
            summary["existing_apps"] += 1
        else:
            app_pk = services.create_app(
                conn,
                dev_uid,
                aid,
                item["name"],
                item["summary"],
                item["description"],
                item["category"],
                item["homepage"],
                target_scope=item["target_scope"],
                languages=["common", "en", "ko"],
            )
            app_status = "pending"
            summary["created_apps"] += 1

        for m in item["media"]:
            mp = STAGE_DIR / m["arc"]
            if mp.is_file():
                services.upload_media(store, conn, dev_uid, aid, m["kind"], int(m["slot"]), mp.read_bytes())
                summary["media_uploaded"] += 1

        existing_ver = conn.execute(
            sa.select(db.versions).where(db.versions.c.app == app_pk, db.versions.c.version == item["version"])
        ).mappings().first()
        if existing_ver:
            ver_pk = existing_ver["id"]
            ver_status = existing_ver["status"]
            summary["existing_versions"] += 1
        else:
            fmp_bytes = (fmp_dir / item["filename"]).read_bytes()
            ver_pk = services.submit_version(
                store,
                conn,
                dev_uid,
                aid,
                fmp_bytes,
                "stable",
                item["notes"],
                item["dev_sig_ed25519"],
                item["dev_sig_mldsa65"],
                item["mirror_url"],
            )
            ver_status = "pending"
            summary["submitted_versions"] += 1

        if app_status != "approved":
            services.decide_app(conn, admin_uid, app_pk, True, "Approved after QEMU E2E + Semantic UI QA verification")
        if ver_status != "approved":
            services.decide_version(conn, admin_uid, ver_pk, True, f"Approved v{item['version']}")
            summary["approved_versions"] += 1
        if item.get("featured"):
            services.set_app_featured(conn, admin_uid, app_pk, True)

engine.dispose()
print(json.dumps(summary, indent=2))
"""


REMOTE_PREPARE_CANDIDATE_PY = r"""
import json, os, sys
sys.path.insert(0, os.environ.get("STORE_CURRENT", "/opt/freemodos-store/current"))
from freemodos_store import config, db, services, storage

channel = os.environ["PUB_CHANNEL"]
admin_uid = int(os.environ["ADMIN_UID"])
cfg = config.load()
engine = db.make_engine(cfg["DATABASE_URL"])
store = services.Store(
    cfg,
    storage.LocalBlobStore(cfg["DATA_DIR"]),
    storage.LocalPublicRepo(cfg["PUBLIC_DIR"]),
)
with engine.begin() as conn:
    pub_pk = services.prepare_publication(store, conn, admin_uid, channel, v2=True)
    pub = services.publication(conn, pub_pk)
engine.dispose()
print(json.dumps({
    "pub_pk": pub_pk,
    "channel": pub["channel"],
    "serial": pub["serial"],
    "repo_name": cfg["REPO_NAME"],
    "body": pub["body"],
    "catalog_body": pub["catalog_body"],
}))
"""


REMOTE_PUBLISH_SIGNED_PY = r"""
import json, os, sys
sys.path.insert(0, os.environ.get("STORE_CURRENT", "/opt/freemodos-store/current"))
from freemodos_store import config, db, services, storage

req = json.loads(sys.stdin.read())
cfg = config.load()
engine = db.make_engine(cfg["DATABASE_URL"])
store = services.Store(
    cfg,
    storage.LocalBlobStore(cfg["DATA_DIR"]),
    storage.LocalPublicRepo(cfg["PUBLIC_DIR"]),
)
with engine.begin() as conn:
    services.publish(
        store,
        conn,
        int(req["admin_uid"]),
        int(req["pub_pk"]),
        req["idx_ed_hex"],
        req["idx_pq_b64u"],
        catalog_sig=req["catalog_sig"],
    )
engine.dispose()
print(json.dumps({"published": True, "channel": req["channel"], "serial": req["serial"], "pub_pk": req["pub_pk"]}))
"""


def build_payload_bundle(
    official_key_path: Path,
    mirror_base: str,
    admin_uid: int,
    dev_uid: int,
    only_ids: set[str] | None = None,
) -> tuple[dict, bytes]:
    dev_key = sdk_fmpkg.load_key_text(official_key_path.expanduser().read_text(encoding="utf-8"))
    ed_pub = sdk_fmpkg.public_bytes(dev_key)
    pq_pub = sdk_fmpkg.pqc_public_bytes(dev_key)
    kid = sdk_fmpkg.key_id(ed_pub, pq_pub)

    manifest = json.loads((ROOT / "apps_manifest.json").read_text(encoding="utf-8"))
    items = []
    with tempfile.NamedTemporaryFile(suffix=".tar.gz", delete=False) as tf:
        tar_path = Path(tf.name)
    try:
        with tarfile.open(tar_path, "w:gz") as tar:
            for app in manifest["apps"]:
                aid = app["id"]
                if only_ids is not None and aid not in only_ids:
                    continue
                pj = ROOT / "dist" / aid / "package.json"
                vr = ROOT / "dist" / aid / "verify_report.json"
                if not pj.is_file() or not vr.is_file():
                    continue
                rep = json.loads(vr.read_text(encoding="utf-8"))
                if not rep.get("passed"):
                    continue
                meta = json.loads(pj.read_text(encoding="utf-8"))
                fmp_p = ROOT / "dist" / aid / meta["filename"]
                blob = fmp_p.read_bytes()
                ed_sig = sdk_fmpkg.sign_package(dev_key, blob).hex()
                pq_raw = sdk_fmpkg.sign_package_pqc(dev_key, blob)
                pq_sig = sdk_fmpkg.b64u_encode(pq_raw) if pq_raw else ""

                media_files = []
                icon_p = ROOT / "dist" / aid / "icon.png"
                if icon_p.is_file():
                    arc = f"media/{aid}/icon.png"
                    tar.add(icon_p, arcname=arc)
                    media_files.append({"kind": "icon", "slot": 0, "arc": arc})
                for slot, sname in enumerate(("02_app_open.png", "03_app_interacted.png")):
                    sp = ROOT / "dist" / aid / "screenshots" / sname
                    if sp.is_file():
                        arc = f"media/{aid}/{sname}"
                        tar.add(sp, arcname=arc)
                        media_files.append({"kind": "screenshot", "slot": slot, "arc": arc})

                items.append({
                    "id": aid,
                    "name": meta["name"],
                    "summary": meta["summary"],
                    "description": meta["description"],
                    "category": meta["category"],
                    "target_scope": "game" if meta["category"] == "games" else "common",
                    "homepage": app.get("homepage", meta.get("homepage", "")),
                    "version": meta["version"],
                    "filename": meta["filename"],
                    "sha256": meta["sha256"],
                    "size": len(blob),
                    "notes": meta.get("notes", "Initial verified release"),
                    "mirror_url": f"{mirror_base.rstrip('/')}/{meta['filename']}",
                    "dev_sig_ed25519": ed_sig,
                    "dev_sig_mldsa65": pq_sig,
                    "featured": aid in FEATURED_IDS,
                    "media": media_files,
                })

            payload = {
                "admin_uid": admin_uid,
                "dev_uid": dev_uid,
                "dev_key_id": kid,
                "dev_ed25519_hex": ed_pub.hex(),
                "count": len(items),
                "items": items,
            }
            payload_tmp = Path(tempfile.mkdtemp()) / "payload.json"
            payload_tmp.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            tar.add(payload_tmp, arcname="payload.json")
            payload_tmp.unlink()
            payload_tmp.parent.rmdir()
        tar_bytes = tar_path.read_bytes()
    finally:
        tar_path.unlink(missing_ok=True)
    return payload, tar_bytes


def offline_sign_candidate(official_key_path: Path, cand: dict) -> dict:
    repo_key = store_fmpkg.load_key_text(official_key_path.expanduser().read_text(encoding="utf-8"))
    idx_ed = store_fmpkg.sign_index_body(repo_key, cand["body"])
    idx_pq = store_fmpkg.sign_index_body_pqc(repo_key, cand["body"])
    cat_bytes = cand["catalog_body"].encode("utf-8")
    cat_ed, cat_pq = store_fmpkg.sign_catalog_bytes(
        repo_key, cand["repo_name"], cand["channel"], int(cand["serial"]), cat_bytes
    )
    kid = store_fmpkg.key_id_of(repo_key)
    cat_sig_text = store_fmpkg.format_catalog_sig(
        cand["repo_name"], cand["channel"], int(cand["serial"]), kid, cat_ed, cat_pq
    )
    return {
        "pub_pk": cand["pub_pk"],
        "channel": cand["channel"],
        "serial": cand["serial"],
        "key_id": kid,
        "idx_ed_hex": idx_ed.hex(),
        "idx_pq_b64u": store_fmpkg.b64u_encode(idx_pq),
        "catalog_sig": cat_sig_text,
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("target", help="SSH target (e.g. root@store.example.com)")
    ap.add_argument("--port", type=int, default=22)
    ap.add_argument("--ssh-key", type=Path, default=DEFAULT_SSH_KEY)
    ap.add_argument("--official-key", type=Path, default=DEFAULT_OFFICIAL_KEY)
    ap.add_argument("--mirror-base", default=DEFAULT_MIRROR_BASE)
    ap.add_argument("--store-dir", default="/opt/freemodos-store/current")
    ap.add_argument("--store-venv", default="/opt/freemodos-store/venv/bin/python")
    ap.add_argument("--store-env", default="/etc/freemodos-store.env")
    ap.add_argument("--store-user", default="freemodos-store")
    ap.add_argument("--channels", nargs="+", default=["stable", "beta"])
    ap.add_argument("--only-ids", default="", help="Optional comma-separated subset of app IDs to deploy")
    ap.add_argument("--mode", choices=("inspect", "deploy"), default="inspect")
    args = ap.parse_args()

    def remote_python_cmd(script_code: str, extra_env: dict[str, str] | None = None, read_stdin: bool = False) -> str:
        b64 = base64.b64encode(script_code.encode("utf-8")).decode("ascii")
        env_exports = "".join(f"export {k}={shlex.quote(v)}; " for k, v in (extra_env or {}).items())
        if read_stdin:
            # Write script to a temp file so stdin stays free for JSON payload
            inner = (
                f"set -euo pipefail; set -a; . {shlex.quote(args.store_env)}; set +a; "
                f"export STORE_CURRENT={shlex.quote(args.store_dir)}; {env_exports}"
                f"cd {shlex.quote(args.store_dir)}; "
                f"SCR=$(mktemp); trap 'rm -f \"$SCR\"' EXIT; "
                f"printf '%s' {shlex.quote(b64)} | base64 -d > \"$SCR\"; "
                f"{shlex.quote(args.store_venv)} \"$SCR\""
            )
        else:
            inner = (
                f"set -euo pipefail; set -a; . {shlex.quote(args.store_env)}; set +a; "
                f"export STORE_CURRENT={shlex.quote(args.store_dir)}; {env_exports}"
                f"cd {shlex.quote(args.store_dir)}; "
                f"printf '%s' {shlex.quote(b64)} | base64 -d | {shlex.quote(args.store_venv)} -"
            )
        if args.store_user:
            return f"sudo -u {shlex.quote(args.store_user)} bash -lc {shlex.quote(inner)}"
        return f"bash -lc {shlex.quote(inner)}"

    info = json.loads(run_ssh(args.target, args.port, args.ssh_key, remote_python_cmd(REMOTE_INSPECT_PY)))
    if args.mode == "inspect":
        print(json.dumps(info, indent=2, ensure_ascii=False))
        return 0

    # Match local official.key against server's approved developer & admin!
    local_key = sdk_fmpkg.load_key_text(args.official_key.expanduser().read_text(encoding="utf-8"))
    local_kid = sdk_fmpkg.key_id(sdk_fmpkg.public_bytes(local_key), sdk_fmpkg.pqc_public_bytes(local_key))
    dev = next((d for d in info["developers"] if d["key_id"] == local_kid and d["status"] == "approved"), None)
    admin = next((a for a in info["admins"] if not a["disabled"]), None)
    if not dev or not admin:
        raise SystemExit(f"Cannot match approved developer for key_id={local_kid} or active admin on server: {info}")

    only_ids = {s.strip() for s in args.only_ids.split(",") if s.strip()} if args.only_ids else None
    print(f"[1/5] Preparing signed metadata + media bundle locally (key_id={local_kid}, dev_uid={dev['user_id']}, admin_uid={admin['id']})...")
    payload, tar_bytes = build_payload_bundle(args.official_key, args.mirror_base, admin["id"], dev["user_id"], only_ids=only_ids)
    expected_count = len(only_ids) if only_ids is not None else 41
    assert payload["count"] == expected_count, f"Expected {expected_count} verified apps, found {payload['count']}"
    print(f"      Bundle ready: {payload['count']} apps, {len(tar_bytes) / (1024*1024):.2f} MiB compressed media+metadata")

    stage_dir = "/tmp/fmos-deploy-41"
    print(f"[2/5] Uploading media+metadata bundle to {args.target}:{stage_dir}...")
    upload_cmd = (
        f"rm -rf {stage_dir} && mkdir -p {stage_dir} && tar -C {stage_dir} -xzf - && "
        f"chown -R {shlex.quote(args.store_user)}:{shlex.quote(args.store_user)} {stage_dir} && chmod 700 {stage_dir}"
    )
    run_ssh(args.target, args.port, args.ssh_key, upload_cmd, stdin_bytes=tar_bytes)

    print(f"[3/5] Downloading new/updated .fmp files from {args.mirror_base} (SHA-256 verified), registering & approving on server...")
    reg_out = run_ssh(
        args.target,
        args.port,
        args.ssh_key,
        remote_python_cmd(REMOTE_REGISTER_AND_APPROVE_PY, {"STAGE_DIR": stage_dir}),
    )
    print(f"      Registration summary:\n{reg_out.strip()}")

    published_report = []
    for ch in args.channels:
        print(f"[4/5] Preparing '{ch}' candidate on server and offline-signing locally on Mac...")
        cand_raw = run_ssh(
            args.target,
            args.port,
            args.ssh_key,
            remote_python_cmd(REMOTE_PREPARE_CANDIDATE_PY, {"PUB_CHANNEL": ch, "ADMIN_UID": str(admin["id"])}),
        )
        cand = json.loads(cand_raw)
        cat_apps = len(json.loads(cand["catalog_body"]).get("apps", []))
        print(
            f"      Candidate ready: channel={ch} serial={cand['serial']} pub_pk={cand['pub_pk']} "
            f"apps={cat_apps} index_bytes={len(cand['body'])} catalog_bytes={len(cand['catalog_body'])}"
        )
        assert cat_apps >= 43, f"Expected >= 43 apps in {ch} catalog (2 existing + 41 new), got {cat_apps}"
        signed = offline_sign_candidate(args.official_key, cand)
        signed["admin_uid"] = admin["id"]
        pub_out = run_ssh(
            args.target,
            args.port,
            args.ssh_key,
            remote_python_cmd(REMOTE_PUBLISH_SIGNED_PY, read_stdin=True),
            stdin_bytes=json.dumps(signed).encode("utf-8"),
        )
        print(f"      Published '{ch}': {pub_out.strip()}")
        published_report.append({
            "channel": ch,
            "serial": cand["serial"],
            "pub_pk": cand["pub_pk"],
            "apps": cat_apps,
            "index_bytes": len(cand["body"]),
            "catalog_bytes": len(cand["catalog_body"]),
        })

    print("[5/5] Cleaning staging dir and verifying published repos on server...")
    verify_py = (
        "import sys; sys.path.insert(0, '/opt/freemodos-store/current'); "
        "from pathlib import Path; from freemodos_store.pkgformat import fmpkg; "
        "keys = Path('/etc/freemodos-store/keys.txt').read_text(); "
        "trusted = fmpkg.parse_keys_full(keys); "
        f"channels = {args.channels!r}; "
        "\nfor ch in channels:\n"
        "    d = Path('/var/lib/freemodos-store/public') / ch\n"
        "    r = fmpkg.verify_repo(d, keys)\n"
        "    cs = fmpkg.verify_catalog_sig((d/'catalog.json').read_bytes(), (d/'catalog.sig').read_text(), trusted, expected_repo='official', expected_channel=ch, expected_serial=r[1])\n"
        "    print(f'VERIFY {ch} PASS: repo={r[0]} serial={r[1]} packages={r[2]} catalog_key={cs[\"key\"]}')\n"
    )
    run_ssh(args.target, args.port, args.ssh_key, f"rm -rf {stage_dir}")
    ver_out = run_ssh(args.target, args.port, args.ssh_key, remote_python_cmd(verify_py))
    print(ver_out.strip())
    print("\n=== DEPLOYMENT SUMMARY ===")
    print(json.dumps(published_report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
