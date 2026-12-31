#!/usr/bin/env python3
"""Build, validate, and hybrid-sign (Ed25519 + ML-DSA-65) a FreeModOS `.fmp` package.

Supports both:
  - Track A (Windows PE app): patches `shared/peldr-launcher/peldr-launcher.elf` with
    `exe=/home/apps/<id>/app/<target_exe>` and packs the sanitized lowercase `app/` tree.
  - Track B/C (Native Rust uitk ELF): packs the compiled `x86_64-unknown-none` ELF as
    `bin/<id>.elf` plus optional assets/docs.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
sys.path.insert(0, str(SDK / "tools"))

import fmpkg  # noqa: E402
from user_build import validate_elfs  # noqa: E402

SLOT_MAGIC = b"FMPLCFG0"
SLOT_LEN = 512
KEYS_DIR = ROOT / "keys"
LAUNCHER_TEMPLATE = ROOT / "shared/peldr-launcher/peldr-launcher.elf"


def ensure_keys() -> tuple[Path, Path]:
    """Generate local staging hybrid Ed25519 + ML-DSA-65 dev & repo keys if absent."""
    KEYS_DIR.mkdir(parents=True, exist_ok=True)
    dev_key = KEYS_DIR / "dev.key"
    repo_key = KEYS_DIR / "staging_repo.key"
    if not dev_key.exists():
        ed_seed = os.urandom(32)
        pq_seed = os.urandom(32)
        dev_key.write_text(f"{fmpkg.HYBRID_KEY_PREFIX} {ed_seed.hex()} {pq_seed.hex()}\n", encoding="utf-8")
        os.chmod(dev_key, 0o600)
        k = fmpkg.load_key_text(dev_key.read_text(encoding="utf-8"))
        ed_pub = fmpkg.public_bytes(k)
        pq_pub = fmpkg.pqc_public_bytes(k)
        kid = fmpkg.key_id(ed_pub, pq_pub)
        (KEYS_DIR / "dev.pub.json").write_text(
            json.dumps(
                {
                    "key_id": kid,
                    "ed25519_hex": ed_pub.hex(),
                    "mldsa65_b64u": fmpkg.b64u_encode(pq_pub),
                    "pubkey_line": f"{kid} {ed_pub.hex()} dev mldsa65:{fmpkg.b64u_encode(pq_pub)}",
                },
                indent=2,
            )
            + "\n",
            encoding="utf-8",
        )
    if not repo_key.exists():
        ed_seed = os.urandom(32)
        pq_seed = os.urandom(32)
        repo_key.write_text(f"{fmpkg.HYBRID_KEY_PREFIX} {ed_seed.hex()} {pq_seed.hex()}\n", encoding="utf-8")
        os.chmod(repo_key, 0o600)
        k = fmpkg.load_key_text(repo_key.read_text(encoding="utf-8"))
        ed_pub = fmpkg.public_bytes(k)
        pq_pub = fmpkg.pqc_public_bytes(k)
        kid = fmpkg.key_id(ed_pub, pq_pub)
        (KEYS_DIR / "staging_repo.pub").write_text(
            f"{kid} {ed_pub.hex()} official mldsa65:{fmpkg.b64u_encode(pq_pub)}\n",
            encoding="utf-8",
        )
    return dev_key, repo_key


def load_manifest_entry(app_id: str) -> dict:
    data = json.loads((ROOT / "apps_manifest.json").read_text(encoding="utf-8"))
    for app in data["apps"]:
        if app["id"] == app_id:
            return app
    raise SystemExit(f"Unknown app id in apps_manifest.json: {app_id}")


def stamp_peldr_launcher(app_id: str, target_exe_rel: str, default_args: str = "", cwd_rel: str = "app") -> bytes:
    if not LAUNCHER_TEMPLATE.is_file():
        raise SystemExit(f"Missing prebuilt launcher template: {LAUNCHER_TEMPLATE}")
    raw = bytearray(LAUNCHER_TEMPLATE.read_bytes())
    idx = raw.find(SLOT_MAGIC)
    if idx < 0:
        raise SystemExit(f"Could not locate {SLOT_MAGIC!r} in {LAUNCHER_TEMPLATE}")
    if raw.find(SLOT_MAGIC, idx + 1) >= 0:
        raise SystemExit(f"Multiple {SLOT_MAGIC!r} markers found in {LAUNCHER_TEMPLATE}")

    exe_path = f"/home/apps/{app_id}/{target_exe_rel.lstrip('/')}"
    cwd_path = f"/home/apps/{app_id}/{cwd_rel.strip('/')}" if cwd_rel else "/home"
    payload = f"FMPLCFG1\nexe={exe_path}\ncwd={cwd_path}\n"
    if default_args:
        payload += f"args={default_args}\n"
    encoded = payload.encode("utf-8")
    if len(encoded) >= SLOT_LEN:
        raise SystemExit(f"Launcher config exceeds {SLOT_LEN - 1} bytes: {len(encoded)}")
    slot = encoded + b"\0" * (SLOT_LEN - len(encoded))
    raw[idx : idx + SLOT_LEN] = slot
    return bytes(raw)


def sanitize_rel_component(comp: str) -> str:
    """Convert a filename/dir component to fmpkg COMP_RE ([a-z0-9_-][a-z0-9._-]*), no trailing dot."""
    s = comp.lower().replace(" ", "_").replace("+", "p")
    s = re.sub(r"[^a-z0-9._-]", "_", s)
    s = s.rstrip(".")
    if not s or not re.match(r"^[a-z0-9_-]", s):
        s = "f_" + s.lstrip(".")
    return s


def collect_dir_files(src_dir: Path, prefix: str, *, sanitize: bool = False) -> list[tuple[str, bytes]]:
    files: list[tuple[str, bytes]] = []
    seen_lower: set[str] = set()
    for p in sorted(src_dir.rglob("*")):
        if not p.is_file():
            continue
        rel = p.relative_to(src_dir)
        parts = [sanitize_rel_component(c) if sanitize else c for c in rel.parts]
        pkg_path = "/".join([prefix.strip("/")] + parts) if prefix.strip("/") else "/".join(parts)
        if not fmpkg.valid_path(pkg_path):
            raise ValueError(
                f"Invalid fmpkg path {pkg_path!r} (from {rel}): must match COMP_RE, <=128 chars, <=4 segments, no trailing dot"
            )
        low = pkg_path.lower()
        if low in seen_lower:
            raise ValueError(f"Duplicate case-insensitive path {pkg_path!r} (from {rel})")
        seen_lower.add(low)
        files.append((pkg_path, p.read_bytes()))
    return files


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--init-keys", action="store_true", help="Generate staging keys and exit")
    ap.add_argument("--id", help="App ID from apps_manifest.json")
    ap.add_argument("--version", default="1.0.0", help="Numeric package version (e.g. 24.9.0 or 0.1.0)")
    ap.add_argument("--elf", type=Path, help="Track B/C native ELF binary path")
    ap.add_argument("--payload-dir", type=Path, help="Track A payload directory (packed under app/)")
    ap.add_argument("--target-exe", help="Track A relative path inside payload-dir (e.g. 7zfm.exe)")
    ap.add_argument("--default-args", default="", help="Optional default CLI args for Track A launcher")
    ap.add_argument("--sanitize-names", action="store_true", help="Lowercase/sanitize payload filenames to fmpkg COMP_RE")
    ap.add_argument("--extra-file", action="append", default=[], metavar="PKGPATH=SRC", help="Extra file to include")
    ap.add_argument("--notes", default="Initial FreeModOS App Store release", help="Release notes")
    ap.add_argument("--out-dir", type=Path, help="Output directory (default: dist/<id>)")
    args = ap.parse_args()

    dev_key_path, _ = ensure_keys()
    if args.init_keys:
        print(f"Keys ready in {KEYS_DIR}")
        return 0

    if not args.id:
        ap.error("--id is required unless --init-keys is used")

    app = load_manifest_entry(args.id)
    out_dir = (args.out_dir or (ROOT / "dist" / args.id)).resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    entry_path = f"bin/{args.id}.elf"
    pkg_files: list[tuple[str, bytes]] = []

    if args.payload_dir is not None:
        payload_files = collect_dir_files(args.payload_dir, "app", sanitize=args.sanitize_names)
        if args.elf is not None:
            if not args.elf.is_file():
                raise SystemExit(f"ELF binary not found: {args.elf}")
            validate_elfs(SDK, [args.elf])
            launcher_bytes = args.elf.read_bytes()
        else:
            if not args.target_exe:
                ap.error("--target-exe (or --elf) is required with --payload-dir")
            norm_target = "/".join(
                sanitize_rel_component(c) if args.sanitize_names else c
                for c in Path(args.target_exe).parts
            )
            target_pkg_path = f"app/{norm_target}"
            if not any(p == target_pkg_path for p, _ in payload_files):
                sample = [p for p, _ in payload_files[:15]]
                raise SystemExit(f"target_exe {target_pkg_path!r} not found in payload files (sample: {sample})")
            launcher_bytes = stamp_peldr_launcher(args.id, target_pkg_path, default_args=args.default_args)
            tmp_elf = out_dir / f".{args.id}.elf.check"
            tmp_elf.write_bytes(launcher_bytes)
            try:
                validate_elfs(SDK, [tmp_elf])
            finally:
                tmp_elf.unlink(missing_ok=True)
        pkg_files.append((entry_path, launcher_bytes))
        pkg_files.extend(payload_files)
    elif args.elf is not None:
        if not args.elf.is_file():
            raise SystemExit(f"ELF binary not found: {args.elf}")
        validate_elfs(SDK, [args.elf])
        pkg_files.append((entry_path, args.elf.read_bytes()))
    else:
        ap.error("Provide either --elf (Track B/C) or --payload-dir + --target-exe (Track A)")

    for spec in args.extra_file:
        dst, sep, src = spec.partition("=")
        if not sep:
            raise SystemExit(f"Expected PKGPATH=SRC for --extra-file, got {spec!r}")
        pkg_files.append((dst, Path(src).read_bytes()))

    # Auto-bundle Semantic v3 declarative command schema (`semantic.schema.json`) into `/home/apps/<id>/semantic.schema.json`
    if not any(p == "semantic.schema.json" for p, _ in pkg_files):
        schema_src = ROOT / "crates" / app["id"] / "semantic.schema.json"
        if not schema_src.is_file() and app["id"].startswith("up-"):
            schema_src = ROOT / "crates" / "upget" / "semantic.schema.json"
        if schema_src.is_file():
            raw_schema = schema_src.read_bytes()
            json.loads(raw_schema.decode("utf-8"))  # validate JSON strictly
            pkg_files.append(("semantic.schema.json", raw_schema))

    if len(pkg_files) > fmpkg.MAX_FILES:
        raise SystemExit(f"Package has {len(pkg_files)} files, exceeding fmpkg limit {fmpkg.MAX_FILES}")

    manifest_lines = [
        f"id {app['id']}",
        f"version {args.version}",
        f"name {app['name']}",
        f"summary {app['summary']}",
        "kind app",
        "abi 1",
        f"entry {entry_path}",
    ]
    if app.get("caps"):
        manifest_lines.append(f"caps {', '.join(app['caps'])}")
    manifest_text = "\n".join(manifest_lines) + "\n"

    blob = fmpkg.build_package(manifest_text, pkg_files)
    parsed_manifest, parsed_names = fmpkg.read_package(blob)
    assert parsed_manifest["id"] == app["id"]

    dev_key = fmpkg.load_key_text(dev_key_path.read_text(encoding="utf-8"))
    ed_sig = fmpkg.sign_package(dev_key, blob)
    pq_sig = fmpkg.sign_package_pqc(dev_key, blob)
    ed_pub = fmpkg.public_bytes(dev_key)
    pq_pub = fmpkg.pqc_public_bytes(dev_key)
    assert fmpkg.verify_package_sig(ed_pub, blob, ed_sig, pqc_public=pq_pub, pqc_sig=pq_sig)

    fmp_name = f"{app['id']}-{args.version}.fmp"
    # Remove any older .fmp version in out_dir so dist/<id> stays clean
    for old in out_dir.glob(f"{app['id']}-*.fmp"):
        if old.name != fmp_name:
            old.unlink()
    fmp_path = out_dir / fmp_name
    fmp_path.write_bytes(blob)

    # Ensure icon exists
    icon_path = out_dir / "icon.png"
    if not icon_path.is_file():
        import icon_gen
        icon_gen.generate_one(app, icon_path)

    sha256_hex = hashlib.sha256(blob).hexdigest()
    sig_pqc_b64 = fmpkg.b64u_encode(pq_sig) if pq_sig is not None else ""
    meta = {
        "id": app["id"],
        "track": app["track"],
        "version": args.version,
        "name": app["name"],
        "summary": app["summary"],
        "description": app["description"],
        "category": app["category"],
        "caps": app.get("caps", []),
        "homepage": app["homepage"],
        "license": app["license"],
        "notes": args.notes,
        "filename": fmp_name,
        "fmp_path": str(fmp_path),
        "icon_path": str(icon_path),
        "size": len(blob),
        "file_count": len(parsed_names),
        "sha256": sha256_hex,
        "dev_key_id": fmpkg.key_id(ed_pub, pq_pub),
        "dev_sig_ed25519": ed_sig.hex(),
        "dev_sig_mldsa65": sig_pqc_b64,
        "entry": entry_path,
        "target_exe": args.target_exe or "",
        "files_sample": parsed_names[:20],
    }
    (out_dir / "package.json").write_text(json.dumps(meta, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    (out_dir / "dev.sig").write_text(f"sig {ed_sig.hex()}\nsig-pqc {sig_pqc_b64}\n", encoding="utf-8")
    print(
        f"build_fmp: PASS {fmp_name} ({len(blob) / 1024:.1f} KiB, {len(parsed_names)} files, "
        f"sha256={sha256_hex[:12]}..., hybrid-signed kid={meta['dev_key_id']})"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
