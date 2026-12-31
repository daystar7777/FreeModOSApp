#!/usr/bin/env python3
"""Build, hybrid-sign, parallel-verify on native `fmos-mac-runner --require-v3`, and clean build caches for a Semantic v3 wave."""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PY = sys.executable


def bump_minor(v: str) -> str:
    parts = [int(x) for x in v.split(".")]
    while len(parts) < 3:
        parts.append(0)
    parts[1] += 1
    parts[2] = 0
    return f"{parts[0]}.{parts[1]}.{parts[2]}"


def find_prebuilt_elf(aid: str, search_dirs: list[Path]) -> Path | None:
    for d in search_dirs:
        cand = d / "x86_64-unknown-none" / "release" / aid
        if cand.is_file():
            return cand
    return None


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--prev-release", type=Path, required=True)
    ap.add_argument("--wave-tag", required=True, help="e.g. w1")
    ap.add_argument("--ids", nargs="+", required=True)
    ap.add_argument("--runners", type=int, default=3, help="Parallel fmos-mac-runner workers")
    ap.add_argument("--keep-build", action="store_true")
    args = ap.parse_args()

    rel = json.loads(args.prev_release.read_text(encoding="utf-8"))
    rel_ver = {p["id"]: p["version"] for p in rel["packages"]}

    env = os.environ.copy()
    env["PATH"] = f"/opt/homebrew/opt/rustup/bin:/opt/homebrew/bin:{env.get('PATH', '')}"
    shared_target = ROOT / "build" / f"cargo-{args.wave_tag}-pack"
    wave_glob_dirs = sorted((ROOT / "build").glob(f"cargo-{args.wave_tag}*"))

    # 1. Build missing release ELFs & pack hybrid-signed .fmp packages
    for aid in args.ids:
        elf = find_prebuilt_elf(aid, wave_glob_dirs)
        if elf is None:
            e2 = env.copy()
            e2["CARGO_TARGET_DIR"] = str(shared_target)
            print(f"[BUILD] {aid} ...", flush=True)
            subprocess.run(
                ["cargo", "build", "--release", "--target", "x86_64-unknown-none"],
                cwd=str(ROOT / "crates" / aid),
                env=e2,
                check=True,
            )
            elf = shared_target / "x86_64-unknown-none" / "release" / aid
        assert elf.is_file(), f"Missing ELF for {aid}: {elf}"

        if aid == "upget":
            # Build master upget + all 25 up-* recipe launchers from the same upgraded ELF!
            print("[PACK] upget + all 25 up-* recipe packages ...", flush=True)
            e2 = env.copy()
            e2["CARGO_TARGET_DIR"] = str(shared_target)
            subprocess.run(
                ["cargo", "test", "--quiet"],
                cwd=str(ROOT / "crates" / "upget"),
                env=e2,
                check=True,
            )
            subprocess.run(
                [
                    PY, str(ROOT / "tools/build_upget_recipes.py"),
                    "--skip-build", "--elf", str(elf), "--skip-metadata",
                ],
                env=env,
                check=True,
            )
        else:
            cur_ver = rel_ver.get(aid, "0.2.0")
            new_ver = bump_minor(cur_ver)
            subprocess.run(
                [
                    PY, str(ROOT / "tools/build_fmp.py"),
                    "--id", aid,
                    "--version", new_ver,
                    "--elf", str(elf),
                    "--notes", "Semantic Control v3 (전 기능 커맨드·컨트롤·스키마 노출) 및 OS 바운드 시멘틱 로그 통합",
                ],
                env=env,
                check=True,
            )

    # 2. Split IDs across N parallel native fmos-mac-runner --require-v3 sessions
    verify_ids = list(args.ids)
    if "upget" in verify_ids:
        # Also spot-verify 2 stamped up-* recipe packages live alongside upget!
        for extra in ("up-vscode", "up-claude-code"):
            if extra not in verify_ids:
                verify_ids.append(extra)

    n_runners = max(1, min(args.runners, len(verify_ids)))
    buckets: list[list[str]] = [[] for _ in range(n_runners)]
    for i, aid in enumerate(verify_ids):
        buckets[i % n_runners].append(aid)

    print(f"\n=== Launching {n_runners} parallel fmos-mac-runner --require-v3 sessions for {len(verify_ids)} apps ===", flush=True)

    def run_bucket(idx: int, ids: list[str]) -> tuple[int, list[str], str]:
        res = subprocess.run(
            [PY, str(ROOT / "tools/verify_app_runner.py"), "--require-v3", "--ids", *ids],
            env=env,
            capture_output=True,
            text=True,
        )
        out = res.stdout + ("\nSTDERR:\n" + res.stderr if res.stderr.strip() else "")
        if res.returncode != 0:
            raise RuntimeError(f"Runner bucket {idx} ({ids}) FAILED rc={res.returncode}:\n{out}")
        return idx, ids, out

    with ThreadPoolExecutor(max_workers=n_runners) as ex:
        futs = [ex.submit(run_bucket, i, b) for i, b in enumerate(buckets)]
        for fut in as_completed(futs):
            idx, ids, out = fut.result()
            print(f"\n--- Runner Bucket {idx} PASS ({len(ids)} apps) ---\n{out.strip()}", flush=True)

    # 3. Immediately purge wave cargo build targets + stray per-crate target dirs (disk conservation!)
    if not args.keep_build:
        for d in sorted((ROOT / "build").glob(f"cargo-{args.wave_tag}*")):
            shutil.rmtree(d, ignore_errors=True)
        for aid in args.ids:
            t = ROOT / "crates" / aid / "target"
            if t.exists():
                shutil.rmtree(t, ignore_errors=True)
        print(f"\n[CLEANUP] Purged build/cargo-{args.wave_tag}* and per-crate target/ dirs.", flush=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
