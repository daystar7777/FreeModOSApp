"""Dynamic workflow: Parallel subsession QA + OS-Native Semantic UI + Human/LLM Usability upgrade
across FreeModOS App Store apps with a strictly bounded 4-slot live QEMU verification pool.

Run via `run_workflow(ScriptPath=...)`.
Args:
  - app_ids: list[str] (apps to process in this wave)
  - max_iters: int (goal-loop max iterations per app; default: 3)
  - qemu_concurrency: int (max concurrent QEMU VMs; default: 4)
  - version: str (target package version for Track B upgrades; default: "0.2.0")
  - min_semantic_nodes: int (default: 5)
"""
import asyncio
import json
import time
from pathlib import Path

ROOT = Path("/Users/exa/work/FreeModOS/appstore-apps")
SDK = Path("/Users/exa/work/FreeModOS/appstore-sdk")
PYTHON = str(ROOT / ".venv/bin/python")
MANIFEST = json.loads((ROOT / "apps_manifest.json").read_text(encoding="utf-8"))

req_ids = list(args.get("app_ids") or [])
MAX_ITERS = int(args.get("max_iters") or 3)
QEMU_SLOTS = int(args.get("qemu_concurrency") or 4)
TARGET_VERSION = str(args.get("version") or "0.2.0")
MIN_SEM_NODES = int(args.get("min_semantic_nodes") or 5)

BY_ID = {a["id"]: a for a in MANIFEST["apps"]}
APPS = [BY_ID[aid] for aid in req_ids] if req_ids else [a for a in MANIFEST["apps"] if a["track"] == "B"]
qemu_sem = asyncio.Semaphore(QEMU_SLOTS)

BUILD_SCHEMA = {
    "type": "object",
    "properties": {
        "ready_for_qemu": {"type": "boolean"},
        "version": {"type": "string"},
        "host_tests_passed": {"type": "integer"},
        "semantic_nodes_designed": {"type": "integer"},
        "ux_improvements": {"type": "array", "items": {"type": "string"}},
        "semantic_act_hint": {"type": "string"},
        "interact_keys": {"type": "string"},
        "summary": {"type": "string"},
        "blocker": {"type": "string"},
    },
    "required": ["ready_for_qemu", "summary", "blocker"],
}

QA_REVIEW_SCHEMA = {
    "type": "object",
    "properties": {
        "qa_passed": {"type": "boolean"},
        "rebuilt_fmp": {"type": "boolean"},
        "semantic_nodes_live": {"type": "integer"},
        "ui_act_verified": {"type": "boolean"},
        "visual_notes": {"type": "string"},
        "ux_summary": {"type": "string"},
        "blocker": {"type": "string"},
    },
    "required": ["qa_passed", "rebuilt_fmp", "visual_notes", "blocker"],
}


async def run_qemu_semantic_qa(app_id: str, sem_hint: str = "", interact_keys: str = "", launch_wait: float = 24.0) -> dict:
    cmd = [
        PYTHON,
        str(ROOT / "tools/verify_app_qemu.py"),
        "--app",
        app_id,
        "--launch-wait",
        str(max(16.0, min(40.0, float(launch_wait)))),
        "--require-semantic",
        "--min-semantic-nodes",
        str(MIN_SEM_NODES),
    ]
    if sem_hint:
        cmd += ["--semantic-act-hint", sem_hint]
    # Keep interact_keys strictly alphanumeric/space (QMP keymap safe)
    if interact_keys:
        clean_k = "".join(ch for ch in interact_keys if ch.isalnum() or ch in " .-")[:32]
        if clean_k and "+" not in interact_keys and "," not in interact_keys:
            cmd += ["--interact-keys", clean_k]
    async with qemu_sem:
        log(f"[QEMU-SEM-START] {app_id} (slots={QEMU_SLOTS})")
        proc = await asyncio.create_subprocess_exec(
            *cmd,
            stdout=asyncio.subprocess.PIPE,
            stderr=asyncio.subprocess.STDOUT,
            cwd=str(ROOT),
        )
        try:
            stdout, _ = await asyncio.wait_for(proc.communicate(), timeout=300.0)
        except asyncio.TimeoutError:
            proc.kill()
            await proc.wait()
            log(f"[QEMU-SEM-TIMEOUT] {app_id}")
            return {"passed": False, "error": "QEMU QA timed out after 300s", "steps": {}, "semantic": {}}
        out_txt = (stdout or b"").decode("utf-8", errors="replace").strip()
        tail = out_txt.splitlines()[-1] if out_txt else ""
        log(f"[QEMU-SEM-DONE] {app_id} rc={proc.returncode} | {tail}")
    rep_path = ROOT / "dist" / app_id / "verify_report.json"
    if rep_path.is_file():
        return json.loads(rep_path.read_text(encoding="utf-8"))
    return {"passed": False, "error": f"Missing verify_report.json (rc={proc.returncode}): {out_txt[-400:]}", "steps": {}, "semantic": {}}


def make_track_b_qa_prompt(app: dict) -> str:
    aid = app["id"]
    return f"""Goal: Perform full Human + LLM QA, add complete FreeModOS OS-Native Semantic UI support, and polish usability for native `uitk` Rust app `{app['name']}` (id=`{aid}`).

STRICT ISOLATION RULES:
- Work ONLY inside `/Users/exa/work/FreeModOS/appstore-apps/crates/{aid}/` and `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/`.
- NEVER edit `/Users/exa/work/FreeModOS/appstore-apps/shared/app-semantic`, `/Users/exa/work/FreeModOS/appstore-sdk`, `/Users/exa/work/FreeModOS/FreeModOS`, or ANY other app's crate/dist!
- NEVER launch QEMU yourself — the orchestrator runs live QEMU Semantic QA in its 4-slot pool after you finish building!
- NEVER create or leave any temporary large files or `.img` files!

Shared Semantic Helper (`app-semantic`):
- Add `app-semantic = {{ path = "../../shared/app-semantic" }}` under `[dependencies]` (NOT target-only! It compiles on BOTH host `cargo test` AND `x86_64-unknown-none`) in `crates/{aid}/Cargo.toml`.
- Read `/Users/exa/work/FreeModOS/appstore-apps/shared/app-semantic/src/lib.rs` first to see the exact API (`SemanticTree`, `SemanticAction`, `SemanticOutcome`, `is_alt_f4`, `dispatch_semantic_act`, `tree.commit_if_changed(&mut client, &win, &mut semantic_hash)`, `tree.assert_valid(WIN_W, WIN_H)`).
- Key constraints enforced by `compsrv` and `app-semantic`:
  - Up to `96` nodes per window (`id != 0`, unique IDs, all rects strictly inside `0..WIN_W` x `0..WIN_H` with positive width & height).
  - Every interactive node (`button`, `tab`, `textbox`, `checkbox`, `list_item`, `menu_item`, `document`, `link`, `password`) MUST have a clear, descriptive, unique non-empty label (<= 64 bytes UTF-8).
  - NEVER leak passwords/API keys/tokens: use `tree.password(...)` for any sensitive/key/token/password input (forces `ST_SECRET` and empty value!).
  - Expose key readable outputs/status/results via `tree.label_val(...)` / `tree.document(...)` / `tree.panel(...)` (values <= 96 bytes UTF-8) so an LLM can read computed results, selected item content, scores/board state, diagnostics, or status directly from `fmos-bus ui-tree` WITHOUT needing Vision screenshots!

Exact QA & Implementation Steps for Turn 1:
1. **Visual & Code QA Audit**:
   - Read `/Users/exa/work/FreeModOS/appstore-apps/shared/app-semantic/src/lib.rs`.
   - Visually inspect `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/screenshots/02_app_open.png` and `03_app_interacted.png` via `read_file` to catch any visual/clipping/overlap/contrast/readability issues!
   - Inspect all Rust source files in `/Users/exa/work/FreeModOS/appstore-apps/crates/{aid}/src/`.
2. **Add Full Semantic UI + Direct `OP_SEMANTIC_ACT` Support**:
   - Design stable, readable `node_id` constants (e.g., `10..29` tabs/nav, `30..59` toolbar/action buttons & checkboxes, `60..79` textboxes/inputs, `80..119` visible list/grid items, `120..139` output/result/status readouts).
   - Implement a pure host-testable `build_semantic_tree(...) -> SemanticTree` using the exact window-local `Rect`s painted by the app's layout.
   - Implement `handle_semantic_act(..., node_id: u32, action: SemanticAction<'_>) -> SemanticOutcome` supporting:
     - `SemanticAction::Invoke` (activate buttons, tabs, list items, presets, actions)
     - `SemanticAction::SetValue(text)` (directly set textboxes/search/filter/input fields and trigger re-evaluation!)
     - `SemanticAction::Toggle` (toggle checkboxes, switches, modes, pins)
     - `SemanticAction::Select` (select tabs, list items, cells, presets)
     - `SemanticAction::Focus` (focus textboxes/panes)
   - In `src/main.rs` bare-metal event loop:
     - Handle `UiEvent::SemanticAct(act)` via `app_semantic::dispatch_semantic_act(act, &win, &mut client, |nid, action| ...)` -> if it returns `true`, set `redraw = true` and persist if dirty!
     - After every redraw AND whenever `(win.x, win.y)` changes (window drag!), call `build_semantic_tree(...).commit_if_changed(&mut client, &win, &mut semantic_hash)` so desktop coordinates stay 100% synced!
     - Ensure `app_semantic::is_alt_f4(k.vk, k.modifiers)` cleanly destroys the window and returns `0`!
3. **Human + LLM Usability Improvements** (fix real gaps found in your QA audit):
   - Fix any visual clipping, text overflow, unclear labels, or dead buttons found in screenshots/code.
   - Ensure full keyboard usability: `Tab` focus switching, `Ctrl+F` search focus (where applicable), `Ctrl+S` save (where applicable), `Esc` cancel/clear overlay or search, arrow keys in lists, `Enter` submit/activate, `Alt+F4` close.
   - Ensure clear visual focus indication on the active input/control and helpful status bar messages reflecting the last action (also mirrored into a semantic `Status` node!).
   - Keep zero floating-point in GUI painting if clippy denies it; zero panics (`no unwrap()` on user input or syscalls).
4. **Host Unit Tests + Bare-Metal Build + Package `v{TARGET_VERSION}`**:
   - Add host unit tests verifying:
     - `tree.assert_valid(WIN_W, WIN_H)` on default and alternate states
     - `handle_semantic_act` succeeds (`SemanticOutcome::Ok`) for at least one `Invoke`, one `Select` or `Toggle`, one `SetValue` or `Focus`, and returns `SemanticOutcome::NotFound` for an unknown ID `999999`!
   - Update `version = "{TARGET_VERSION}"` in `crates/{aid}/Cargo.toml`.
   - Build and package (ALWAYS set these exact env vars):
     ```bash
     export PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH"
     export CARGO_TARGET_DIR="/Users/exa/work/FreeModOS/appstore-sdk/build/cargo"
     export CARGO_BUILD_JOBS=4
     cd /Users/exa/work/FreeModOS/appstore-apps/crates/{aid}
     cargo test && \\
     cargo build --release --target x86_64-unknown-none && \\
     /Users/exa/work/FreeModOS/appstore-apps/.venv/bin/python \\
       /Users/exa/work/FreeModOS/appstore-apps/tools/build_fmp.py \\
       --id {aid} --version {TARGET_VERSION} \\
       --notes "v{TARGET_VERSION}: Full OS-native Semantic UI + OP_SEMANTIC_ACT + Human/LLM QA usability upgrades" \\
       --elf "/Users/exa/work/FreeModOS/appstore-sdk/build/cargo/x86_64-unknown-none/release/{aid}"
     ```
5. Call `finish` with `ready_for_qemu: true`, `host_tests_passed`, `semantic_nodes_designed`, `ux_improvements`, and an optional safe `semantic_act_hint` (label substring of a great interactive button/tab to test via `ui-act`).
"""


async def run_app_goal_loop(app: dict) -> dict:
    aid = app["id"]
    t0 = time.monotonic()
    dev = agent(
        make_track_b_qa_prompt(app),
        role=f"QA+Sem {aid}",
        model="inherit",
    )
    history = []
    final_res = {
        "id": aid,
        "track": app["track"],
        "passed": False,
        "version": TARGET_VERSION,
        "iters": 0,
        "semantic_nodes": 0,
        "ui_act_ok": False,
        "ux_improvements": [],
        "error": "",
    }
    try:
        b = await dev(
            f"Begin Turn 1: QA audit, full Semantic UI + OP_SEMANTIC_ACT, usability improvements, host tests, bare-metal build, and v{TARGET_VERSION} .fmp packaging for `{aid}`.",
            BUILD_SCHEMA,
        )
        history.append({"iter": 1, "build": b})
        final_res["ux_improvements"] = b.get("ux_improvements") or []
        sem_hint = b.get("semantic_act_hint") or ""
        interact_keys = b.get("interact_keys") or ""

        if not b.get("ready_for_qemu"):
            final_res["error"] = b.get("blocker") or b.get("summary") or "not ready for QEMU"
            return final_res

        for it in range(1, MAX_ITERS + 1):
            final_res["iters"] = it
            q = await run_qemu_semantic_qa(aid, sem_hint=sem_hint, interact_keys=interact_keys)
            sem = q.get("semantic") or {}
            final_res["semantic_nodes"] = int(sem.get("child_count") or 0)
            final_res["ui_act_ok"] = bool((sem.get("ui_act") or {}).get("ok"))

            review_prompt = f"""Live QEMU Semantic QA Run #{it} for `{aid}` finished!

Result summary:
```json
{json.dumps({"passed": q.get("passed"), "error": q.get("error"), "steps": q.get("steps"), "semantic": sem, "diagnostics": q.get("diagnostics")}, indent=2, ensure_ascii=False)}
```

MANDATORY VERIFICATION STEPS:
1. Read `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/semantic_tree.json` (if present) and visually inspect BOTH `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/screenshots/02_app_open.png` and `03_app_interacted.png` via `read_file`!
2. Verify:
   - App renders cleanly with crisp layout, zero clipping/overlap, high contrast, and clear visual feedback after interaction.
   - `semantic.child_count >= {MIN_SEM_NODES}`, `semantic.interactive_count >= 1`, `semantic.secret_leaks == 0`, AND `semantic.ui_act.ok == true`!
   - All labels in `semantic_tree.json` are clear, unique, descriptive, and useful for an LLM agent.
3. If EVERYTHING passes cleanly (`passed == true`, semantic + `ui_act` OK, visual QA crisp):
   - Call `finish` with `qa_passed: true`, `rebuilt_fmp: false`, concise `visual_notes` and `ux_summary`, `blocker: ""`.
4. If ANYTHING failed OR you spot a visual/semantic/UX defect:
   - Fix the exact issue inside `crates/{aid}/`, re-run `cargo test`, rebuild `x86_64-unknown-none`, repackage `v{TARGET_VERSION}` `.fmp` with `build_fmp.py`, and call `finish` with `qa_passed: false`, `rebuilt_fmp: true`, describing your fix!
"""
            rev = await dev(review_prompt, QA_REVIEW_SCHEMA)
            history.append({"iter": it, "qemu_passed": q.get("passed"), "semantic": sem, "review": rev})
            if rev.get("qa_passed") and q.get("passed") and sem.get("ok"):
                final_res["passed"] = True
                final_res["visual_notes"] = rev.get("visual_notes", "")
                final_res["ux_summary"] = rev.get("ux_summary", "")
                break
            if not rev.get("rebuilt_fmp"):
                final_res["error"] = rev.get("blocker") or q.get("error") or rev.get("visual_notes") or "QA failed"
                break
    except Exception as exc:
        final_res["error"] = f"{type(exc).__name__}: {exc}"
    finally:
        del dev
        final_res["duration_s"] = round(time.monotonic() - t0, 1)
    log(
        f"[APP-FINAL] {aid:14s} passed={final_res['passed']} sem_nodes={final_res['semantic_nodes']} "
        f"ui_act={final_res['ui_act_ok']} iters={final_res['iters']} ({final_res['duration_s']}s) {final_res['error']}"
    )
    return final_res


phase(f"QA + Semantic UI Upgrade Wave ({len(APPS)} apps, QEMU pool={QEMU_SLOTS})")
log(f"Apps: {[a['id'] for a in APPS]}")
results = await parallel(APPS, run_app_goal_loop)

passed = [r for r in results if r["passed"]]
failed = [r for r in results if not r["passed"]]
summary = {
    "wave_apps": [a["id"] for a in APPS],
    "total": len(results),
    "passed": len(passed),
    "failed": len(failed),
    "results": results,
}
out_name = args.get("summary_file") or "qa_semantic_wave_summary.json"
out_path = ROOT / "dist" / out_name
out_path.write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
log(f"Wave complete: {len(passed)}/{len(results)} PASS -> {out_path}")
print(json.dumps(summary, indent=2, ensure_ascii=False))
