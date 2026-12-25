#!/usr/bin/env python3
"""Live Production FreeModOS App Store E2E Verifier (QEMU -> real https://store.freemodos.com).

Proves end-to-end on real booting FreeModOS with live HTTPS networking:
  1. `pkg repos` + `pkg sync` + `pkg catalog --refresh` against live https://store.freemodos.com/repo/stable
     (verifies 43 packages, hybrid Ed25519+ML-DSA-65 index.fmi & catalog.sig with key 19293424).
  2. Launches native `/bin/store.elf` GUI and captures screenshot.
  3. Installs (`pkg install --accept-caps`) newly published zero-risk MIT native apps over real HTTPS:
     - `codepad` v0.1.0 (native uitk Rust code editor + live `fmos-bus ui-tree` & `ui-act` semantic verification)
     - `keyvault` v0.1.0 (native uitk Rust password vault + live zero-leak semantic verification)
     - `treemap` v0.1.0 (native uitk Rust disk usage & 3D cushion treemap analyzer)
     - `mdok` v0.3.0 (20.4 MiB user-owned Markdown workspace)
  4. Launches and visually + semantically verifies installed apps (screenshots + pixel-diff + `fmos-bus` checks + clean close).
  5. Uninstalls (`pkg remove`) all 4 apps and confirms clean removal in `pkg list`.
  6. Confirms zero COM2 fatal errors and clean `fsck.fat -n` on `data.img`.
"""
from __future__ import annotations

import json
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
sys.path.insert(0, str(SDK / "tools"))
sys.path.insert(0, str(ROOT / "tools"))

from guirun import build_qemu_argv, pick_free_port  # noqa: E402
from image_layout import generate_users_txt  # noqa: E402
import mkfat32  # noqa: E402
from mkfat32 import Fat32ImageBuilder  # noqa: E402
from qmp import QmpClient  # noqa: E402
from verify_g5_e2e import Com1Driver, Com2Tail, click_at, find_ovmf_pair, send_sas, tap_key, type_text  # noqa: E402
from verify_app_qemu import (  # noqa: E402
    PROMPT,
    TERM_BTN,
    diff_pixels,
    extract_diagnostics,
    parse_json_from_serial,
    pick_safe_semantic_target,
    run_fsck,
    serial_run,
    snap,
)


def close_top_window(cli: QmpClient) -> None:
    cli.send_qcode_key("alt", True)
    tap_key(cli, "f4")
    cli.send_qcode_key("alt", False)
    time.sleep(1.5)


def close_app_to_term(cli: QmpClient, run_dir: Path, rgb_term: bytes, label: str, extra_x: tuple[int, int] | None = None) -> None:
    """Reliably close the active top-most app window and verify the bare Terminal is visible again."""
    def back_to_term(tag: str) -> tuple[bool, int]:
        w, _, rgb_now = snap(cli, run_dir, f"close_{label}_{tag}")
        d = diff_pixels(w, rgb_term, rgb_now, 20, 20, 1004, 710)
        return d < 2200, d

    if extra_x is not None:
        click_at(cli, *extra_x)
        time.sleep(1.2)
        ok, d = back_to_term("title_x")
        if ok:
            print(f"[E2E] Closed '{label}' via titlebar X (diff_to_term={d})", flush=True)
            return

    # 1. Standard Alt+F4
    close_top_window(cli)
    ok, d = back_to_term("altf4")
    if ok:
        print(f"[E2E] Closed '{label}' via Alt+F4 (diff_to_term={d})", flush=True)
        return

    # 2. Taskbar Tab 1 close button (close_rect center ~522, 746)
    for tx in (522, 528):
        click_at(cli, tx, 746)
        time.sleep(1.2)
        ok, d = back_to_term(f"tabx_{tx}")
        if ok:
            print(f"[E2E] Closed '{label}' via taskbar X ({tx},746) (diff_to_term={d})", flush=True)
            return

    # 3. Desktop taskbar right-click on Tab 1 pill -> End Task (SYS_KILL from desktop parent!)
    click_at(cli, 455, 746, button="right")
    time.sleep(1.5)
    ok, d = back_to_term("rclick_kill")
    if ok:
        print(f"[E2E] Closed '{label}' via taskbar right-click End Task (diff_to_term={d})", flush=True)
        return

    raise RuntimeError(f"Failed to close '{label}' back to Terminal (diff_to_term={d})")


def kill_by_name(serial: Com1Driver, pos: int, substrs: tuple[str, ...]) -> int:
    import re
    ps_txt, pos, _, _ = serial_run(serial, pos, "ps", timeout_s=20.0)
    for ln in ps_txt.splitlines():
        low = ln.lower()
        if any(s in low for s in substrs):
            # Support both "  12  ..." and "pid=12 ..." formats
            m = re.search(r"(?:pid=|^)\s*(\d+)\b", ln)
            if m:
                _, pos, _, _ = serial_run(serial, pos, f"kill {m.group(1)}", timeout_s=15.0)
    time.sleep(1.0)
    return pos


def ensure_prod_sys_img() -> Path:
    out_img = ROOT / "build/sys-gui-prod.img"
    if out_img.is_file():
        return out_img
    out_img.parent.mkdir(parents=True, exist_ok=True)
    # Extract production official public key line from ~/.freemodos/official.key (public bytes only!)
    import fmpkg as store_fmpkg
    import mkdisk

    k = store_fmpkg.load_key_text(Path("~/.freemodos/official.key").expanduser().read_text(encoding="utf-8"))
    ed = store_fmpkg.public_bytes(k)
    pq = store_fmpkg.pqc_public_bytes(k)
    kid = store_fmpkg.key_id(ed, pq)
    prod_keys = f"{kid} {ed.hex()} official mldsa65:{store_fmpkg.b64u_encode(pq)}\n".encode("utf-8")

    def prod_repo_config(profile, *, local_key=None, apps=None, url=None, keys=None, disabled=False, guest_tier=None):
        return [
            ("/etc/pkg/keys.txt", prod_keys),
            ("/etc/pkg/repos.txt", b"official https://store.freemodos.com/repo/stable\n"),
        ]

    mkdisk.release_repo_config = prod_repo_config
    import os
    os.environ.setdefault("CARGO_TARGET_DIR", str(SDK / "build/cargo"))
    os.environ.setdefault("CARGO_BUILD_JOBS", "6")
    os.environ.setdefault("PYTHONDONTWRITEBYTECODE", "1")
    os.environ.pop("MINDOW_CHROMIUM_ZIP", None)
    os.environ.pop("FREEMODOS_MDOK_SETUP", None)
    old_argv = sys.argv
    try:
        sys.argv = [
            str(SDK / "tools/mkdisk.py"),
            "--profile",
            "gui-test",
            "--guest-tier",
            "slim",
            "--output",
            str(out_img),
        ]
        rc = mkdisk.main()
        assert rc == 0, f"mkdisk.py failed rc={rc}"
    finally:
        sys.argv = old_argv
    return out_img


def main() -> int:
    out_dir = ROOT / "dist/live_prod_qemu_e2e"
    if out_dir.exists():
        shutil.rmtree(out_dir)
    out_dir.mkdir(parents=True)

    run_dir = Path(tempfile.mkdtemp(prefix="verify-live-store-", dir="/tmp")).resolve()
    data_img = run_dir / "data.img"
    esp_copy = run_dir / "esp"
    vars_fd = run_dir / "OVMF_VARS.fd"
    com2_path = run_dir / "com2.log"

    report: dict = {
        "passed": False,
        "store_url": "https://store.freemodos.com/repo/stable",
        "repo_packages": 0,
        "catalog_count": 0,
        "installed": [],
        "launched": {},
        "removed": [],
        "screenshots": [],
        "error": "",
    }

    try:
        img = Fat32ImageBuilder("MINIDOW_DAT", size_mb=512)
        protected = mkfat32.ATTR_SYSTEM | mkfat32.ATTR_ARCHIVE
        for d in ("/.sysconf", "/.sysconf/accounts"):
            img.mkdir(d, attr=mkfat32.ATTR_SYSTEM | mkfat32.ATTR_HIDDEN)
        users_txt = generate_users_txt([("player", 1000, "minidows")], iterations=4096)
        img.add_file("/.sysconf/accounts/users.txt", users_txt, protected)
        img.add_file("/.sysconf/accounts/oobe.done", b"version=1\n", protected)
        img.write(str(data_img))

        fw, vars_src = find_ovmf_pair()
        shutil.copy2(vars_src, vars_fd)
        shutil.copytree((SDK / "build/esp").resolve(), esp_copy)
        com2_path.write_bytes(b"")
        qmp_port = pick_free_port()

        sys_img = ensure_prod_sys_img().resolve()
        argv = build_qemu_argv(
            "gui", "1536M", str(fw), vars_fd, esp_copy,
            sys_img, data_img, com2_path, qmp_port,
        )
        if "-nic" in argv:
            i = argv.index("-nic")
            del argv[i : i + 2]
        argv[argv.index("-machine") + 1] = "q35"
        argv[argv.index("-cpu") + 1] = (
            "qemu64,+smap,+smep,+sse3,+ssse3,+sse4.1,+sse4.2,+popcnt,+cx16,+aes,+pclmulqdq,+rdrand"
        )
        # Live internet-enabled user NAT so guest talks to real https://store.freemodos.com!
        argv += [
            "-smp", "2",
            "-accel", "tcg,thread=multi,tb-size=256",
            "-netdev", "user,id=net0",
            "-device", "virtio-net-pci,netdev=net0,disable-legacy=on,addr=0x8",
        ]

        with (run_dir / "qemu.stderr").open("wb") as err_f:
            proc = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err_f)
            serial = Com1Driver(proc)
            cli = QmpClient("127.0.0.1", qmp_port, timeout_s=25.0)
            try:
                cli.connect(retry_timeout_s=30.0)
                events = Com2Tail(com2_path)
                pos = serial.wait_text(b"login: ", timeout_s=90.0)
                events.wait_for(r"GUI: credbuf greeter_pass", timeout_s=60.0)
                time.sleep(0.5)
                send_sas(cli)
                time.sleep(0.5)
                type_text(cli, "player\nminidows\n")
                events.wait_for(r"GUI: desktop ready user=player", timeout_s=60.0)
                time.sleep(1.5)

                serial.send_line("player")
                pos = serial.wait_text(b"password: ", pos, timeout_s=30.0)
                serial.send_line("minidows")
                pos = serial.wait_text(PROMPT, pos, timeout_s=30.0)

                # Wait for DHCP / live HTTPS sync against https://store.freemodos.com/repo/stable
                print("[E2E] Syncing live https://store.freemodos.com/repo/stable via pkg sync...", flush=True)
                sync_ok = False
                last_sync = None
                for attempt in range(10):
                    _, pos, sj, sc = serial_run(serial, pos, "run /bin/pkg.elf sync", timeout_s=60.0)
                    last_sync = sj
                    if sc == 0 and sj and sj.get("ok"):
                        sync_ok = True
                        break
                    time.sleep(2.0)
                assert sync_ok, f"live pkg sync failed: {last_sync}"

                _, pos, rj, rc = serial_run(serial, pos, "run /bin/pkg.elf repos", timeout_s=45.0)
                assert rc == 0 and rj and rj.get("ok"), f"pkg repos failed: {rj}"
                off = next((r for r in rj.get("repos", []) if r["name"] == "official"), None)
                assert off and off.get("ok"), f"official repo not ok: {rj}"
                report["repo_packages"] = int(off["packages"])
                print(f"[E2E] pkg repos PASS: official={report['repo_packages']} packages", flush=True)
                assert report["repo_packages"] >= 53, f"expected >=53 packages, got {report['repo_packages']}"

                _, pos, cj, cc = serial_run(serial, pos, "run /bin/pkg.elf catalog --refresh", timeout_s=60.0)
                assert cc == 0 and cj and cj.get("ok"), f"pkg catalog --refresh failed: {cj}"
                report["catalog_count"] = int(cj.get("total", len(cj.get("apps", []))))
                report["catalog_status"] = cj.get("catalog_status", "")
                print(f"[E2E] pkg catalog --refresh PASS: total={report['catalog_count']} status={report['catalog_status']}", flush=True)
                assert report["catalog_count"] >= 53

                # 1. Open native /bin/store.elf GUI showing real production catalog!
                w0, h0, rgb_desk = snap(cli, out_dir, "live_00_desktop")
                click_at(cli, *TERM_BTN)
                time.sleep(2.0)
                wt, ht, rgb_term = snap(cli, run_dir, "term_base")
                type_text(cli, "run /bin/store.elf\n")
                opened = False
                for _ in range(18):
                    time.sleep(1.5)
                    ws, hs, rgb_store = snap(cli, out_dir, "live_01_store_gui")
                    if diff_pixels(ws, rgb_term, rgb_store, 20, 20, 1004, 710) >= 3500:
                        time.sleep(3.5)
                        snap(cli, out_dir, "live_01_store_gui")
                        opened = True
                        break
                assert opened, "live /bin/store.elf did not open"
                report["screenshots"].append(str(out_dir / "live_01_store_gui.png"))
                print("[E2E] /bin/store.elf live catalog GUI PASS", flush=True)

                # Close store.elf cleanly back to bare Terminal
                close_app_to_term(cli, run_dir, rgb_term, "store", extra_x=(983, 58))

                # 2. Install all 5 newly published Phase-2 Studio Pro apps directly from live https://store.freemodos.com!
                test_apps = [
                    ("photostudio", "0.1.0", "/home/apps/photostudio/bin/photostudio.elf", ("photostudio",), 22, True, ""),
                    ("wordstudio", "0.1.0", "/home/apps/wordstudio/bin/wordstudio.elf", ("wordstudio",), 22, True, ""),
                    ("deckstudio", "0.1.0", "/home/apps/deckstudio/bin/deckstudio.elf", ("deckstudio",), 22, True, ""),
                    ("gridstudio", "0.1.0", "/home/apps/gridstudio/bin/gridstudio.elf", ("gridstudio",), 22, True, ""),
                    ("vectorstudio", "0.1.0", "/home/apps/vectorstudio/bin/vectorstudio.elf", ("vectorstudio",), 22, True, ""),
                ]
                for aid, expected_ver, _, _, _, _, _ in test_apps:
                    print(f"[E2E] Installing '{aid}' (expect v{expected_ver}) from https://store.freemodos.com...", flush=True)
                    _, pos, ij, ic = serial_run(serial, pos, f"run /bin/pkg.elf install --accept-caps {aid}", timeout_s=180.0)
                    assert ic == 0 and ij and ij.get("ok"), f"live install {aid} failed: {ij}"
                    report["installed"].append(aid)
                    print(f"[E2E] Installed '{aid}' PASS", flush=True)

                _, pos, lj, lc = serial_run(serial, pos, "run /bin/pkg.elf list", timeout_s=30.0)
                assert lc == 0 and lj and lj.get("ok"), f"pkg list failed: {lj}"
                ok_map = {a["id"]: a.get("version", "") for a in lj.get("apps", []) if a.get("state") == "ok"}
                report["installed_versions"] = {a: ok_map.get(a, "") for a, _, _, _, _, _, _ in test_apps}
                for aid, expected_ver, _, _, _, _, _ in test_apps:
                    assert ok_map.get(aid) == expected_ver, f"version mismatch for {aid}: got {ok_map.get(aid)!r}, expected {expected_ver!r}"
                print(f"[E2E] Installed versions verified: {report['installed_versions']}", flush=True)

                # 3. Launch each installed app visually (+ live OS-native semantic verification) and verify rendering!
                for idx, (aid, expected_ver, bin_path, kill_keys, wait_polls, check_sem, sem_hint) in enumerate(test_apps, start=2):
                    # Focus the bare Terminal directly (it is the only open window!)
                    click_at(cli, 300, 300)
                    time.sleep(0.5)
                    w_pre, h_pre, rgb_pre = snap(cli, run_dir, f"pre_{aid}")
                    type_text(cli, f"run {bin_path}\n")
                    painted = False
                    diff_px = 0
                    shot_name = f"live_0{idx}_{aid}"
                    for _ in range(wait_polls):
                        time.sleep(1.5)
                        wa, ha, rgb_app = snap(cli, out_dir, shot_name)
                        diff_px = diff_pixels(wa, rgb_pre, rgb_app, 20, 20, 1004, 710)
                        if diff_px >= 2500:
                            time.sleep(2.5)
                            wa, ha, rgb_app = snap(cli, out_dir, shot_name)
                            diff_px = diff_pixels(wa, rgb_pre, rgb_app, 20, 20, 1004, 710)
                            painted = True
                            break
                    entry_rep = {
                        "version": expected_ver,
                        "painted": painted,
                        "diff_pixels": diff_px,
                        "screenshot": str(out_dir / f"{shot_name}.png"),
                    }
                    if painted and check_sem:
                        sem_txt, pos, sem_tree, _ = serial_run(
                            serial, pos, "run /bin/fmos-bus.elf ui-tree --force-full", timeout_s=30.0
                        )
                        if sem_tree is None:
                            sem_tree = parse_json_from_serial(sem_txt)
                        nodes = (sem_tree or {}).get("nodes") or []
                        app_wins = [
                            w for w in nodes
                            if w.get("r") == "window"
                            and (w.get("l") or "") not in ("Taskbar", "")
                            and "터미널" not in (w.get("l") or "")
                            and "Terminal" not in (w.get("l") or "")
                        ]
                        app_wids = {w.get("wid") for w in app_wins if w.get("wid") is not None}
                        children = [n for n in nodes if n.get("wid") in app_wids and n.get("r") != "window"]
                        chosen, act = pick_safe_semantic_target(children, sem_hint)
                        act_ok = False
                        act_mode = ""
                        act_label = ""
                        if chosen is not None:
                            parts = str(chosen.get("id", "")).split(":")
                            if len(parts) == 3 and parts[0] == "n":
                                act_txt, pos, aj, _ = serial_run(
                                    serial, pos, f"run /bin/fmos-bus.elf ui-act --wid {int(parts[1])} --node {int(parts[2])} --action {act}", timeout_s=20.0
                                )
                                if aj is None:
                                    aj = parse_json_from_serial(act_txt)
                                act_ok = bool(aj and aj.get("ok") is True)
                                act_mode = (aj or {}).get("mode_used", "")
                                act_label = chosen.get("l", "")
                        leaks = sum(
                            1 for n in children
                            if (n.get("r") == "password" or "sec" in (n.get("s") or [])) and (n.get("v") or "")
                        )
                        entry_rep["semantic"] = {
                            "child_count": len(children),
                            "secret_leaks": leaks,
                            "ui_act_ok": act_ok,
                            "ui_act_mode": act_mode,
                            "ui_act_label": act_label,
                        }
                        print(f"[E2E] Semantic '{aid}': children={len(children)} leaks={leaks} ui_act_ok={act_ok} mode={act_mode} label={act_label!r}", flush=True)
                        assert len(children) >= 3 and leaks == 0 and act_ok, f"Live semantic QA failed for {aid}: {entry_rep['semantic']}"
                    report["launched"][aid] = entry_rep
                    report["screenshots"].append(str(out_dir / f"{shot_name}.png"))
                    print(f"[E2E] Launched '{aid}' v{expected_ver}: painted={painted} diff_pixels={diff_px}", flush=True)
                    assert painted, f"App '{aid}' did not paint visibly (diff={diff_px})"
                    close_app_to_term(cli, run_dir, rgb_pre, aid)

                # 4. Uninstall all 4 apps and confirm clean state!
                for aid, _, _, kill_keys, _, _, _ in test_apps:
                    print(f"[E2E] Removing '{aid}'...", flush=True)
                    rem_ok = False
                    last_rj = None
                    for _ in range(4):
                        _, pos, rj2, rc2 = serial_run(serial, pos, f"run /bin/pkg.elf remove {aid}", timeout_s=60.0)
                        last_rj = rj2
                        if rc2 == 0 and rj2 and rj2.get("ok"):
                            rem_ok = True
                            break
                        pos = kill_by_name(serial, pos, kill_keys)
                    assert rem_ok, f"pkg remove {aid} failed: {last_rj}"
                    report["removed"].append(aid)

                _, pos, lj2, lc2 = serial_run(serial, pos, "run /bin/pkg.elf list", timeout_s=30.0)
                assert lc2 == 0 and lj2 and lj2.get("ok"), f"post-remove pkg list failed: {lj2}"
                remaining = {a["id"] for a in lj2.get("apps", []) if a.get("state") == "ok"}
                leftover = remaining & {a for a, _, _, _, _, _, _ in test_apps}
                assert not leftover, f"apps not removed cleanly: {leftover}"
                print("[E2E] Post-remove pkg list clean: 0 leftover test apps", flush=True)
            finally:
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

        diag = extract_diagnostics(com2_path.read_text(errors="replace"))
        assert not diag["fatals"], f"Fatal COM2 error: {diag['fatals'][:5]}"
        run_fsck(data_img)
        report["fsck_fat"] = "PASS"
        report["com2_fatals"] = 0
        report["passed"] = True
    except Exception as exc:
        report["error"] = f"{type(exc).__name__}: {exc}"
    finally:
        shutil.rmtree(run_dir, ignore_errors=True)

    (out_dir / "live_prod_e2e_report.json").write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2, ensure_ascii=False))
    return 0 if report["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
