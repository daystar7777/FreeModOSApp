#!/usr/bin/env python3
"""Deep 5-Tab Visual + Semantic + Real Bare-Metal Guest TCP :6379 & CLI E2E Verifier for
KeyFlux v1.0.0 on native fmos-mac-runner (ZERO QEMU)."""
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
from verify_app_qemu import extract_diagnostics, parse_json_from_serial, run_fsck  # noqa: E402
from verify_app_runner import (  # noqa: E402
    KERNEL_ELF,
    RUNNER_BIN,
    STAGING_SYS_IMG,
    build_batch_staging_data_img,
    gui_sign_in_and_open_terminal,
)


def get_app_wid_and_nodes(vm: fmos_ctl.FreeModOSClient) -> tuple[int, list[dict]]:
    r = vm.exec("run /bin/fmos-bus.elf ui-tree --force-full", timeout_ms=15000)
    tree = parse_json_from_serial(r.get("output", ""))
    assert tree and isinstance(tree.get("nodes"), list), f"ui-tree failed: {r}"
    wins = [
        n
        for n in tree["nodes"]
        if n.get("r") == "window" and "KeyFlux" in (n.get("l") or "")
    ]
    assert wins, f"KeyFlux window not found in {[n.get('l') for n in tree['nodes'] if n.get('r') == 'window']}"
    wid = int(wins[0]["wid"])
    kids = [n for n in tree["nodes"] if n.get("wid") == wid and n.get("r") != "window"]
    return wid, kids


def ui_act(
    vm: fmos_ctl.FreeModOSClient,
    wid: int,
    nid: int,
    action: str = "invoke",
    arg: str | None = None,
) -> dict:
    cmd = f"run /bin/fmos-bus.elf ui-act --wid {wid} --node {nid} --action {action}"
    if arg is not None:
        safe = arg.replace('"', "")
        cmd += f' --arg "{safe}"'
    r = vm.exec(cmd, timeout_ms=15000)
    res = parse_json_from_serial(r.get("output", ""))
    assert r.get("exit_code") == 0 and res and res.get("ok") is True, f"ui-act({nid}, {action}) failed: {r}"
    time.sleep(0.45)
    return res


def main() -> int:
    out_dir = ROOT / "dist/keyflux/screenshots"
    out_dir.mkdir(parents=True, exist_ok=True)
    meta = json.loads((ROOT / "dist/keyflux/package.json").read_text(encoding="utf-8"))

    with tempfile.TemporaryDirectory(prefix="fmos-keyflux-e2e-") as td:
        work = Path(td)
        data_img = work / "data.img"
        build_batch_staging_data_img([meta], data_img)

        stderr_path = work / "runner_stderr.log"
        com1_path = work / "com1.log"
        com2_path = work / "com2.log"
        sf = stderr_path.open("wb")
        proc = subprocess.Popen(
            [
                str(RUNNER_BIN),
                "--kernel",
                str(KERNEL_ELF),
                "--sys",
                str(STAGING_SYS_IMG),
                "--data",
                str(data_img),
                "--mem",
                "512M",
                "--smp",
                "2",
                "--control",
                "127.0.0.1:0",
                "--out",
                str(work / "runner_out"),
                "--com1-log",
                str(com1_path),
                "--com2-log",
                str(com2_path),
            ],
            stdout=subprocess.DEVNULL,
            stderr=sf,
        )
        try:
            host, port = None, None
            t0 = time.monotonic()
            while time.monotonic() - t0 < 20.0:
                txt = stderr_path.read_text(encoding="utf-8", errors="replace")
                m = re.search(r"control listening on ([0-9.]+):(\d+)", txt)
                if m:
                    host, port = m.group(1), int(m.group(2))
                    break
                time.sleep(0.05)
            assert host and port, "Runner failed to listen"

            with fmos_ctl.FreeModOSClient(host, port, timeout=90.0) as vm:
                vm.login("player", "minidows", timeout_ms=45000)
                assert vm.exec("run /bin/pkg.elf sync", timeout_ms=30000).get("exit_code") == 0
                assert (
                    vm.exec("run /bin/pkg.elf install --accept-caps keyflux", timeout_ms=60000).get(
                        "exit_code"
                    )
                    == 0
                )
                print("[1/7] Installed keyflux v1.0.0 on native fmos-mac-runner")

                # ── Headless CLI + Bare-Metal Kernel TCP Loopback Verification ──
                r_ver = vm.exec("run /home/apps/keyflux/bin/keyflux.elf version", timeout_ms=15000)
                assert r_ver.get("exit_code") == 0 and "KeyFlux v1.0.0" in r_ver.get("output", ""), r_ver

                r_st = vm.exec("run /home/apps/keyflux/bin/keyflux.elf self-test", timeout_ms=20000)
                assert r_st.get("exit_code") == 0 and "PASS keyflux self-test" in r_st.get("output", ""), r_st
                print(f"[2/7] Headless engine self-test PASS: {r_st.get('output', '').strip()}")

                r_ex1 = vm.exec(
                    'run /home/apps/keyflux/bin/keyflux.elf exec "SET e2e:msg baremetal_ok; ZADD e2e:z 42.5 rust; PFADD e2e:h u1 u2 u3"',
                    timeout_ms=15000,
                )
                assert r_ex1.get("exit_code") == 0, r_ex1

                r_save = vm.exec("run /home/apps/keyflux/bin/keyflux.elf save", timeout_ms=15000)
                assert r_save.get("exit_code") == 0 and "KFSNAP01" in r_save.get("output", ""), r_save

                r_ex2 = vm.exec(
                    'run /home/apps/keyflux/bin/keyflux.elf exec "GET e2e:msg; ZSCORE e2e:z rust"',
                    timeout_ms=15000,
                )
                assert r_ex2.get("exit_code") == 0 and "baremetal_ok" in r_ex2.get("output", "") and "42.5" in r_ex2.get("output", ""), r_ex2

                r_aof = vm.exec("run /home/apps/keyflux/bin/keyflux.elf rewrite-aof", timeout_ms=15000)
                assert r_aof.get("exit_code") == 0 and "BGREWRITEAOF" in r_aof.get("output", "") or "Rewrote" in r_aof.get("output", ""), r_aof

                # Real bare-metal kernel TCP loopback test (:16379) over netsrv!
                r_tcp = vm.exec(
                    "run /home/apps/keyflux/bin/keyflux.elf loopback-test --port 16379",
                    timeout_ms=25000,
                )
                assert r_tcp.get("exit_code") == 0 and "PASS loopback-test" in r_tcp.get("output", ""), r_tcp
                print(f"[3/7] Bare-metal TCP :16379 loopback PASS: {r_tcp.get('output', '').strip()}")

                # ── Launch 5-Tab GUI Studio & Capture All Tabs ──────────────────
                gui_sign_in_and_open_terminal(vm, work)
                vm.click(420, 320)
                time.sleep(0.2)
                vm.type_text("run /home/apps/keyflux/bin/keyflux.elf")
                vm.key("enter")

                wid, kids = None, []
                for _ in range(25):
                    time.sleep(0.5)
                    try:
                        wid, kids = get_app_wid_and_nodes(vm)
                        if len(kids) >= 20:
                            break
                    except AssertionError:
                        pass
                assert wid is not None and 20 <= len(kids) <= 70, f"KeyFlux GUI not ready: {len(kids)}"
                # Select key #2 and capture Tab 1 (02_app_open.png)
                ui_act(vm, wid, 71, "invoke")
                vm.screenshot(str(out_dir / "02_app_open.png"))
                print(f"[4/7] Tab 1 (1. Keys) PASS | nodes={len(kids)} | saved 02_app_open.png")

                # Tab 2: RESP Console — run preset #4 (Lua EVAL Lock Free) & custom command!
                ui_act(vm, wid, 11, "invoke")
                ui_act(vm, wid, 45, "invoke")  # Preset 4 (Lua EVAL)
                ui_act(vm, wid, 50, "set_value", "PING; HGETALL user:1001; BITCOUNT bits:feature_flags")
                ui_act(vm, wid, 20, "invoke")  # Run Cmd
                _, kids2 = get_app_wid_and_nodes(vm)
                assert len(kids2) <= 70
                vm.screenshot(str(out_dir / "03_app_interacted.png"))
                print(f"[5/7] Tab 2 (2. Console + Lua EVAL + HGETALL) PASS | nodes={len(kids2)} | saved 03_app_interacted.png")

                # Tab 3: Pub/Sub & Streams — Publish Event + XADD + XREADGROUP + XACK!
                ui_act(vm, wid, 12, "invoke")
                ui_act(vm, wid, 50, "invoke")  # Publish Event
                ui_act(vm, wid, 52, "invoke")  # XADD Event
                ui_act(vm, wid, 53, "invoke")  # XREADGROUP
                ui_act(vm, wid, 54, "invoke")  # XACK Next
                _, kids3 = get_app_wid_and_nodes(vm)
                assert len(kids3) <= 70
                vm.screenshot(str(out_dir / "04_pubsub_streams.png"))
                print(f"[6/7] Tab 3 (3. PubSub & Streams) PASS | nodes={len(kids3)} | saved 04_pubsub_streams.png")

                # Tab 4: Server :6379 — Start live TCP :6379 & Run Live TCP Self-Test!
                ui_act(vm, wid, 13, "invoke")
                ui_act(vm, wid, 51, "invoke")  # Run Live TCP Self-Test (starts :6379 + 2-client loopback!)
                time.sleep(0.8)
                _, kids4 = get_app_wid_and_nodes(vm)
                status_nodes = [n for n in kids4 if n.get("id") == f"n:{wid}:90"]
                assert status_nodes and "PASS" in (status_nodes[0].get("v") or ""), f"TCP Self-Test status bad: {status_nodes}"
                vm.screenshot(str(out_dir / "05_server_6379.png"))
                print(f"[6.5/7] Tab 4 (4. Server :6379 LIVE TCP PASS) | nodes={len(kids4)} | {status_nodes[0].get('v')}")

                # Tab 5: Persist & Stats — SAVE KFSNAP01 + BGREWRITEAOF!
                ui_act(vm, wid, 14, "invoke")
                ui_act(vm, wid, 50, "invoke")  # SAVE KFSNAP01
                ui_act(vm, wid, 51, "invoke")  # BGREWRITEAOF
                _, kids5 = get_app_wid_and_nodes(vm)
                assert len(kids5) <= 70
                vm.screenshot(str(out_dir / "06_persist_stats.png"))
                print(f"[7/7] Tab 5 (5. Persist & Stats) PASS | nodes={len(kids5)} | saved 06_persist_stats.png")

                # Clean uninstall check
                assert vm.exec("run /bin/pkg.elf remove keyflux", timeout_ms=30000).get("exit_code") == 0
                vm.exec("sync", timeout_ms=10000)

        finally:
            proc.terminate()
            try:
                proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                proc.kill()
            sf.close()

        com2 = com2_path.read_text(encoding="utf-8", errors="replace") if com2_path.exists() else ""
        diag = extract_diagnostics(com2)
        fatals = diag.get("fatals") or []
        assert not fatals, f"COM2 fatals detected: {fatals}"
        run_fsck(data_img)
        print(f"ALL SCENARIOS PASS: COM2 fatals=0 | fsck.fat PASS | screenshots in {out_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
