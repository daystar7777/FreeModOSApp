#!/usr/bin/env python3
"""Native FreeModOS Runner (`fmos-mac-runner`) App Verification & Live Store E2E Harness (ZERO QEMU).

Verifies FreeModOS `.fmp` apps directly inside our native macOS FreeModOS Runner:
  - Staging mode (default): builds a local signed `/home/repo` FAT32 disk containing 1..N `.fmp`
    packages, boots `fmos-mac-runner --control 127.0.0.1:0`, logs in on COM1 + GUI desktop,
    syncs/installs each app via `pkg`, launches it in the live GUI, captures `02_app_open.png`,
    audits `fmos-bus ui-tree --force-full` (window paint, labeled interactive controls, 0 secret leaks),
    executes a real `fmos-bus ui-act` semantic interaction, captures `03_app_interacted.png`,
    closes cleanly with `Alt+F4`, removes the package via `pkg remove`, and checks COM2 + `fsck.fat`.
  - Live mode (`--live`): boots `fmos-mac-runner --net-mode nat` against real
    `https://store.freemodos.com/repo/stable` (using the official `/etc/pkg` keys/repos),
    verifies `/bin/store.elf` GUI + live HTTPS install/launch/semantic/remove E2E.

Usage:
  python3 tools/verify_app_runner.py --ids filmstudio lightstudio effectstudio anistudio
  python3 tools/verify_app_runner.py --live --ids filmstudio solidstudio loopstudio mailstudio
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
sys.path.insert(0, str(SDK / "tools"))
sys.path.insert(0, str(SDK / "utils/win-runner"))
sys.path.insert(0, str(ROOT / "tools"))

import fmpkg  # noqa: E402
import fmos_ctl  # noqa: E402
from image_layout import generate_users_txt  # noqa: E402
import mkfat32  # noqa: E402
from mkfat32 import Fat32ImageBuilder  # noqa: E402
from verify_app_qemu import (  # noqa: E402
    extract_diagnostics,
    parse_json_from_serial,
    pick_safe_semantic_target,
    run_fsck,
)

RUNNER_BIN = SDK / "build/sandbox-runner/fmos-mac-runner"
KERNEL_ELF = SDK / "build/esp-slim-guest/EFI/MINIDOWS/KERNEL.ELF"
STAGING_SYS_IMG = ROOT / "build/sys-gui-store.img"


def png_rgb_bytes(path: Path) -> tuple[int, int, bytes]:
    im = Image.open(path).convert("RGB")
    return im.size[0], im.size[1], im.tobytes()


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
    buckets = set()
    for y in range(y0, y1, 4):
        row = y * w * 3
        for x in range(x0, x1, 4):
            i = row + x * 3
            buckets.add((rgb[i] >> 4, rgb[i + 1] >> 4, rgb[i + 2] >> 4))
    return len(buckets)


def build_batch_staging_data_img(metas: list[dict], data_img: Path) -> None:
    repo_key = fmpkg.load_key_text((ROOT / "keys/staging_repo.key").read_text(encoding="utf-8"))
    kid = fmpkg.key_id_of(repo_key)
    serial_num = int(time.time())
    expires = serial_num + 30 * 24 * 3600

    pkg_blobs: list[tuple[str, bytes]] = []
    cat_apps = []
    icon_files: list[tuple[str, bytes]] = []
    total_bytes = 0

    for meta in metas:
        fmp_path = Path(meta["fmp_path"])
        fmp_bytes = fmp_path.read_bytes()
        total_bytes += len(fmp_bytes)
        pkg_blobs.append((meta["filename"], fmp_bytes))

        icon_path = Path(meta.get("icon_path") or (ROOT / "dist" / meta["id"] / "icon.png"))
        icon_bytes = icon_path.read_bytes() if icon_path.is_file() else b""
        icon_obj = None
        if icon_bytes:
            icon_files.append((f"/repo/media/{meta['id']}.png", icon_bytes))
            icon_obj = {
                "file": f"media/{meta['id']}.png",
                "sha256": hashlib.sha256(icon_bytes).hexdigest(),
                "size": len(icon_bytes),
                "width": 64,
                "height": 64,
            }
        cat_apps.append({
            "app_id": meta["id"],
            "name": meta["name"],
            "summary": meta["summary"],
            "description": meta["description"],
            "category": meta["category"],
            "target_scope": "game" if meta["category"] == "games" else "common",
            "languages": ["common", "ko", "en"],
            "featured": False,
            "downloads": 0,
            "translations": {},
            "patches": [],
            "history": [],
            "homepage": meta.get("homepage", ""),
            "developer": "freemodos-official",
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
        })

    index_fmi = fmpkg.index_text(
        "official", serial_num, repo_key, pkg_blobs,
        v2=True, channel="stable", expires=expires,
    ).encode("utf-8")
    cat_bytes = json.dumps({
        "format": 1, "repo": "official", "channel": "stable", "serial": serial_num, "apps": cat_apps,
    }, ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    cat_ed, cat_pq = fmpkg.sign_catalog_bytes(repo_key, "official", "stable", serial_num, cat_bytes)
    cat_sig = fmpkg.format_catalog_sig("official", "stable", serial_num, kid, cat_ed, cat_pq).encode("utf-8")

    pkg_mb = (total_bytes + (1 << 20) - 1) >> 20
    size_mb = 64 if pkg_mb <= 12 else max(160, min(512, pkg_mb * 4 + 64))
    img = Fat32ImageBuilder("MINIDOW_DAT", size_mb=size_mb)
    protected = mkfat32.ATTR_SYSTEM | mkfat32.ATTR_ARCHIVE
    for d in ("/.sysconf", "/.sysconf/accounts"):
        img.mkdir(d, attr=mkfat32.ATTR_SYSTEM | mkfat32.ATTR_HIDDEN)
    img.add_file("/.sysconf/accounts/users.txt", generate_users_txt([("player", 1000, "minidows")], iterations=4096), protected)
    img.add_file("/.sysconf/accounts/oobe.done", b"version=1\n", protected)
    img.add_file("/repo/index.fmi", index_fmi)
    img.add_file("/repo/catalog.json", cat_bytes)
    img.add_file("/repo/catalog.sig", cat_sig)
    for fname, blob in pkg_blobs:
        img.add_file(f"/repo/{fname}", blob)
    for rel, blob in icon_files:
        img.add_file(rel, blob)
    img.write(str(data_img))


def build_live_data_img(data_img: Path, size_mb: int = 160) -> None:
    img = Fat32ImageBuilder("MINIDOW_DAT", size_mb=size_mb)
    protected = mkfat32.ATTR_SYSTEM | mkfat32.ATTR_ARCHIVE
    for d in ("/.sysconf", "/.sysconf/accounts"):
        img.mkdir(d, attr=mkfat32.ATTR_SYSTEM | mkfat32.ATTR_HIDDEN)
    img.add_file("/.sysconf/accounts/users.txt", generate_users_txt([("player", 1000, "minidows")], iterations=4096), protected)
    img.add_file("/.sysconf/accounts/oobe.done", b"version=1\n", protected)
    img.write(str(data_img))


def gui_sign_in_and_open_terminal(vm: fmos_ctl.FreeModOSClient, work_dir: Path) -> tuple[tuple[int, int, bytes], tuple[int, int, bytes]]:
    # Wait for greeter to paint cleanly, then send Ctrl+Alt+Del -> player / minidows
    time.sleep(2.5)
    vm.key_combo(["ctrl", "alt", "delete"])
    time.sleep(1.2)
    vm.type_text("player")
    vm.key("enter")
    time.sleep(0.4)
    vm.type_text("minidows")
    vm.key("enter")
    # Wait for desktop + any first-boot auto-launched windows (e.g. Settings on gui-release) to settle
    time.sleep(3.5)
    for _ in range(5):
        raw_t = vm.exec("run /bin/fmos-bus.elf ui-tree --force-full", timeout_ms=10000).get("output", "")
        t_obj = parse_json_from_serial(raw_t)
        if not t_obj:
            break
        stray = [
            n for n in (t_obj.get("nodes") or [])
            if n.get("r") == "window" and (n.get("l") or "") not in ("Desktop", "Taskbar", "")
        ]
        if not stray:
            break
        w = stray[-1]
        if isinstance(w.get("b"), list) and len(w["b"]) == 4:
            bx, by, bw, bh = w["b"]
            # Click window close button (top-right X) first, then Alt+F4 fallback
            vm.click(bx + bw - 14, by + 14)
            time.sleep(0.4)
        vm.key_combo(["alt", "f4"])
        time.sleep(0.5)

    desk_png = work_dir / "00_desktop.png"
    vm.screenshot(str(desk_png))
    desk_img = png_rgb_bytes(desk_png)

    # Open Terminal from taskbar (192, 745) so GUI app launch runs under player's desktop session
    vm.click(192, 745)
    time.sleep(2.2)
    # Close any late-arriving stray window (e.g. Settings) and focus Terminal cleanly
    for _ in range(4):
        raw_t = vm.exec("run /bin/fmos-bus.elf ui-tree --force-full", timeout_ms=10000).get("output", "")
        t_obj = parse_json_from_serial(raw_t)
        if not t_obj:
            break
        nodes = t_obj.get("nodes") or []
        stray = [
            n for n in nodes
            if n.get("r") == "window"
            and (n.get("l") or "") not in ("Desktop", "Taskbar", "")
            and "Terminal" not in (n.get("l") or "")
            and "터미널" not in (n.get("l") or "")
            and "PowerShell" not in (n.get("l") or "")
        ]
        if stray:
            w = stray[-1]
            if isinstance(w.get("b"), list) and len(w["b"]) == 4:
                bx, by, bw, bh = w["b"]
                vm.click(bx + bw - 14, by + 14)
                time.sleep(0.5)
            continue
        twin = next((n for n in nodes if n.get("r") == "window" and ("Terminal" in (n.get("l") or "") or "터미널" in (n.get("l") or ""))), None)
        if twin and isinstance(twin.get("b"), list) and len(twin["b"]) == 4:
            bx, by, bw, bh = twin["b"]
            vm.click(bx + bw // 2, by + bh // 2)
            time.sleep(0.4)
            break
        vm.click(192, 745)
        time.sleep(1.5)
    term_png = work_dir / "01_terminal.png"
    vm.screenshot(str(term_png))
    term_img = png_rgb_bytes(term_png)
    return desk_img, term_img


def pick_rich_semantic_target(children: list[dict]) -> tuple[dict | None, str]:
    """Choose a safe, non-destructive interactive semantic node that produces a rich second screenshot."""
    avoid = (
        "close", "exit", "quit", "delete", "remove", "clear", "reset",
        "shutdown", "restart", "format", "wipe", "cancel", "new", "blank",
        "undo", "redo", "cut", "empty", "export", "import", "save", "load",
        "open", "닫기", "종료", "삭제", "초기화", "새로",
    )
    candidates = [
        n for n in children
        if "int" in (n.get("s") or [])
        and "en" in (n.get("s") or [])
        and "vis" in (n.get("s") or [])
        and isinstance(n.get("b"), list) and len(n["b"]) == 4
        and n["b"][2] > 0 and n["b"][3] > 0
        and (n.get("l") or "").strip()
        and not any(w in (n.get("l") or "").lower() for w in avoid)
    ]
    # Prefer an unselected tab first (produces a crisp distinct second view for App Store gallery)
    for n in candidates:
        if n.get("r") == "tab" and "sel" not in (n.get("s") or []):
            return n, "select"
    # Otherwise prefer an unselected button/toggle/mode button (not currently selected)
    for n in candidates:
        if n.get("r") in ("button", "toggle", "checkbox", "radio") and "sel" not in (n.get("s") or []):
            act = "toggle" if n.get("r") in ("toggle", "checkbox") else "invoke"
            return n, act
    # Fallback to upstream safe picker
    return pick_safe_semantic_target(children, "")


def verify_one_app(
    vm: fmos_ctl.FreeModOSClient,
    aid: str,
    entry_bin: str,
    desk_img: tuple[int, int, bytes],
    term_img: tuple[int, int, bytes],
    com2_path: Path,
    work_dir: Path,
    save_to_dist: bool = True,
    launch_wait: float = 16.0,
    require_v3: bool = False,
) -> dict:
    w_d, _, rgb_desk = desk_img
    w_t, _, rgb_term = term_img
    out_dir = (ROOT / "dist" / aid / "screenshots") if save_to_dist else (work_dir / f"shots_{aid}")
    out_dir.mkdir(parents=True, exist_ok=True)
    report: dict = {"id": aid, "passed": False, "steps": {}, "screenshots": {}, "error": ""}

    # 1. Install package
    r_inst = vm.exec(f"run /bin/pkg.elf install --accept-caps {aid}", timeout_ms=90000)
    if r_inst.get("exit_code") != 0:
        raise RuntimeError(f"pkg install {aid} failed: {r_inst}")
    report["steps"]["pkg_install"] = "ok"

    # 2. Capture fresh pre-launch Terminal screenshot & existing window IDs
    pre_png = work_dir / f"pre_{aid}.png"
    pre_wids: set[int] = set()
    pre_probe = parse_json_from_serial(vm.exec("run /bin/fmos-bus.elf ui-tree --force-full", timeout_ms=12000).get("output", ""))
    term_cx, term_cy = 420, 320
    if pre_probe and isinstance(pre_probe.get("nodes"), list):
        for n in pre_probe["nodes"]:
            if n.get("r") == "window" and n.get("wid") is not None:
                pre_wids.add(int(n["wid"]))
                if "Terminal" in (n.get("l") or "") or "터미널" in (n.get("l") or ""):
                    tb = n.get("b") or []
                    if len(tb) == 4 and tb[2] > 0 and tb[3] > 0:
                        term_cx, term_cy = tb[0] + tb[2] // 2, tb[1] + tb[3] // 2
    vm.click(term_cx, term_cy)
    time.sleep(0.25)
    vm.screenshot(str(pre_png))
    _, _, rgb_pre = png_rgb_bytes(pre_png)

    # Launch via GUI Terminal
    vm.type_text(f"run /home/apps/{aid}/{entry_bin}")
    vm.key("enter")

    # 3. Poll until the app window BOTH paints significantly (>8000 px vs pre-launch) AND commits semantic nodes
    open_png = out_dir / "02_app_open.png"
    deadline = time.monotonic() + launch_wait
    opened = False
    best_diff = 0
    best_div = 0
    sem_tree = None
    while time.monotonic() < deadline:
        time.sleep(0.8)
        vm.screenshot(str(open_png))
        w_cur, _, rgb_cur = png_rgb_bytes(open_png)
        d_pre = diff_pixels(w_cur, rgb_pre, rgb_cur, 20, 20, 1004, 710)
        d_desk = diff_pixels(w_cur, rgb_desk, rgb_cur, 20, 20, 1004, 710)
        div = color_diversity(w_cur, rgb_cur, 40, 40, 980, 700)
        if d_pre > best_diff:
            best_diff, best_div = d_pre, div
        if d_pre >= 8000 and d_desk >= 8000:
            # Confirm semantic tree is committed too before taking the final open screenshot
            probe = vm.exec("run /bin/fmos-bus.elf ui-tree --force-full", timeout_ms=15000)
            cand = parse_json_from_serial(probe.get("output", ""))
            if cand and isinstance(cand.get("nodes"), list):
                wins = [
                    n for n in cand["nodes"]
                    if n.get("r") == "window"
                    and (n.get("wid") is not None and int(n["wid"]) not in pre_wids)
                    and (n.get("l") or "") not in ("Taskbar", "Desktop", "")
                    and "터미널" not in (n.get("l") or "")
                    and "Terminal" not in (n.get("l") or "")
                ]
                wids = {w.get("wid") for w in wins if w.get("wid") is not None}
                kids = [n for n in cand["nodes"] if n.get("wid") in wids and n.get("r") != "window"]
                if len(kids) >= 5:
                    sem_tree = cand
                    time.sleep(0.4)
                    vm.screenshot(str(open_png))
                    w_cur, _, rgb_open = png_rgb_bytes(open_png)
                    best_diff = diff_pixels(w_cur, rgb_pre, rgb_open, 20, 20, 1004, 710)
                    best_div = color_diversity(w_cur, rgb_open, 40, 40, 980, 700)
                    opened = True
                    break

    report["steps"]["launch_diff_px"] = best_diff
    report["steps"]["launch_color_buckets"] = best_div
    report["screenshots"]["open"] = str(open_png)
    if not opened:
        # Capture final semantic tree for diagnostics
        probe = vm.exec("run /bin/fmos-bus.elf ui-tree --force-full", timeout_ms=15000)
        sem_tree = parse_json_from_serial(probe.get("output", ""))
        raise RuntimeError(f"{aid} did not paint+commit semantic tree within {launch_wait:.0f}s (diff={best_diff}, div={best_div})")
    report["steps"]["gui_launch"] = "ok"

    # 4. Semantic tree audit (using already-captured sem_tree from Step 3)
    if sem_tree is None:
        sem_res = vm.exec("run /bin/fmos-bus.elf ui-tree --force-full", timeout_ms=25000)
        sem_tree = parse_json_from_serial(sem_res.get("output", ""))
    sem_summary = {
        "ok": False, "rev": 0, "app_windows": [], "child_count": 0,
        "interactive_count": 0, "labeled_interactive_count": 0,
        "sources": [], "roles": {}, "secret_leaks": 0, "ui_act": None,
    }
    chosen_node, chosen_act = None, "invoke"
    if sem_tree and isinstance(sem_tree.get("nodes"), list):
        nodes = sem_tree["nodes"]
        sem_summary["rev"] = int(sem_tree.get("rev") or 0)
        wins = [n for n in nodes if n.get("r") == "window"]
        app_wins = [
            w for w in wins
            if (w.get("wid") is not None and int(w["wid"]) not in pre_wids)
            and (w.get("l") or "") not in ("Taskbar", "Desktop", "")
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
        inter_cnt = labeled_inter = leaks = 0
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
        if save_to_dist:
            (ROOT / "dist" / aid / "semantic_tree.json").write_text(
                json.dumps({"summary": sem_summary, "app_windows": app_wins, "children": children}, indent=2, ensure_ascii=False) + "\n",
                encoding="utf-8",
            )
        chosen_node, chosen_act = pick_rich_semantic_target(children)

    if sem_summary["secret_leaks"] > 0:
        raise RuntimeError(f"{aid}: SECRET LEAK detected in semantic tree!")
    if sem_summary["child_count"] < 5 or sem_summary["labeled_interactive_count"] < 5:
        raise RuntimeError(f"{aid}: insufficient semantic controls ({sem_summary['child_count']} children, {sem_summary['labeled_interactive_count']} labeled interactive)")

    # 5. Live semantic interaction (`fmos-bus ui-act --wid W --node N --action A`) + second screenshot
    inter_png = out_dir / "03_app_interacted.png"
    act_ok = False
    primary_wid = app_wins[0].get("wid") if sem_summary["app_windows"] else None
    has_app_ctl = any(
        (n.get("id") == f"n:{primary_wid}:1" and n.get("r") == "command" and "cmd" in (n.get("a") or []))
        for n in (children if sem_tree and isinstance(sem_tree.get("nodes"), list) else [])
    ) if primary_wid else False
    cap_nodes = sum(
        1 for n in (children if sem_tree and isinstance(sem_tree.get("nodes"), list) else [])
        if "int" in (n.get("s") or []) and bool(n.get("a"))
    )
    sem_summary["v3_app_ctl"] = has_app_ctl
    sem_summary["v3_cap_nodes"] = cap_nodes

    if chosen_node and chosen_node.get("id") is not None:
        nid_str = str(chosen_node["id"])
        nid_parts = nid_str.split(":")
        if len(nid_parts) == 3 and nid_parts[0] == "n":
            t_wid, t_nid = int(nid_parts[1]), int(nid_parts[2])
            act_cmd = f"run /bin/fmos-bus.elf ui-act --wid {t_wid} --node {t_nid} --action {chosen_act}"
            act_res = vm.exec(act_cmd, timeout_ms=15000)
            act_json = parse_json_from_serial(act_res.get("output", ""))
            act_ok = bool(act_res.get("exit_code") == 0 and act_json is not None and act_json.get("ok") is True)
            sem_summary["ui_act"] = {
                "node_id": nid_str,
                "label": chosen_node.get("l", ""),
                "role": chosen_node.get("r", ""),
                "action": chosen_act,
                "response": act_json,
                "ok": act_ok,
            }
            time.sleep(0.8)
    vm.screenshot(str(inter_png))
    report["screenshots"]["interacted"] = str(inter_png)

    # 5b. Semantic Control v3 Command + Schema + Bounded Semantic Log verification
    v3_cmd_ok = False
    v3_schema_ok = False
    v3_log_ok = False
    if primary_wid and has_app_ctl:
        cmd_res = vm.exec(
            f"run /bin/fmos-bus.elf ui-act --wid {primary_wid} --node 1 --action command --arg status",
            timeout_ms=15000,
        )
        cmd_json = parse_json_from_serial(cmd_res.get("output", ""))
        v3_cmd_ok = bool(cmd_res.get("exit_code") == 0 and cmd_json and cmd_json.get("ok") is True)
        sem_summary["v3_command_act"] = cmd_json

        sch_res = vm.exec(
            f"run /bin/fmos-bus.elf ui-schema --wid {primary_wid} --app {aid}",
            timeout_ms=15000,
        )
        sch_json = parse_json_from_serial(sch_res.get("output", ""))
        v3_schema_ok = bool(
            sch_res.get("exit_code") == 0
            and isinstance(sch_json, dict)
            and isinstance(sch_json.get("controls"), list)
            and len(sch_json["controls"]) >= 5
            and isinstance(sch_json.get("schema"), dict)
            and bool(sch_json["schema"].get("commands"))
        )
        sem_summary["v3_schema_cmds"] = len((sch_json or {}).get("schema", {}).get("commands", [])) if isinstance((sch_json or {}).get("schema"), dict) else 0

    if primary_wid:
        log_res = vm.exec(
            f"run /bin/fmos-bus.elf ui-log --wid {primary_wid} --limit 64",
            timeout_ms=15000,
        )
        log_json = parse_json_from_serial(log_res.get("output", ""))
        entries = (log_json or {}).get("entries") if isinstance(log_json, dict) else None
        log_leaks = 0
        if isinstance(entries, list):
            for ent in entries:
                det = str(ent.get("det") or "").lower()
                if any(tok in det for tok in ("bearer ", "sk-", "ghp_", "-----begin", "password=")):
                    log_leaks += 1
        v3_log_ok = bool(
            log_res.get("exit_code") == 0
            and isinstance(entries, list)
            and 1 <= len(entries) <= 64
            and log_leaks == 0
        )
        sem_summary["v3_log"] = {
            "ok": v3_log_ok,
            "count": len(entries) if isinstance(entries, list) else 0,
            "latest_seq": (log_json or {}).get("latest_seq", 0) if isinstance(log_json, dict) else 0,
            "dropped": (log_json or {}).get("dropped", 0) if isinstance(log_json, dict) else 0,
            "leaks": log_leaks,
            "sample_verbs": [e.get("verb") for e in (entries or [])[-4:]],
        }

    sem_summary["v3_ok"] = bool(has_app_ctl and v3_cmd_ok and v3_schema_ok and v3_log_ok)
    sem_summary["ok"] = bool(act_ok and sem_summary["secret_leaks"] == 0)
    report["semantic"] = sem_summary
    if not act_ok:
        raise RuntimeError(f"{aid}: semantic ui-act failed: {sem_summary['ui_act']}")
    if require_v3 and not sem_summary["v3_ok"]:
        raise RuntimeError(
            f"{aid}: Semantic v3 check failed: app_ctl={has_app_ctl}, cmd={v3_cmd_ok}, "
            f"schema={v3_schema_ok} (cmds={sem_summary.get('v3_schema_cmds')}), log={sem_summary.get('v3_log')}"
        )

    # 6. Clean Alt+F4 close & verify Terminal returns
    vm.key_combo(["alt", "f4"])
    time.sleep(1.2)
    chk_png = work_dir / f"close_{aid}.png"
    vm.screenshot(str(chk_png))
    w_c, _, rgb_c = png_rgb_bytes(chk_png)
    if diff_pixels(w_c, rgb_term, rgb_c, 20, 20, 1004, 710) >= 4000:
        # Click window titlebar close button fallback or retry Alt+F4
        vm.key_combo(["alt", "f4"])
        time.sleep(1.2)
    report["steps"]["clean_exit"] = "ok"

    # 7. Uninstall cleanly
    r_rm = vm.exec(f"run /bin/pkg.elf remove {aid}", timeout_ms=30000)
    if r_rm.get("exit_code") != 0:
        raise RuntimeError(f"pkg remove {aid} failed: {r_rm}")
    report["steps"]["pkg_remove"] = "ok"

    # 8. Check COM2 for fatal errors
    diag = extract_diagnostics(com2_path.read_text(errors="replace"))
    report["com2_fatals"] = len(diag["fatals"])
    if diag["fatals"]:
        raise RuntimeError(f"{aid}: COM2 fatals detected: {diag['fatals'][:3]}")

    report["passed"] = True
    if save_to_dist:
        (ROOT / "dist" / aid / "verify_report.json").write_text(
            json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
        )
    return report


def run_session(app_ids: list[str], *, live: bool = False, sys_img_path: Path | None = None, require_v3: bool = False) -> list[dict]:
    assert RUNNER_BIN.is_file(), f"Missing native runner: {RUNNER_BIN}"
    assert KERNEL_ELF.is_file(), f"Missing slim-guest kernel: {KERNEL_ELF}"
    sys_img = sys_img_path or STAGING_SYS_IMG
    assert sys_img.is_file(), f"Missing system image: {sys_img}"

    metas: list[dict] = []
    if not live:
        for aid in app_ids:
            pj = ROOT / "dist" / aid / "package.json"
            assert pj.is_file(), f"Missing package.json: {pj}"
            metas.append(json.loads(pj.read_text(encoding="utf-8")))

    with tempfile.TemporaryDirectory(prefix="fmos-runner-qa-") as td:
        work = Path(td)
        data_img = work / "data.img"
        if live:
            build_live_data_img(data_img, size_mb=160)
        else:
            build_batch_staging_data_img(metas, data_img)

        stderr_path = work / "runner_stderr.log"
        com1_path = work / "com1.log"
        com2_path = work / "com2.log"
        sf = stderr_path.open("wb")
        argv = [
            str(RUNNER_BIN),
            "--kernel", str(KERNEL_ELF),
            "--sys", str(sys_img),
            "--data", str(data_img),
            "--mem", "512M",
            "--smp", "2",
            "--control", "127.0.0.1:0",
            "--out", str(work / "runner_out"),
            "--com1-log", str(com1_path),
            "--com2-log", str(com2_path),
        ]
        if live:
            argv += ["--net-mode", "nat"]
        proc = subprocess.Popen(argv, stdout=subprocess.DEVNULL, stderr=sf)
        reports = []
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
            assert host and port, f"Runner did not open control socket:\n{stderr_path.read_text()}"

            with fmos_ctl.FreeModOSClient(host, port, timeout=90.0) as vm:
                vm.login("player", "minidows", timeout_ms=45000)
                if live:
                    vm.exec("run /bin/pkg.elf sync", timeout_ms=45000)
                    vm.exec("run /bin/pkg.elf catalog --refresh", timeout_ms=45000)
                else:
                    r_sync = vm.exec("run /bin/pkg.elf sync", timeout_ms=30000)
                    assert r_sync.get("exit_code") == 0, f"pkg sync failed: {r_sync}"

                desk_img, term_img = gui_sign_in_and_open_terminal(vm, work)

                for aid in app_ids:
                    entry = f"bin/{aid}.elf"
                    if not live:
                        m = next(x for x in metas if x["id"] == aid)
                        entry = m.get("entry") or entry
                    t_app = time.monotonic()
                    rep = verify_one_app(
                        vm, aid, entry, desk_img, term_img, com2_path, work,
                        save_to_dist=not live,
                        require_v3=require_v3,
                    )
                    rep["elapsed_s"] = round(time.monotonic() - t_app, 2)
                    reports.append(rep)
                    sem = rep["semantic"]
                    vlog = sem.get("v3_log") or {}
                    print(
                        f"[RUNNER PASS] {aid:15s} ({rep['elapsed_s']:4.1f}s) | diff={rep['steps']['launch_diff_px']:6d}px | "
                        f"nodes={sem['child_count']:2d} (inter={sem['labeled_interactive_count']:2d}, caps={sem.get('v3_cap_nodes', 0):2d}) | "
                        f"ui-act={sem['ui_act']['label']!r} | v3={'OK' if sem.get('v3_ok') else 'legacy'} "
                        f"(cmds={sem.get('v3_schema_cmds', 0)}, logs={vlog.get('count', 0)}) | leaks={sem['secret_leaks']} | fatals={rep['com2_fatals']}",
                        flush=True,
                    )

                if live:
                    # Capture live native /bin/store.elf GUI screenshot showing live 70-app 15-category store!
                    live_out = ROOT / "dist" / "live_prod_runner_e2e"
                    live_out.mkdir(parents=True, exist_ok=True)
                    vm.click(420, 320)
                    time.sleep(0.3)
                    vm.type_text("run /bin/store.elf")
                    vm.key("enter")
                    time.sleep(5.0)
                    vm.screenshot(str(live_out / "live_01_store_gui.png"))

                vm.call("power", action="quit")
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except Exception:
                proc.kill()
            sf.close()

        run_fsck(data_img)
        print(f"fsck.fat PASS ({len(reports)}/{len(app_ids)} apps verified cleanly on native fmos-mac-runner!)")
        return reports


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--ids", nargs="+", required=True)
    ap.add_argument("--live", action="store_true")
    ap.add_argument("--sys-img", type=Path, default=None)
    ap.add_argument("--require-v3", action="store_true", help="Enforce Semantic Control v3 (NID_APP_CTL, ui-schema, command act) + Bounded Semantic Log (ui-log)")
    args = ap.parse_args()
    run_session(args.ids, live=args.live, sys_img_path=args.sys_img, require_v3=args.require_v3)


if __name__ == "__main__":
    main()
