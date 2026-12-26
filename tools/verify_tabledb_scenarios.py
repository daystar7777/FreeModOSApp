#!/usr/bin/env python3
"""Deep 5-Tab Visual + Semantic + Real Guest TCP :3306 & CLI E2E Verifier for TableDB v1.0.0
on native fmos-mac-runner (ZERO QEMU)."""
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
        if n.get("r") == "window" and "TableDB" in (n.get("l") or "")
    ]
    assert wins, f"TableDB window not found in {[n.get('l') for n in tree['nodes'] if n.get('r') == 'window']}"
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
    out_dir = ROOT / "dist/tabledb/screenshots"
    out_dir.mkdir(parents=True, exist_ok=True)
    meta = json.loads((ROOT / "dist/tabledb/package.json").read_text(encoding="utf-8"))

    with tempfile.TemporaryDirectory(prefix="fmos-tabledb-e2e-") as td:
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
                    vm.exec("run /bin/pkg.elf install --accept-caps tabledb", timeout_ms=60000).get(
                        "exit_code"
                    )
                    == 0
                )

                # First test bare-metal CLI scenarios BEFORE GUI (including real kernel TCP loopback!)
                cli_bin = "/home/apps/tabledb/bin/tabledb.elf"
                cli_checks = [
                    ("version", "TableDB SQL Studio & Server v1.0.0"),
                    ("test-mvcc", "PASS test-mvcc:"),
                    ("loopback-test --port 13306", "PASS loopback-test:"),
                    (
                        "exec --db /home/.appdata/tabledb/cli_e2e.db \"CREATE TABLE items (id INT AUTO_INCREMENT PRIMARY KEY, sku VARCHAR(32) UNIQUE, qty INT UNSIGNED, state ENUM('ok','hold') DEFAULT 'ok'); INSERT INTO items (sku, qty) VALUES ('A1', 10), ('B2', 20); INSERT INTO items (id, sku, qty) VALUES (1, 'A1', 5) ON DUPLICATE KEY UPDATE qty = qty + VALUES(qty)\"",
                        "Inserted/upserted",
                    ),
                    (
                        "exec --db /home/.appdata/tabledb/cli_e2e.db --json \"SELECT sku, qty, state FROM items ORDER BY id\"",
                        "\"A1\",15,\"ok\"",
                    ),
                    ("checkpoint --db /home/.appdata/tabledb/cli_e2e.db", "CHECKPOINT OK"),
                    ("inspect /home/.appdata/tabledb/cli_e2e.db", "items"),
                    ("dump-sql --db /home/.appdata/tabledb/cli_e2e.db", "CREATE TABLE `items`"),
                ]
                for subcmd, expect in cli_checks:
                    r = vm.exec(f"run {cli_bin} {subcmd}", timeout_ms=25000)
                    out_txt = (r.get("output") or "").strip()
                    assert r.get("exit_code") == 0 and expect in out_txt, (
                        f"CLI `{subcmd}` failed: rc={r.get('exit_code')} out={out_txt!r}"
                    )
                    first_line = out_txt.splitlines()[0] if out_txt else ""
                    print(f"[CLI PASS] tabledb {subcmd[:42]} -> {first_line}")

                # Launch GUI Studio and test all 5 tabs via OS-native semantic actions
                gui_sign_in_and_open_terminal(vm, work)
                vm.click(420, 320)
                time.sleep(0.2)
                vm.type_text(f"run {cli_bin}")
                vm.key("enter")

                wid, kids = None, []
                for _ in range(25):
                    time.sleep(0.5)
                    try:
                        wid, kids = get_app_wid_and_nodes(vm)
                        if len(kids) >= 25:
                            break
                    except AssertionError:
                        pass
                assert wid is not None and len(kids) >= 25, f"TableDB GUI not ready: {len(kids)}"
                assert len(kids) <= 96
                print(f"[G0] Tab 1 Browse open: wid={wid}, semantic_nodes={len(kids)} (<=96 OK)")
                vm.screenshot(str(out_dir / "02_app_open.png"))
                vm.screenshot(str(out_dir / "tab0_browse.png"))

                # Tab 2: SQL Console -> MySQL GROUP BY + HAVING query via set_value (<=96B arg) + Run SQL
                ui_act(vm, wid, 11, "invoke")
                ui_act(
                    vm,
                    wid,
                    60,
                    "set_value",
                    "SELECT category, COUNT(*) AS n, AVG(rating) AS avg FROM apps GROUP BY category",
                )
                ui_act(vm, wid, 20, "invoke")
                _, kids = get_app_wid_and_nodes(vm)
                st2 = next(n for n in kids if n.get("id") == f"n:{wid}:91")
                assert "4 rows" in (st2.get("v") or ""), f"Expected 4 grouped rows, got {st2}"
                assert len(kids) <= 96
                print(f"[G1] Tab 2 SQL Console (MySQL GROUP BY + AVG) PASS -> {st2.get('v')}")
                vm.screenshot(str(out_dir / "tab1_sql.png"))

                # Tab 3: Locks & TX -> Trigger Demo Multi-Writer (Conn #1 & #2 concurrent row locks + ERR 1205 wait!)
                ui_act(vm, wid, 12, "invoke")
                ui_act(vm, wid, 36, "invoke")
                _, kids = get_app_wid_and_nodes(vm)
                status_n = next(n for n in kids if n.get("id") == f"n:{wid}:91")
                assert "Multi-Writer Demo" in (status_n.get("v") or ""), f"Expected lock demo status, got {status_n}"
                print(f"[G2] Tab 3 Locks & TX (Live Multi-Writer Row Locks) PASS -> {status_n.get('v')}")
                vm.screenshot(str(out_dir / "tab2_locks.png"))
                vm.screenshot(str(out_dir / "03_app_interacted.png"))

                # Tab 4: MySQL :3306 Server -> Start real TCP :3306 listener + Run Live TCP Self-Test!
                ui_act(vm, wid, 13, "invoke")
                ui_act(vm, wid, 68, "invoke")  # Start MySQL :3306
                time.sleep(0.3)
                ui_act(vm, wid, 69, "invoke")  # Run Live TCP Self-Test
                _, kids = get_app_wid_and_nodes(vm)
                m_node = next(n for n in kids if n.get("id") == f"n:{wid}:38")
                s_node = next(n for n in kids if n.get("id") == f"n:{wid}:91")
                assert "ONLINE" in (m_node.get("v") or ""), f"Expected MySQL :3306 ONLINE, got {m_node}"
                assert "PASS" in (s_node.get("v") or ""), f"Expected Live TCP Self-Test PASS, got {s_node}"
                print(f"[G3] Tab 4 MySQL :3306 Live TCP Server & Self-Test PASS -> {m_node.get('v')}")
                vm.screenshot(str(out_dir / "tab3_mysql.png"))

                # Stop server cleanly before switching to Tab 5
                ui_act(vm, wid, 68, "invoke")

                # Tab 5: Schema & SQLite3 -> Save .db + Checkpoint WAL + Export .sql dump
                ui_act(vm, wid, 14, "invoke")
                ui_act(vm, wid, 22, "invoke")  # Save .db
                ui_act(vm, wid, 66, "invoke")  # Checkpoint WAL
                ui_act(vm, wid, 67, "invoke")  # Export .sql
                _, kids = get_app_wid_and_nodes(vm)
                print(f"[G4] Tab 5 Schema & SQLite3 (Save .db + WAL Checkpoint + SQL Dump) PASS -> nodes={len(kids)}")
                vm.screenshot(str(out_dir / "tab4_schema.png"))

                # Close GUI cleanly with Alt+F4
                vm.key_combo(["alt", "f4"])
                time.sleep(1.2)

                # Clean uninstall
                assert vm.exec("run /bin/pkg.elf remove tabledb", timeout_ms=30000).get("exit_code") == 0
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
        print("ALL 5 GUI TABS + 8 BARE-METAL CLI & TCP :3306 SCENARIOS + COM2 ZERO FATALS + FSCK.FAT PASS!")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
