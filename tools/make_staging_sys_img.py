#!/usr/bin/env python3
"""Build a shared gui-test system image whose /etc/pkg/{repos,keys}.txt point to
`official /home/repo` with our local staging hybrid Ed25519+ML-DSA-65 public key.

Zero edits are made to `appstore-sdk`; this wrapper imports `mkdisk` and swaps only
`release_repo_config`.
"""
from __future__ import annotations

import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
sys.path.insert(0, str(SDK / "tools"))
sys.path.insert(0, str(ROOT / "tools"))

import build_fmp  # noqa: E402
import mkdisk  # noqa: E402


def main() -> int:
    build_fmp.ensure_keys()
    staging_pub = (ROOT / "keys/staging_repo.pub").read_bytes()
    out_img = ROOT / "build/sys-gui-store.img"
    out_img.parent.mkdir(parents=True, exist_ok=True)

    def staging_repo_config(profile, *, local_key=None, apps=None, url=None, keys=None, disabled=False, guest_tier=None):
        return [
            ("/etc/pkg/keys.txt", staging_pub),
            ("/etc/pkg/repos.txt", b"official /home/repo\n"),
        ]

    mkdisk.release_repo_config = staging_repo_config
    os.environ.setdefault("CARGO_TARGET_DIR", str(SDK / "build/cargo"))
    os.environ.setdefault("CARGO_BUILD_JOBS", "6")
    os.environ.setdefault("PYTHONDONTWRITEBYTECODE", "1")
    os.environ.pop("MINDOW_CHROMIUM_ZIP", None)
    os.environ.pop("FREEMODOS_MDOK_SETUP", None)

    sys.argv = [
        str(SDK / "tools/mkdisk.py"),
        "--profile",
        "gui-test",
        "--guest-tier",
        "slim",
        "--output",
        str(out_img),
    ]
    return mkdisk.main()


if __name__ == "__main__":
    raise SystemExit(main())
