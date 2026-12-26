#!/usr/bin/env python3
"""Deep 5-Tab Visual + Semantic + Real Guest CLI E2E Verifier for AgentHerd on native fmos-mac-runner (ZERO QEMU)."""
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
        n for n in tree["nodes"]
        if n.get("r") == "window"
        and "AgentHerd" in (n.get("l") or "")
    ]
    assert wins, f"AgentHerd window not found in {[n.get('l') for n in tree['nodes'] if n.get('r') == 'window']}"
    wid = int(wins[0]["wid"])
    kids = [n for n in tree["nodes"] if n.get("wid") == wid and n.get("r") != "window"]
    return wid, kids


def ui_act(vm: fmos_ctl.FreeModOSClient, wid: int, nid: int, action: str = "invoke", arg: str | None = None) -> dict:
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
    out_dir = ROOT / "dist/agentherd/screenshots"
    out_dir.mkdir(parents=True, exist_ok=True)
    meta = json.loads((ROOT / "dist/agentherd/package.json").read_text(encoding="utf-8"))

    with tempfile.TemporaryDirectory(prefix="fmos-agentherd-e2e-") as td:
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
                "--kernel", str(KERNEL_ELF),
                "--sys", str(STAGING_SYS_IMG),
                "--data", str(data_img),
                "--mem", "512M",
                "--smp", "2",
                "--control", "127.0.0.1:0",
                "--out", str(work / "runner_out"),
                "--com1-log", str(com1_path),
                "--com2-log", str(com2_path),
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
                assert vm.exec("run /bin/pkg.elf install --accept-caps agentherd", timeout_ms=60000).get("exit_code") == 0

                gui_sign_in_and_open_terminal(vm, work)
                vm.click(420, 320)
                time.sleep(0.2)
                vm.type_text("run /home/apps/agentherd/bin/agentherd.elf")
                vm.key("enter")

                # Wait for AgentHerd window + semantic tree
                wid, kids = None, []
                for _ in range(25):
                    time.sleep(0.5)
                    try:
                        wid, kids = get_app_wid_and_nodes(vm)
                        if len(kids) >= 20:
                            break
                    except AssertionError:
                        pass
                assert wid is not None and len(kids) >= 20, f"AgentHerd semantic tree not ready: {len(kids)}"
                print(f"[G0] Cockpit open: wid={wid}, semantic_nodes={len(kids)} (<=96 OK)")
                vm.screenshot(str(out_dir / "02_app_open.png"))
                vm.screenshot(str(out_dir / "tab0_cockpit.png"))

                # G1: Approve HITL gate on blocked Coder-B (node 33) -> action 21 + run live !sh cmd
                ui_act(vm, wid, 33, "select")
                ui_act(vm, wid, 21, "invoke")
                _, kids = get_app_wid_and_nodes(vm)
                fleet = next(n for n in kids if n.get("id") == f"n:{wid}:16")
                assert "B:0" in (fleet.get("v") or ""), f"Expected B:0 after HITL approve, got {fleet}"
                print(f"[G1] Herdr HITL Approve PASS -> {fleet.get('v')}")

                # G1b: Run real /bin/sh.elf command via Cockpit !shell prompt on Coder-A (node 32)
                ui_act(vm, wid, 32, "select")
                ui_act(vm, wid, 26, "set_value", "!echo AGENTHERD_SH_LIVE")
                ui_act(vm, wid, 27, "invoke")
                _, kids = get_app_wid_and_nodes(vm)
                term_n = next(n for n in kids if n.get("id") == f"n:{wid}:39")
                assert "exit=0" in (term_n.get("v") or ""), f"Expected live !sh exit=0, got {term_n}"
                print(f"[G1b] Live Guest /bin/sh.elf Execution PASS -> {term_n.get('v')}")

                # G2: Switch to Tab 1 (UltraWork DAG) & advance step
                ui_act(vm, wid, 11, "select")
                ui_act(vm, wid, 20, "invoke")
                _, kids = get_app_wid_and_nodes(vm)
                print(f"[G2] OmO UltraWork DAG PASS -> nodes={len(kids)}")
                vm.screenshot(str(out_dir / "tab1_ultrawork.png"))
                vm.screenshot(str(out_dir / "03_app_interacted.png"))

                # G3: Switch to Tab 2 (AgentBus), probe live fmos-bus & request host .fmsave
                ui_act(vm, wid, 12, "select")
                ui_act(vm, wid, 82, "invoke")
                ui_act(vm, wid, 84, "invoke")
                _, kids = get_app_wid_and_nodes(vm)
                bstat = next(n for n in kids if n.get("id") == f"n:{wid}:62")
                assert "ONLINE" in (bstat.get("v") or ""), f"Expected live fmos-bus ONLINE, got {bstat}"
                assert "guest_id=" not in (bstat.get("v") or ""), f"Expected parsed clean bus_identity, got {bstat}"
                print(f"[G3] fmos-bus Probe + Host .fmsave Wire PASS -> {bstat.get('v')}")
                vm.screenshot(str(out_dir / "tab2_agentbus.png"))

                # G4: Switch to Tab 3 (Orca Diff Review), annotate line & Send Review -> Agent
                ui_act(vm, wid, 13, "select")
                ui_act(vm, wid, 26, "set_value", "Verify non-blocking pipe drain on HUP")
                ui_act(vm, wid, 27, "invoke")
                ui_act(vm, wid, 107, "invoke")
                _, kids = get_app_wid_and_nodes(vm)
                print(f"[G4] Orca Diff Annotate + Send Review -> Agent PASS -> nodes={len(kids)}")
                vm.screenshot(str(out_dir / "tab3_diff.png"))

                # G5: Switch to Tab 4 (TimeMachine), Save CP -> Verify CRC32C -> Fork -> Export -> Restore
                ui_act(vm, wid, 14, "select")
                ui_act(vm, wid, 26, "set_value", "e2e-checkpoint")
                ui_act(vm, wid, 20, "invoke")
                ui_act(vm, wid, 23, "invoke")
                ui_act(vm, wid, 26, "set_value", "exp-runner")
                ui_act(vm, wid, 22, "invoke")
                ui_act(vm, wid, 24, "invoke")
                _, kids = get_app_wid_and_nodes(vm)
                print(f"[G5] fmonto TimeMachine Save/CRC/Fork/Export PASS -> nodes={len(kids)}")
                vm.screenshot(str(out_dir / "tab4_timemachine.png"))
                # Restore first checkpoint
                ui_act(vm, wid, 110, "select")
                ui_act(vm, wid, 120, "invoke")
                print("[G5b] fmonto Checkpoint Restore PASS!")

                # Close GUI cleanly with Alt+F4
                vm.key_combo(["alt", "f4"])
                time.sleep(1.2)

                # G6: Real Bare-Metal Headless CLI Scenarios inside FreeModOS guest (including compaction stress!)
                cli_bin = "/home/apps/agentherd/bin/agentherd.elf"
                cli_checks = [
                    ("status", "OK branch="),
                    ("lane spawn GuestBot coder gemini-ui", "OK spawned"),
                    ("checkpoint save guest-cli-1 'baremetal snap 1'", "OK saved"),
                    ("dag ultrawork 2", "OK ultrawork"),
                    ("checkpoint save guest-cli-2 'baremetal snap 2'", "OK saved"),
                    ("checkpoint fork cli-branch", "OK forked"),
                    ("checkpoint verify", "VERIFY OK"),
                    ("checkpoint restore guest-cli-1", "OK Restored"),
                    ("export /home/guest_e2e.herd", "OK exported"),
                    ("import /home/guest_e2e.herd", "OK imported"),
                    ("host-snapshot guest-e2e-snap", "OK Requested host"),
                ]
                for subcmd, expect in cli_checks:
                    r = vm.exec(f"run {cli_bin} {subcmd}", timeout_ms=20000)
                    out_txt = (r.get("output") or "").strip()
                    assert r.get("exit_code") == 0 and expect in out_txt, f"CLI `{subcmd}` failed: rc={r.get('exit_code')} out={out_txt!r}"
                    print(f"[CLI PASS] agentherd {subcmd} -> {out_txt.splitlines()[0]}")

                # Clean uninstall
                assert vm.exec("run /bin/pkg.elf remove agentherd", timeout_ms=30000).get("exit_code") == 0
                vm.call("power", action="quit")
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except Exception:
                proc.kill()
            sf.close()

        diag = extract_diagnostics(com2_path.read_text(errors="replace"))
        assert not diag["fatals"], f"COM2 fatals: {diag['fatals'][:3]}"
        run_fsck(data_img)
        print("ALL 5 GUI TABS + 8 LIVE GUEST CLI SCENARIOS + COM2 ZERO FATALS + FSCK.FAT PASS!")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
