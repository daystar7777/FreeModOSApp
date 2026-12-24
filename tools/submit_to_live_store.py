#!/usr/bin/env python3
"""Submit verified `.fmp` packages + 64x64 icons + QEMU screenshots from `dist/` to a live
FreeModOS App Store portal (verified against `FreeModOSSevice` `9253d8e`, e.g.
https://store.freemodos.com) using YOUR real developer/admin account and local private signing key.

NEVER stores credentials, TOTP codes, or private keys. Supports `--channel beta` (recommended first!)
or `--channel stable`, interactive `/login/totp` for admin accounts, and `--dry-run`.
"""
from __future__ import annotations

import argparse
import getpass
import json
import os
import re
import sys
import urllib.parse
import urllib.request
from http.cookiejar import CookieJar
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
sys.path.insert(0, str(SDK / "tools"))

import fmpkg  # noqa: E402


def extract_csrf(html: str) -> str:
    for pat in (
        r'name=["\']csrf["\']\s+value=["\']([^"\']+)["\']',
        r'value=["\']([^"\']+)["\']\s+name=["\']csrf["\']',
    ):
        m = re.search(pat, html)
        if m:
            return m.group(1)
    return ""


def extract_flashes(html: str) -> list[str]:
    return [
        re.sub(r"<[^>]+>", "", m).strip()
        for m in re.findall(r'<div class="flash[^"]*"[^>]*>(.*?)</div>', html, re.S)
    ]


def post_multipart(opener, url: str, fields: dict[str, str], file_field: str, filename: str, blob: bytes, mime: str):
    boundary = f"----FreeModOSBoundary{os.urandom(8).hex()}"
    parts = []
    for k, v in fields.items():
        parts.append(
            f'--{boundary}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode("utf-8")
        )
    parts.append(
        f'--{boundary}\r\nContent-Disposition: form-data; name="{file_field}"; filename="{filename}"\r\n'
        f"Content-Type: {mime}\r\n\r\n".encode("utf-8")
        + blob
        + b"\r\n"
    )
    parts.append(f"--{boundary}--\r\n".encode("utf-8"))
    req = urllib.request.Request(
        url,
        data=b"".join(parts),
        headers={"Content-Type": f"multipart/form-data; boundary={boundary}"},
        method="POST",
    )
    return opener.open(req)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--store-url", default="https://store.freemodos.com", help="Live store base URL")
    ap.add_argument("--dev-key", required=True, type=Path, help="Path to your approved developer key file")
    ap.add_argument("--channel", default="beta", choices=("beta", "stable"), help="Target channel (default: beta)")
    ap.add_argument(
        "--mirror-release-base",
        default="https://github.com/daystar7777/FreeModOSApp/releases/download/v0.1.0",
        help="GitHub Release download base URL to set as mirror_url (pass '' to omit)",
    )
    ap.add_argument("--apps", nargs="*", help="Optional subset of app IDs (default: all verified apps)")
    ap.add_argument("--exclude-apps", nargs="*", default=[], help="Optional app IDs to exclude")
    ap.add_argument("--skip-media", action="store_true", help="Skip uploading icon and screenshots")
    ap.add_argument("--dry-run", action="store_true", help="Re-sign and print payloads without uploading")
    args = ap.parse_args()

    dev_key = fmpkg.load_key_text(args.dev_key.expanduser().read_text(encoding="utf-8"))
    ed_pub = fmpkg.public_bytes(dev_key)
    pq_pub = fmpkg.pqc_public_bytes(dev_key)
    kid = fmpkg.key_id(ed_pub, pq_pub)
    print(f"Using developer key_id={kid} ({'hybrid Ed25519+ML-DSA-65' if pq_pub else 'Ed25519'})")

    manifest = json.loads((ROOT / "apps_manifest.json").read_text(encoding="utf-8"))
    rel_idx_path = ROOT / "releases/v0.1.0.json"
    rel_idx = {}
    if rel_idx_path.is_file():
        for entry in json.loads(rel_idx_path.read_text(encoding="utf-8")).get("packages", []):
            rel_idx[entry["id"]] = entry
    excl = set(args.exclude_apps or [])
    selected = []
    for app in manifest["apps"]:
        aid = app["id"]
        if aid in excl:
            continue
        if args.apps and aid not in args.apps:
            continue
        pj = ROOT / "dist" / aid / "package.json"
        vr = ROOT / "dist" / aid / "verify_report.json"
        if pj.is_file():
            rep = json.loads(vr.read_text(encoding="utf-8")) if vr.is_file() else {}
            if not rep.get("passed"):
                print(f"  [SKIP] {aid}: not verified passing in QEMU")
                continue
            meta = json.loads(pj.read_text(encoding="utf-8"))
            meta["homepage"] = app.get("homepage", meta.get("homepage", ""))
            meta["icon_path"] = str(ROOT / "dist" / aid / "icon.png")
            selected.append(meta)
        elif aid in rel_idx and rel_idx[aid].get("verified_qemu"):
            r = rel_idx[aid]
            selected.append({
                **app,
                "version": r["version"],
                "filename": r["filename"],
                "sha256": r["sha256"],
                "size": r["size"],
                "notes": r.get("notes", "Initial verified release"),
                "icon_path": str(ROOT / "dist" / aid / "icon.png"),
            })

    mirror_base = (args.mirror_release_base or "").rstrip("/")

    def load_fmp_blob(meta: dict) -> bytes:
        local_p = ROOT / "dist" / meta["id"] / meta["filename"]
        if local_p.is_file():
            return local_p.read_bytes()
        if mirror_base:
            url = f"{mirror_base}/{meta['filename']}"
            return urllib.request.urlopen(url, timeout=120).read()
        raise SystemExit(f"Missing local package {local_p} and no --mirror-release-base provided")

    print(f"Prepared {len(selected)} verified packages for {args.store_url} (channel={args.channel}):")
    if mirror_base:
        print(f"Mirror release base: {mirror_base}")
    for meta in selected:
        blob = load_fmp_blob(meta)
        ed_sig = fmpkg.sign_package(dev_key, blob).hex()
        pq_sig_raw = fmpkg.sign_package_pqc(dev_key, blob)
        pq_sig = fmpkg.b64u_encode(pq_sig_raw) if pq_sig_raw else ""
        mirror_url = f"{mirror_base}/{meta['filename']}" if mirror_base else ""
        print(f"  - {meta['id']} {meta['version']} ({len(blob) / 1024:.1f} KiB) sig={ed_sig[:16]}... pqc={'yes' if pq_sig else 'no'} mirror={mirror_url}")

    if args.dry_run:
        print("Dry-run complete (no network requests sent).")
        return 0

    email = os.environ.get("STORE_EMAIL") or input("Store Account Email: ").strip()
    password = os.environ.get("STORE_PASSWORD") or getpass.getpass("Store Account Password: ")

    cj = CookieJar()
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(cj))
    base = args.store_url.rstrip("/")

    login_html = opener.open(f"{base}/login").read().decode("utf-8", "replace")
    csrf = extract_csrf(login_html)
    if not csrf:
        raise SystemExit(f"Could not extract CSRF token from {base}/login")
    body = urllib.parse.urlencode({"csrf": csrf, "email": email, "password": password}).encode("utf-8")
    resp = opener.open(urllib.request.Request(f"{base}/login", data=body, method="POST"))
    resp_html = resp.read().decode("utf-8", "replace")
    print(f"Login HTTP {resp.status} -> {resp.url}")

    if "/login/totp" in resp.url:
        totp_code = input("Admin TOTP 6-digit code: ").strip()
        csrf = extract_csrf(resp_html)
        tbody = urllib.parse.urlencode({"csrf": csrf, "code": totp_code}).encode("utf-8")
        tresp = opener.open(urllib.request.Request(f"{base}/login/totp", data=tbody, method="POST"))
        thtml = tresp.read().decode("utf-8", "replace")
        print(f"TOTP HTTP {tresp.status} -> {tresp.url}")
        if "/login" in tresp.url:
            raise SystemExit(f"TOTP verification failed: {extract_flashes(thtml)}")
    elif "/login" in resp.url:
        raise SystemExit(f"Login failed: {extract_flashes(resp_html)}")

    for meta in selected:
        aid = meta["id"]
        dash_html = opener.open(f"{base}/dev/").read().decode("utf-8", "replace")
        csrf = extract_csrf(dash_html)
        scope = "game" if meta["category"] == "games" else "common"
        create_data = urllib.parse.urlencode([
            ("csrf", csrf),
            ("app_id", aid),
            ("name", meta["name"]),
            ("summary", meta["summary"]),
            ("description", meta["description"]),
            ("category", meta["category"]),
            ("target_scope", scope),
            ("languages", "common"),
            ("languages", "en"),
            ("languages", "ko"),
            ("homepage", meta.get("homepage", "")),
        ]).encode("utf-8")
        c_html = opener.open(urllib.request.Request(f"{base}/dev/apps", data=create_data, method="POST")).read().decode("utf-8", "replace")
        c_flashes = extract_flashes(c_html)

        if not args.skip_media:
            icon_p = Path(meta["icon_path"])
            if icon_p.is_file():
                csrf = extract_csrf(opener.open(f"{base}/dev/").read().decode("utf-8", "replace"))
                post_multipart(
                    opener, f"{base}/dev/apps/{aid}/media",
                    {"csrf": csrf, "kind": "icon", "slot": "0"},
                    "image", f"{aid}-icon.png", icon_p.read_bytes(), "image/png",
                ).read()
            for slot_idx, sname in enumerate(("02_app_open.png", "03_app_interacted.png")):
                sp = ROOT / "dist" / aid / "screenshots" / sname
                if sp.is_file():
                    csrf = extract_csrf(opener.open(f"{base}/dev/").read().decode("utf-8", "replace"))
                    post_multipart(
                        opener, f"{base}/dev/apps/{aid}/media",
                        {"csrf": csrf, "kind": "screenshot", "slot": str(slot_idx)},
                        "image", sname, sp.read_bytes(), "image/png",
                    ).read()

        csrf = extract_csrf(opener.open(f"{base}/dev/").read().decode("utf-8", "replace"))
        blob = load_fmp_blob(meta)
        ed_sig = fmpkg.sign_package(dev_key, blob).hex()
        pq_sig_raw = fmpkg.sign_package_pqc(dev_key, blob)
        pq_sig = fmpkg.b64u_encode(pq_sig_raw) if pq_sig_raw else ""
        mirror_url = f"{mirror_base}/{meta['filename']}" if mirror_base else ""

        up_resp = post_multipart(
            opener,
            f"{base}/dev/apps/{aid}/versions",
            {
                "csrf": csrf,
                "channel": args.channel,
                "notes": meta.get("notes", "Initial release"),
                "sig": ed_sig,
                "sig_pqc": pq_sig,
                "mirror_url": mirror_url,
            },
            "package",
            meta["filename"],
            blob,
            "application/octet-stream",
        )
        u_flashes = extract_flashes(up_resp.read().decode("utf-8", "replace"))
        print(f"  [SUBMITTED] {aid} {meta['version']} ({args.channel}) -> HTTP {up_resp.status} | {u_flashes or c_flashes}")

    print("\nAll selected apps & media submitted!")
    print("Next manual admin steps (you perform with TOTP + offline official.key):")
    print("  1. Admin Login (+ TOTP) -> Approve pending apps & versions")
    print(f"  2. Admin -> Publish -> Prepare {args.channel} candidate -> Download index & catalog")
    print("  3. Offline PC: `fmpkg.py sign-index` & `fmpkg.py sign-catalog` -> Paste signatures -> Publish!")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
