#!/usr/bin/env python3
"""Live QEMU E2E verifier for a single FreeModOS App Store `.fmp` package.

Lifecycle verified in a fresh disposable FAT32 data.img (deleted right after):
  1. Build signed v2 `index.fmi` + `catalog.json` + `catalog.sig` + `<id>-<ver>.fmp`
     under `/repo/` on a disposable `data.img`.
  2. Boot `sys-gui-store.img` (read-only) in QEMU with COM1 + COM2 + QMP.
  3. Verify `pkg.elf repos` sees signed `official` repo (`packages == 1`).
  4. Verify `pkg.elf install --accept-caps <id>` succeeds and `pkg.elf list` shows `state == ok`.
  5. Open GUI Terminal, capture baseline screenshot, launch `/home/apps/<id>/bin/<id>.elf`.
  6. Poll QMP screenshots until real GUI window paints (non-trivial pixel diff outside Terminal
     prompt), capture `02_open.png`, send interactive click/keys, capture `03_interacted.png`.
  7. Assert ZERO fatal kernel/user/peldr errors in COM2 (and capture any loader diagnostics).
  8. Close the app, run `pkg.elf remove <id>`, assert clean removal + `fsck.fat -n` clean.
  9. Write `dist/<id>/verify_report.json` + screenshots, and immediately delete `data.img`.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
sys.path.insert(0, str(SDK / "tools"))
sys.path.insert(0, str(ROOT / "tools"))

import fmpkg  # noqa: E402
from guirun import build_qemu_argv, pick_free_port  # noqa: E402
from image_layout import generate_users_txt  # noqa: E402
import mkfat32  # noqa: E402
from mkfat32 import Fat32ImageBuilder  # noqa: E402
from ppm import read_ppm_bytes  # noqa: E402
from qmp import QmpClient  # noqa: E402
from verify_g5_e2e import (  # noqa: E402
    Com1Driver,
    Com2Tail,
    click_at,
    find_ovmf_pair,
    send_sas,
    tap_key,
    type_text,
)
from verify_native_apps import taskbar_visible  # noqa: E402

PROMPT = b"player:/home$ "
FATAL_PATTERNS = (
    "USER_FATAL",
    "kernel: PANIC",
    "kernel: FATAL",
    "kernel: DEADLOCK",
    "user panic",
)
# Taskbar quick-launch button for Terminal (row 1 = x=164, y=737 on 1024x768)
TERM_BTN = (164, 737)
# Taskbar End Active Task confirmation button
END_TASK_CONFIRM = (960, 743)


def write_png(path: Path, w: int, h: int, rgb: bytes) -> None:
    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    raw = bytearray()
    stride = w * 3
    for y in range(h):
        raw.append(0)
        raw.extend(rgb[y * stride : (y + 1) * stride])
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(bytes(raw), 6))
        + chunk(b"IEND", b"")
    )


def snap(cli: QmpClient, out: Path, name: str) -> tuple[int, int, bytes]:
    ppm = out / f"{name}.ppm"
    cli.screendump(ppm)
    w, h, rgb = read_ppm_bytes(ppm.read_bytes())
    write_png(out / f"{name}.png", w, h, rgb)
    ppm.unlink(missing_ok=True)
    return w, h, rgb


def diff_pixels(w: int, a: bytes, b: bytes, x0: int, y0: int, x1: int, y1: int, thresh: int = 20) -> int:
    changed = 0
    for y in range(y0, y1, 2):
        row = y * w * 3
        for x in range(x0, x1, 2):
            i = row + x * 3
            if abs(a[i] - b[i]) + abs(a[i + 1] - b[i + 1]) + abs(a[i + 2] - b[i + 2]) >= thresh:
                changed += 1
    return changed


def color_diversity(w: int, rgb: bytes, x0: int, y0: int, x1: int, y1: int) -> int:
    """Count distinct quantized RGB buckets in the region to confirm rich non-blank paint."""
    buckets = set()
    for y in range(y0, y1, 4):
        row = y * w * 3
        for x in range(x0, x1, 4):
            i = row + x * 3
            buckets.add((rgb[i] >> 4, rgb[i + 1] >> 4, rgb[i + 2] >> 4))
    return len(buckets)


def serial_run(serial: Com1Driver, pos: int, cmd: str, timeout_s: float = 90.0) -> tuple[str, int, dict | None, int | None]:
    serial.send_line(cmd)
    end = serial.wait_text(PROMPT, pos, timeout_s=timeout_s)
    text = serial.get_bytes()[pos : end - len(PROMPT)].decode("utf-8", errors="replace")
    found = re.search(r"^\{.*\}\s*$", text, re.M)
    status = re.search(r"exit=(-?\d+)", text)
    return text, end, (json.loads(found.group(0)) if found else None), (int(status.group(1)) if status else None)


def build_single_app_data_img(meta: dict, data_img: Path) -> None:
    fmp_path = Path(meta["fmp_path"])
    fmp_bytes = fmp_path.read_bytes()
    repo_key = fmpkg.load_key_text((ROOT / "keys/staging_repo.key").read_text(encoding="utf-8"))
    kid = fmpkg.key_id_of(repo_key)
    serial_num = int(time.time())
    expires = serial_num + 30 * 24 * 3600

    index_fmi = fmpkg.index_text(
        "official",
        serial_num,
        repo_key,
        [(meta["filename"], fmp_bytes)],
        v2=True,
        channel="stable",
        expires=expires,
    ).encode("utf-8")

    icon_path = Path(meta["icon_path"])
    icon_bytes = icon_path.read_bytes() if icon_path.is_file() else b""
    icon_obj = None
    if icon_bytes:
        icon_obj = {
            "file": f"media/{meta['id']}.png",
            "sha256": hashlib.sha256(icon_bytes).hexdigest(),
            "size": len(icon_bytes),
            "width": 64,
            "height": 64,
        }

    catalog = {
        "format": 1,
        "repo": "official",
        "channel": "stable",
        "serial": serial_num,
        "apps": [
            {
                "app_id": meta["id"],
                "name": meta["name"],
                "summary": meta["summary"],
                "description": meta["description"],
                "category": meta["category"],
                "target_scope": "game" if meta["category"] == "games" else "common",
                "languages": ["common"],
                "featured": False,
                "downloads": 0,
                "translations": {},
                "patches": [],
                "history": [
                    {
                        "version": meta["version"],
                        "channel": "stable",
                        "size": len(fmp_bytes),
                        "status": "approved",
                        "notes": meta.get("notes", ""),
                        "published_at": "",
                    }
                ],
                "homepage": meta.get("homepage", ""),
                "developer": "freemodos-community",
                "dev_pqc": True,
                "rating_avg": None,
                "rating_count": 0,
                "icon": icon_obj,
                "screenshots": [],
                "version": meta["version"],
                "channel": "stable",
                "kind": "app",
                "arch": "x64",
                "os_abi": "1",
                "depends": [],
                "size": len(fmp_bytes),
                "sha256": meta["sha256"],
                "filename": meta["filename"],
                "download_url": f"/home/repo/{meta['filename']}",
                "mirror_url": "",
                "caps": meta.get("caps", []),
                "caps_added": [],
                "notes": meta.get("notes", ""),
                "dev_key_id": meta["dev_key_id"],
                "dev_sig_pqc": True,
            }
        ],
    }
    cat_bytes = json.dumps(catalog, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    cat_ed, cat_pq = fmpkg.sign_catalog_bytes(repo_key, "official", "stable", serial_num, cat_bytes)
    cat_sig = fmpkg.format_catalog_sig("official", "stable", serial_num, kid, cat_ed, cat_pq).encode("utf-8")

    # mkfat32 uses 1 sector/cluster at exactly 64 MiB and 4+ sectors/cluster above 64 MiB (min ~132 MiB).
    pkg_mb = (len(fmp_bytes) + (1 << 20) - 1) >> 20
    size_mb = 64 if pkg_mb <= 10 else max(160, min(512, pkg_mb * 4 + 64))

    img = Fat32ImageBuilder("MINIDOW_DAT", size_mb=size_mb)
    # Provision local `player` account (uid 1000) & mark OOBE complete so VM boots straight to greeter.
    protected = mkfat32.ATTR_SYSTEM | mkfat32.ATTR_ARCHIVE
    for d in ("/.sysconf", "/.sysconf/accounts"):
        img.mkdir(d, attr=mkfat32.ATTR_SYSTEM | mkfat32.ATTR_HIDDEN)
    users_txt = generate_users_txt([("player", 1000, "minidows")], iterations=4096)
    img.add_file("/.sysconf/accounts/users.txt", users_txt, protected)
    img.add_file("/.sysconf/accounts/oobe.done", b"version=1\n", protected)
    img.add_file("/repo/index.fmi", index_fmi)
    img.add_file(f"/repo/{meta['filename']}", fmp_bytes)
    img.add_file("/repo/catalog.json", cat_bytes)
    img.add_file("/repo/catalog.sig", cat_sig)
    if icon_bytes:
        img.add_file(f"/repo/media/{meta['id']}.png", icon_bytes)
    # Seed a couple of sample files in /home for file-handling apps (archiver, diff, renamer, reader, etc.)
    img.add_file("/sample.txt", b"Hello FreeModOS App Store!\nLine 2: verification sample.\n")
    img.add_file("/sample2.txt", b"Hello FreeModOS App Store!\nLine 2: modified sample for diff.\n")
    img.write(str(data_img))


def run_fsck(img: Path) -> None:
    fsck = shutil.which("fsck.fat") or "/opt/homebrew/opt/dosfstools/sbin/fsck.fat"
    subprocess.run([fsck, "-n", str(img)], check=True, capture_output=True, text=True)


def extract_diagnostics(com2_text: str) -> dict:
    fatals = []
    for pat in FATAL_PATTERNS:
        for ln in com2_text.splitlines():
            if pat in ln:
                fatals.append(ln.strip())
    peldr_issues = []
    term_lines = []
    for ln in com2_text.splitlines():
        if "GUI: term line=" in ln:
            term_lines.append(ln.split("text=", 1)[-1].strip())
        low = ln.lower()
        if any(k in low for k in ("missing symbol", "missing import", "unresolved", "import fail", "peldr:", "failed to load", "stub:", "unimplemented")):
            if "loaded" not in low and "entry" not in low and "BdsDxe:" not in ln:
                peldr_issues.append(ln.strip())
    return {
        "fatals": fatals[:20],
        "peldr_warnings": peldr_issues[:40],
        "term_lines": term_lines[-30:],
    }


def parse_json_from_serial(txt: str) -> dict | None:
    m = re.search(r"^\{.*\}\s*$", txt, re.M)
    if m:
        try:
            return json.loads(m.group(0))
        except Exception:
            pass
    m2 = re.search(r"\{.*\}", txt, re.S)
    if m2:
        try:
            return json.loads(m2.group(0))
        except Exception:
            pass
    return None


def pick_safe_semantic_target(children: list[dict], explicit_hint: str = "") -> tuple[dict | None, str]:
    """Choose a safe, non-destructive interactive semantic node and matching action."""
    dangerous = (
        "close", "exit", "quit", "delete", "remove", "clear", "reset",
        "shutdown", "restart", "format", "wipe", "cancel", "닫기", "종료", "삭제", "초기화",
    )
    interactive = [
        n for n in children
        if "int" in (n.get("s") or [])
        and "en" in (n.get("s") or [])
        and "vis" in (n.get("s") or [])
        and isinstance(n.get("b"), list) and len(n["b"]) == 4
        and n["b"][2] > 0 and n["b"][3] > 0
    ]
    if explicit_hint:
        low_h = explicit_hint.lower()
        for n in interactive:
            if low_h in (n.get("l") or "").lower() or low_h == str(n.get("id", "")).lower():
                r = n.get("r", "")
                act = "select" if r in ("tab", "list_item") else "toggle" if r == "checkbox" else "focus" if r in ("textbox", "document") else "invoke"
                return n, act

    safe = [
        n for n in interactive
        if not any(d in (n.get("l") or "").lower() for d in dangerous)
    ]
    pool = safe or interactive
    # Prefer actionable leaf controls (button, checkbox, leaf menu_item with '>', unselected tab, list_item, textbox)
    role_pref = [
        ("button", "invoke"),
        ("checkbox", "toggle"),
        ("tab", "select"),
        ("menu_item", "invoke"),
        ("list_item", "select"),
        ("textbox", "focus"),
        ("document", "focus"),
        ("panel", "focus"),
        ("list", "focus"),
    ]
    for role, act in role_pref:
        cands = [n for n in pool if n.get("r") == role and (n.get("l") or "").strip()]
        if role == "tab":
            unselected = [n for n in cands if "sel" not in (n.get("s") or [])]
            if unselected:
                return unselected[0], act
        if role == "menu_item":
            leaves = [n for n in cands if ">" in (n.get("l") or "")]
            if leaves:
                return leaves[0], act
        if cands:
            return cands[0], act
    if pool:
        r = pool[0].get("r", "")
        act = "select" if r in ("tab", "list_item") else "toggle" if r == "checkbox" else "focus" if r in ("textbox", "document") else "invoke"
        return pool[0], act
    return None, "invoke"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--app", required=True, help="App ID (must have dist/<id>/package.json)")
    ap.add_argument("--esp", type=Path, default=SDK / "build/esp")
    ap.add_argument("--sys-img", type=Path, default=ROOT / "build/sys-gui-store.img")
    ap.add_argument("--mem", default="1536M")
    ap.add_argument("--launch-wait", type=float, default=22.0, help="Max seconds to wait for app window paint")
    ap.add_argument("--interact-click", default="", help="Optional x,y override; defaults to safe semantic node center")
    ap.add_argument("--interact-keys", default="", help="Optional keys to type after click")
    ap.add_argument("--require-semantic", action=argparse.BooleanOptionalAction, default=True,
                    help="Enforce OS-native semantic tree + semantic action QA checks")
    ap.add_argument("--min-semantic-nodes", type=int, default=3,
                    help="Minimum semantic child nodes required per app window")
    ap.add_argument("--semantic-act-hint", default="", help="Optional label/id substring for ui-act target")
    ap.add_argument("--keep-tmp", action="store_true", help="Keep temporary workdir / data.img for debugging")
    args = ap.parse_args()

    dist_dir = ROOT / "dist" / args.app
    pkg_json = dist_dir / "package.json"
    if not pkg_json.is_file():
        print(f"error: missing {pkg_json} (run build_fmp.py first)", file=sys.stderr)
        return 2
    meta = json.loads(pkg_json.read_text(encoding="utf-8"))
    shots_dir = dist_dir / "screenshots"
    shots_dir.mkdir(parents=True, exist_ok=True)

    run_dir = Path(tempfile.mkdtemp(prefix=f"verify-{args.app}-", dir="/tmp")).resolve()
    data_img = run_dir / "data.img"
    esp_copy = run_dir / "esp"
    vars_fd = run_dir / "OVMF_VARS.fd"
    com2_path = run_dir / "com2.log"

    report = {
        "id": meta["id"],
        "track": meta["track"],
        "version": meta["version"],
        "passed": False,
        "steps": {},
        "error": "",
        "diagnostics": {},
        "screenshots": {},
        "duration_s": 0.0,
    }
    t0 = time.monotonic()

    try:
        build_single_app_data_img(meta, data_img)
        report["steps"]["data_img_mb"] = round(data_img.stat().st_size / (1 << 20), 1)

        fw, vars_src = find_ovmf_pair()
        shutil.copy2(vars_src, vars_fd)
        shutil.copytree(args.esp.resolve(), esp_copy)
        com2_path.write_bytes(b"")
        qmp_port = pick_free_port()

        argv = build_qemu_argv(
            "gui", args.mem, str(fw), vars_fd, esp_copy, args.sys_img.resolve(), data_img, com2_path, qmp_port
        )
        # Upgrade to q35 + SSE4.2 + 2 vCPUs (safe for 4 concurrent QEMU slots on 12-core host!)
        if "-nic" in argv:
            i = argv.index("-nic")
            del argv[i : i + 2]
        argv[argv.index("-machine") + 1] = "q35"
        argv[argv.index("-cpu") + 1] = (
            "qemu64,+smap,+smep,+sse3,+ssse3,+sse4.1,+sse4.2,+popcnt,+cx16,+aes,+pclmulqdq,+rdrand"
        )
        argv += [
            "-smp", "2",
            "-accel", "tcg,thread=multi,tb-size=256",
            "-netdev", "user,id=net0,restrict=on",
            "-device", "virtio-net-pci,netdev=net0,disable-legacy=on,addr=0x8",
        ]

        with (run_dir / "qemu.stderr").open("wb") as err_f:
            proc = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err_f)
            serial = Com1Driver(proc)
            cli = QmpClient("127.0.0.1", qmp_port, timeout_s=20.0)
            try:
                cli.connect(retry_timeout_s=30.0)
                events = Com2Tail(com2_path)
                pos = serial.wait_text(b"login: ", timeout_s=90.0)
                events.wait_for(r"GUI: credbuf greeter_pass", timeout_s=60.0)
                time.sleep(0.4)
                send_sas(cli)
                time.sleep(0.4)
                type_text(cli, "player\nminidows\n")
                events.wait_for(r"GUI: desktop ready user=player", timeout_s=60.0)
                time.sleep(0.8)
                report["steps"]["gui_boot"] = "ok"

                # Login COM1 shell for ground-truth pkg operations
                serial.send_line("player")
                pos = serial.wait_text(b"password: ", pos, timeout_s=30.0)
                serial.send_line("minidows")
                pos = serial.wait_text(PROMPT, pos, timeout_s=30.0)

                # Wait for pkgd to be ready and check signed repo
                repos_json = None
                for _ in range(25):
                    _, pos, repos_json, code = serial_run(serial, pos, "run /bin/pkg.elf repos", timeout_s=30.0)
                    if code == 0 and repos_json and repos_json.get("ok"):
                        break
                    time.sleep(0.5)
                assert repos_json and repos_json.get("ok"), f"pkg repos failed: {repos_json}"
                off = next((r for r in repos_json["repos"] if r["name"] == "official"), None)
                assert off and off.get("ok") and off.get("packages") == 1, f"official repo not ready: {repos_json}"
                report["steps"]["pkg_repo"] = "ok"

                # Install the signed .fmp package via pkgd!
                inst_txt, pos, inst_json, code = serial_run(
                    serial, pos, f"run /bin/pkg.elf install --accept-caps {meta['id']}", timeout_s=180.0
                )
                assert code == 0 and inst_json and inst_json.get("ok"), f"pkg install failed (code={code}): {inst_txt}"
                report["steps"]["pkg_install"] = "ok"

                # Confirm listed & ok
                _, pos, list_json, code = serial_run(serial, pos, "run /bin/pkg.elf list", timeout_s=30.0)
                installed = [a for a in (list_json or {}).get("apps", []) if a.get("id") == meta["id"]]
                assert len(installed) == 1 and installed[0].get("state") == "ok", f"pkg list mismatch: {list_json}"
                entry_abs = installed[0]["entry"]
                report["steps"]["pkg_list"] = entry_abs

                # Refresh catalog in pkgd too (proves catalog.json + catalog.sig PQC verification!)
                _, pos, cat_json, code = serial_run(serial, pos, "run /bin/pkg.elf catalog --refresh", timeout_s=30.0)
                assert code == 0 and cat_json and cat_json.get("ok"), f"pkg catalog failed: {cat_json}"
                report["steps"]["pkg_catalog"] = "ok"

                # Open GUI Terminal via taskbar quick-launch button
                w0, h0, rgb_desk = snap(cli, shots_dir, "00_desktop")
                click_at(cli, *TERM_BTN)
                term_deadline = time.monotonic() + 15.0
                while time.monotonic() < term_deadline:
                    w1, h1, rgb_term = snap(cli, shots_dir, "01_before_launch")
                    if diff_pixels(w1, rgb_desk, rgb_term, 40, 40, 980, 700) >= 1500:
                        break
                    time.sleep(0.5)
                else:
                    raise RuntimeError("GUI Terminal did not open")

                # Launch the installed app entry ELF inside GUI session!
                # Compare against `rgb_term` (captured BEFORE typing the command) so ultra-fast
                # Win32 apps that open in < 0.8s are NEVER missed! (1 typed line in Terminal
                # only changes ~120 sampled pixels, far below our 2500-pixel window threshold.)
                type_text(cli, f"run {entry_abs}\n")
                time.sleep(0.5)

                # Poll for GUI window painting!
                launch_deadline = time.monotonic() + args.launch_wait
                best_diff = 0
                best_div = 0
                rgb_open = rgb_term
                opened = False
                early_err = ""
                while time.monotonic() < launch_deadline:
                    time.sleep(1.0)
                    w_cur, h_cur, rgb_cur = snap(cli, shots_dir, "02_app_open")
                    d_cmd = diff_pixels(w_cur, rgb_term, rgb_cur, 20, 20, 1004, 710)
                    d_desk = diff_pixels(w_cur, rgb_desk, rgb_cur, 20, 20, 1004, 710)
                    div = color_diversity(w_cur, rgb_cur, 40, 40, 980, 700)
                    if d_cmd > best_diff:
                        best_diff = d_cmd
                        best_div = div
                        rgb_open = rgb_cur
                    # A genuine GUI window over Terminal changes > 2500 sampled pixels (10000+ actual px)
                    if d_cmd >= 2500 and d_desk >= 3500:
                        opened = True
                        # Give Qt/Win32 apps 1.5s more to finish painting widgets/icons
                        time.sleep(1.5)
                        w_cur, h_cur, rgb_open = snap(cli, shots_dir, "02_app_open")
                        best_diff = diff_pixels(w_cur, rgb_term, rgb_open, 20, 20, 1004, 710)
                        best_div = color_diversity(w_cur, rgb_open, 40, 40, 980, 700)
                        break
                    # Check COM2 for immediate peldr load failure or fatal exit so we don't wait 22s needlessly
                    com2_now = com2_path.read_text(errors="replace")
                    if "peldr: load failed:" in com2_now:
                        missing_lines = [
                            ln.split("text=", 1)[-1].strip()
                            for ln in com2_now.splitlines()
                            if "peldr:" in ln
                        ]
                        early_err = " | ".join(missing_lines[-6:])
                        break

                report["steps"]["launch_diff_px"] = best_diff
                report["steps"]["launch_color_buckets"] = best_div
                report["screenshots"]["open"] = str(shots_dir / "02_app_open.png")
                if not opened:
                    detail = f" ({early_err})" if early_err else f" (max_diff={best_diff} sampled px, color_buckets={best_div})"
                    raise RuntimeError(f"App window did not paint within {args.launch_wait:.0f}s{detail}")
                report["steps"]["gui_launch"] = "ok"

                # Live OS-Native Semantic Tree Audit (`fmos-bus ui-tree --force-full`)
                sem_txt, pos, sem_tree, sem_rc = serial_run(
                    serial, pos, "run /bin/fmos-bus.elf ui-tree --force-full", timeout_s=30.0
                )
                if sem_tree is None:
                    sem_tree = parse_json_from_serial(sem_txt)
                sem_summary = {
                    "ok": False,
                    "rev": 0,
                    "app_windows": [],
                    "child_count": 0,
                    "interactive_count": 0,
                    "labeled_interactive_count": 0,
                    "sources": [],
                    "roles": {},
                    "secret_leaks": 0,
                    "ui_act": None,
                    "window_color_buckets": 0,
                }
                chosen_node = None
                chosen_act = "invoke"
                if sem_tree and isinstance(sem_tree.get("nodes"), list):
                    nodes = sem_tree["nodes"]
                    sem_summary["rev"] = int(sem_tree.get("rev") or 0)
                    wins = [n for n in nodes if n.get("r") == "window"]
                    app_wins = [
                        w for w in wins
                        if (w.get("l") or "") not in ("Taskbar", "")
                        and "터미널" not in (w.get("l") or "")
                        and "Terminal" not in (w.get("l") or "")
                    ]
                    app_wids = {w.get("wid") for w in app_wins if w.get("wid") is not None}
                    sem_summary["app_windows"] = [
                        {"wid": w.get("wid"), "l": w.get("l"), "b": w.get("b"), "s": w.get("s")}
                        for w in app_wins
                    ]
                    children = [n for n in nodes if n.get("wid") in app_wids and n.get("r") != "window"]
                    sem_summary["child_count"] = len(children)
                    roles_map: dict[str, int] = {}
                    srcs = set()
                    inter_cnt = 0
                    labeled_inter = 0
                    leaks = 0
                    for ch in children:
                        r = ch.get("r", "unknown")
                        roles_map[r] = roles_map.get(r, 0) + 1
                        if ch.get("src"):
                            srcs.add(ch["src"])
                        st = ch.get("s") or []
                        b = ch.get("b") or [0, 0, 0, 0]
                        if "int" in st and len(b) == 4 and b[2] > 0 and b[3] > 0:
                            inter_cnt += 1
                            if (ch.get("l") or "").strip():
                                labeled_inter += 1
                        if (r == "password" or "sec" in st) and (ch.get("v") or ""):
                            leaks += 1
                    sem_summary["interactive_count"] = inter_cnt
                    sem_summary["labeled_interactive_count"] = labeled_inter
                    sem_summary["sources"] = sorted(srcs)
                    sem_summary["roles"] = roles_map
                    sem_summary["secret_leaks"] = leaks
                    # Measure interior color diversity inside primary app window bounding box
                    if app_wins:
                        pw = next((w for w in app_wins if "foc" in (w.get("s") or [])), app_wins[-1])
                        wb = pw.get("b") or [0, 0, 0, 0]
                        if len(wb) == 4 and wb[2] > 40 and wb[3] > 60:
                            x0 = max(0, min(w_cur - 1, int(wb[0]) + 8))
                            y0 = max(0, min(h_cur - 1, int(wb[1]) + 36))
                            x1 = max(x0 + 1, min(w_cur, int(wb[0]) + int(wb[2]) - 8))
                            y1 = max(y0 + 1, min(h_cur, int(wb[1]) + int(wb[3]) - 8))
                            sem_summary["window_color_buckets"] = color_diversity(w_cur, rgb_open, x0, y0, x1, y1)
                    # Save full semantic snapshot for QA inspection
                    (dist_dir / "semantic_tree.json").write_text(
                        json.dumps(
                            {
                                "summary": sem_summary,
                                "app_windows": app_wins,
                                "children": children,
                            },
                            indent=2,
                            ensure_ascii=False,
                        ) + "\n",
                        encoding="utf-8",
                    )
                    chosen_node, chosen_act = pick_safe_semantic_target(children, args.semantic_act_hint)
                    # Direct OS-Native Semantic Action test (`fmos-bus ui-act`)
                    if chosen_node is not None:
                        nid_parts = str(chosen_node.get("id", "")).split(":")
                        if len(nid_parts) == 3 and nid_parts[0] == "n":
                            t_wid = int(nid_parts[1])
                            t_nid = int(nid_parts[2])
                            act_cmd = f"run /bin/fmos-bus.elf ui-act --wid {t_wid} --node {t_nid} --action {chosen_act}"
                            act_txt, pos, act_json, act_rc = serial_run(serial, pos, act_cmd, timeout_s=20.0)
                            if act_json is None:
                                act_json = parse_json_from_serial(act_txt)
                            sem_summary["ui_act"] = {
                                "node_id": chosen_node.get("id"),
                                "label": chosen_node.get("l", ""),
                                "role": chosen_node.get("r", ""),
                                "src": chosen_node.get("src", ""),
                                "action": chosen_act,
                                "rc": act_rc,
                                "response": act_json,
                                "ok": bool(act_json and act_json.get("ok") is True),
                            }
                            time.sleep(0.5)
                    sem_summary["ok"] = (
                        sem_summary["child_count"] >= args.min_semantic_nodes
                        and sem_summary["interactive_count"] >= 1
                        and sem_summary["secret_leaks"] == 0
                    )
                    if meta.get("track") == "B":
                        sem_summary["ok"] = sem_summary["ok"] and bool(
                            sem_summary["ui_act"] and sem_summary["ui_act"].get("ok")
                        )
                report["semantic"] = sem_summary
                if args.require_semantic:
                    assert sem_summary["secret_leaks"] == 0, "Semantic tree leaked password/secret value!"
                    assert sem_summary["child_count"] >= args.min_semantic_nodes, (
                        f"Semantic tree too sparse: {sem_summary['child_count']} < {args.min_semantic_nodes} "
                        f"(windows={sem_summary['app_windows']})"
                    )
                    assert sem_summary["interactive_count"] >= 1, "Semantic tree has 0 interactive controls"
                    if meta.get("track") == "B":
                        assert sem_summary["ui_act"] and sem_summary["ui_act"].get("ok"), (
                            f"Direct OP_SEMANTIC_ACT failed on Track B app: {sem_summary['ui_act']}"
                        )
                report["steps"]["semantic_qa"] = "ok"

                # Interactive test (semantic node bounds center OR explicit coordinate override + optional keys)
                if args.interact_click:
                    ix, iy = (int(v) for v in args.interact_click.split(","))
                elif chosen_node is not None and isinstance(chosen_node.get("b"), list) and len(chosen_node["b"]) == 4:
                    bx, by, bw, bh = chosen_node["b"]
                    ix = max(20, min(1000, int(bx) + int(bw) // 2))
                    iy = max(20, min(700, int(by) + int(bh) // 2))
                else:
                    ix, iy = (512, 340)
                click_at(cli, ix, iy)
                time.sleep(0.7)
                if args.interact_keys:
                    # Only type characters guaranteed to exist in QMP keymap (`verify_g5_e2e.type_text`)
                    safe_keys = "".join(
                        ch for ch in args.interact_keys
                        if ch.isalnum() or ch in " \n.-/"
                    )[:48]
                    if safe_keys:
                        type_text(cli, safe_keys)
                        time.sleep(0.7)
                w_int, h_int, rgb_int = snap(cli, shots_dir, "03_app_interacted")
                int_diff = diff_pixels(w_int, rgb_open, rgb_int, 20, 20, 1004, 710)
                report["steps"]["interact_diff_px"] = int_diff
                report["screenshots"]["interacted"] = str(shots_dir / "03_app_interacted.png")

                # Verify app stayed alive (still substantially different from desktop + clean COM2)
                alive_diff = diff_pixels(w_int, rgb_desk, rgb_int, 20, 20, 1004, 710)
                assert alive_diff >= 3000, f"App window disappeared after interaction (diff={alive_diff})"

                # Re-query semantic tree after interaction to confirm app remains responsive
                post_txt, pos, post_tree, _ = serial_run(
                    serial, pos, "run /bin/fmos-bus.elf ui-tree --force-full", timeout_s=25.0
                )
                if post_tree is None:
                    post_tree = parse_json_from_serial(post_txt)
                if post_tree:
                    report["semantic"]["post_rev"] = int(post_tree.get("rev") or 0)

                # Close app cleanly (Alt+F4, then fallback Escape/Ctrl+C in terminal)
                cli.send_qcode_key("alt", True)
                tap_key(cli, "f4")
                cli.send_qcode_key("alt", False)
                time.sleep(1.5)

                # Attempt clean removal via pkg.elf remove (retry if process is still shutting down)
                removed_ok = False
                last_rem_txt = ""
                for attempt in range(8):
                    rem_txt, pos, rem_json, code = serial_run(
                        serial, pos, f"run /bin/pkg.elf remove {meta['id']}", timeout_s=45.0
                    )
                    last_rem_txt = rem_txt
                    if code == 0 and rem_json and rem_json.get("ok"):
                        removed_ok = True
                        break
                    # If still in_use, send Alt+F4 again and click End Active Task via Start menu if needed
                    if attempt == 2:
                        cli.send_qcode_key("alt", True)
                        tap_key(cli, "f4")
                        cli.send_qcode_key("alt", False)
                    elif attempt == 4:
                        # Kill via shell Ctrl+C if focused on terminal or click taskbar End Active Task
                        cli.send_qcode_key("ctrl", True)
                        tap_key(cli, "c")
                        cli.send_qcode_key("ctrl", False)
                    time.sleep(1.2)
                if not removed_ok:
                    # Try killing app PID via ps / kill if still alive, then remove
                    ps_txt, pos, _, _ = serial_run(serial, pos, "ps", timeout_s=20.0)
                    for ln in ps_txt.splitlines():
                        low = ln.lower()
                        if meta["id"] in low or "peldr" in low:
                            m = re.match(r"^\s*(\d+)\b", ln)
                            if m:
                                serial_run(serial, pos, f"kill {m.group(1)}", timeout_s=15.0)
                    time.sleep(1.0)
                    rem_txt, pos, rem_json, code = serial_run(
                        serial, pos, f"run /bin/pkg.elf remove {meta['id']}", timeout_s=45.0
                    )
                    last_rem_txt = rem_txt
                    removed_ok = bool(code == 0 and rem_json and rem_json.get("ok"))

                assert removed_ok, f"pkg remove failed: {last_rem_txt}"
                _, pos, list_after, code = serial_run(serial, pos, "run /bin/pkg.elf list", timeout_s=30.0)
                assert not any(a.get("id") == meta["id"] for a in (list_after or {}).get("apps", [])), (
                    f"App still listed after remove: {list_after}"
                )
                report["steps"]["pkg_remove"] = "ok"
            finally:
                (dist_dir / "verify_serial.log").write_bytes(serial.get_bytes())
                try:
                    cli.quit()
                except Exception:
                    pass
                cli.close()
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)

        com2_text = com2_path.read_text(errors="replace")
        (dist_dir / "verify_com2.log").write_text(com2_text, encoding="utf-8")
        diag = extract_diagnostics(com2_text)
        report["diagnostics"] = diag
        assert not diag["fatals"], f"Fatal guest errors in COM2: {diag['fatals'][:5]}"

        run_fsck(data_img)
        report["steps"]["fsck_fat"] = "ok"
        report["passed"] = True
    except Exception as exc:
        report["error"] = f"{type(exc).__name__}: {exc}"
        if com2_path.exists():
            com2_text = com2_path.read_text(errors="replace")
            (dist_dir / "verify_com2.log").write_text(com2_text, encoding="utf-8")
            report["diagnostics"] = extract_diagnostics(com2_text)
    finally:
        report["duration_s"] = round(time.monotonic() - t0, 1)
        (dist_dir / "verify_report.json").write_text(
            json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
        )
        if not args.keep_tmp:
            shutil.rmtree(run_dir, ignore_errors=True)

    status = "PASS" if report["passed"] else "FAIL"
    print(f"verify_app_qemu [{args.app}]: {status} ({report['duration_s']}s) {report.get('error', '')}", flush=True)
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
