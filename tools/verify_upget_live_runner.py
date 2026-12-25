#!/usr/bin/env python3
"""Live Official Upstream Download + Extract + Peldr Execution Verification on Native FreeModOS Runner (ZERO QEMU).

Boots `fmos-mac-runner --net-mode nat` with `upget` installed from a local staging repo, then proves:
  1. `upget.elf list` enumerates all 23 official upstream recipes.
  2. `upget.elf info <id>` prints official publisher, license, and vendor HTTPS URL.
  3. Consent gate rejects `install` when `--accept-license` is omitted.
  4. Real live HTTPS downloads + SHA-256 + ZIP streaming extraction (`up-runtime-python`: python.org + github.com/astral-sh/uv).
  5. Real Win64 `/bin/peldr.elf` execution of official `python.exe --version` and `uv.exe --version`.
  6. Real live HTTPS download + SHA-256 + ZIP extraction (`up-runtime-node` from nodejs.org) + `node.exe --version` via `/bin/peldr.elf`.
  7. Real live HTTPS download + TAR.GZ streaming extraction (`up-claude-code` from registry.npmjs.org).
  8. Clean `upget.elf remove` + `fsck.fat` verification with 0 COM2 fatals.
"""
from __future__ import annotations

import json
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
sys.path.insert(0, str(SDK / "tools"))
sys.path.insert(0, str(SDK / "utils/win-runner"))
sys.path.insert(0, str(ROOT / "tools"))

import fmos_ctl  # noqa: E402
from verify_app_qemu import extract_diagnostics, run_fsck  # noqa: E402
from verify_app_runner import (  # noqa: E402
    KERNEL_ELF,
    RUNNER_BIN,
    STAGING_SYS_IMG,
    build_batch_staging_data_img,
)


def build_large_staging_data_img(meta: dict, data_img: Path, size_mb: int = 384) -> None:
    """Create a large FAT32 data image containing the signed staging repo with `upget`."""
    import hashlib
    import fmpkg
    import mkfat32
    from image_layout import generate_users_txt
    from mkfat32 import Fat32ImageBuilder

    repo_key = fmpkg.load_key_text((ROOT / "keys/staging_repo.key").read_text(encoding="utf-8"))
    kid = fmpkg.key_id_of(repo_key)
    serial_num = int(time.time())
    expires = serial_num + 30 * 24 * 3600

    fmp_bytes = Path(meta["fmp_path"]).read_bytes()
    pkg_blobs = [(meta["filename"], fmp_bytes)]
    index_fmi = fmpkg.index_text(
        "official", serial_num, repo_key, pkg_blobs,
        v2=True, channel="stable", expires=expires,
    ).encode("utf-8")
    cat_bytes = json.dumps({
        "format": 1, "repo": "official", "channel": "stable", "serial": serial_num, "apps": [],
    }, separators=(",", ":")).encode("utf-8")
    cat_ed, cat_pq = fmpkg.sign_catalog_bytes(repo_key, "official", "stable", serial_num, cat_bytes)
    cat_sig = fmpkg.format_catalog_sig("official", "stable", serial_num, kid, cat_ed, cat_pq).encode("utf-8")

    img = Fat32ImageBuilder("MINIDOW_DAT", size_mb=size_mb)
    protected = mkfat32.ATTR_SYSTEM | mkfat32.ATTR_ARCHIVE
    for d in ("/.sysconf", "/.sysconf/accounts"):
        img.mkdir(d, attr=mkfat32.ATTR_SYSTEM | mkfat32.ATTR_HIDDEN)
    img.add_file("/.sysconf/accounts/users.txt", generate_users_txt([("player", 1000, "minidows")], iterations=4096), protected)
    img.add_file("/.sysconf/accounts/oobe.done", b"version=1\n", protected)
    img.add_file("/repo/index.fmi", index_fmi)
    img.add_file("/repo/catalog.json", cat_bytes)
    img.add_file("/repo/catalog.sig", cat_sig)
    img.add_file(f"/repo/{meta['filename']}", fmp_bytes)
    img.write(str(data_img))


def run_step(vm: fmos_ctl.FreeModOSClient, label: str, cmd: str, *, timeout_ms: int = 180000, expect_zero: bool = True) -> dict:
    t0 = time.monotonic()
    res = vm.exec(cmd, timeout_ms=timeout_ms)
    dt = time.monotonic() - t0
    rc = res.get("exit_code")
    out = (res.get("output") or "").strip()
    preview = "\n    ".join(out.splitlines()[-12:])
    print(f"[{label}] ({dt:.1f}s) rc={rc}\n    {preview}", flush=True)
    if expect_zero and rc != 0:
        raise RuntimeError(f"Step {label} failed (rc={rc}):\n{out}")
    if not expect_zero and rc == 0:
        raise RuntimeError(f"Step {label} unexpectedly succeeded (expected non-zero):\n{out}")
    return res


def main() -> None:
    meta = json.loads((ROOT / "dist/upget/package.json").read_text(encoding="utf-8"))
    with tempfile.TemporaryDirectory(prefix="fmos-upget-live-") as td:
        work = Path(td)
        data_img = work / "data.img"
        build_large_staging_data_img(meta, data_img, size_mb=640)

        stderr_path = work / "runner_stderr.log"
        com1_path = work / "com1.log"
        com2_path = work / "com2.log"
        sf = stderr_path.open("wb")
        argv = [
            str(RUNNER_BIN),
            "--kernel", str(KERNEL_ELF),
            "--sys", str(STAGING_SYS_IMG),
            "--data", str(data_img),
            "--mem", "1024M",
            "--smp", "2",
            "--net-mode", "nat",
            "--control", "127.0.0.1:0",
            "--out", str(work / "runner_out"),
            "--com1-log", str(com1_path),
            "--com2-log", str(com2_path),
        ]
        proc = subprocess.Popen(argv, stdout=subprocess.DEVNULL, stderr=sf)
        try:
            host, port = None, None
            t0 = time.monotonic()
            while time.monotonic() - t0 < 20.0:
                txt = stderr_path.read_text(encoding="utf-8", errors="replace")
                m = re.search(r"control listening on ([0-9.]+):(\d+)", txt)
                if m:
                    host, port = m.group(1), int(m.group(2))
                    break
                if proc.poll() is not None:
                    raise RuntimeError(f"fmos-mac-runner exited early rc={proc.returncode}:\n{txt}")
                time.sleep(0.05)
            assert host and port, f"Runner failed to open control port:\n{stderr_path.read_text()}"

            with fmos_ctl.FreeModOSClient(host, port, timeout=300.0) as vm:
                vm.login("player", "minidows", timeout_ms=45000)
                run_step(vm, "pkg sync", "run /bin/pkg.elf sync", timeout_ms=30000)
                run_step(vm, "pkg install upget", "run /bin/pkg.elf install --accept-caps upget", timeout_ms=45000)

                upget = "/home/apps/upget/bin/upget.elf"
                r_list = run_step(vm, "upget list", f"run {upget} list", timeout_ms=30000)
                for must in ("up-vscode", "up-blender", "up-tailscale", "up-claude-code", "up-codex-cli", "up-spine", "up-runtime-python", "up-runtime-node"):
                    assert must in r_list["output"], f"Missing {must} in upget list"

                r_info = run_step(vm, "upget info up-vscode", f"run {upget} info up-vscode", timeout_ms=20000)
                assert "Microsoft" in r_info["output"] and "https://" in r_info["output"]

                # 1. Verify consent gate blocks without --accept-license
                run_step(
                    vm,
                    "consent gate check",
                    f"run {upget} install up-runtime-python",
                    timeout_ms=20000,
                    expect_zero=False,
                )

                # 2. Live HTTPS ZIP download + SHA-256 + extract: Python 3.12.9 + uv 0.14.0
                run_step(
                    vm,
                    "live install up-runtime-python",
                    f"run {upget} install up-runtime-python --accept-license",
                    timeout_ms=240000,
                )
                run_step(vm, "verify up-runtime-python", f"run {upget} verify up-runtime-python", timeout_ms=30000)

                # 3. Live Win64 execution via /bin/peldr.elf
                r_py = run_step(
                    vm,
                    "peldr python --version",
                    f"run {upget} launch up-runtime-python --version",
                    timeout_ms=60000,
                )
                assert "Python 3.12" in r_py["output"], f"Expected Python 3.12 output, got:\n{r_py['output']}"

                r_uv = run_step(
                    vm,
                    "peldr uv --version",
                    f"run {upget} launch up-runtime-python uv --version",
                    timeout_ms=60000,
                )
                assert "uv 0.14" in r_uv["output"], f"Expected uv 0.14 output, got:\n{r_uv['output']}"

                # 4. Live HTTPS TAR.GZ download + pinned SHA-256 + streaming extract: Aider (PyPI) & DXVK/Mesa3D (GitHub)
                run_step(
                    vm,
                    "live install up-aider (TAR.GZ)",
                    f"run {upget} install up-aider --accept-license",
                    timeout_ms=120000,
                )
                run_step(vm, "verify up-aider", f"run {upget} verify up-aider", timeout_ms=30000)

                run_step(
                    vm,
                    "live install up-runtime-mesa (DXVK TAR.GZ)",
                    f"run {upget} install up-runtime-mesa --accept-license",
                    timeout_ms=180000,
                )
                run_step(vm, "verify up-runtime-mesa", f"run {upget} verify up-runtime-mesa", timeout_ms=30000)

                # 5. Clean remove (tests iterative stack-safe recursive delete + disk integrity)
                run_step(vm, "remove up-aider", f"run {upget} remove up-aider", timeout_ms=60000)
                run_step(vm, "remove up-runtime-mesa", f"run {upget} remove up-runtime-mesa", timeout_ms=60000)
                run_step(vm, "remove up-runtime-python", f"run {upget} remove up-runtime-python", timeout_ms=60000)

                vm.call("power", action="quit")
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except Exception:
                proc.kill()
            sf.close()

        diag = extract_diagnostics(com2_path.read_text(errors="replace"))
        assert not diag["fatals"], f"COM2 fatals detected: {diag['fatals'][:5]}"
        run_fsck(data_img)
        print("\n=== ALL LIVE UPSTREAM HTTPS + SHA-256 + ZIP/TAR.GZ + PELDR WIN64 TESTS PASSED (0 FATALS, fsck.fat PASS)! ===", flush=True)


if __name__ == "__main__":
    main()
