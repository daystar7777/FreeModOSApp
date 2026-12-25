"""Dynamic workflow: Parallel subsession QA + Usability & Semantic Verification for Track A Win32 PE apps.

Each agent unpacks its existing `.fmp` into `track_a/<id>/stage/` (via `fmpkg`), inspects
screenshots + `semantic_tree.json` + `verify_report.json`, fixes real Human/LLM UX issues
(first-run modal configs, clean defaults, starter files, launcher args, visual clipping),
repacks via `build_fmp.py`, and iterates against the 4-slot live QEMU Semantic QA pool!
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

BY_ID = {a["id"]: a for a in MANIFEST["apps"]}
APPS = [BY_ID[aid] for aid in req_ids] if req_ids else [a for a in MANIFEST["apps"] if a["track"] == "A"]
qemu_sem = asyncio.Semaphore(QEMU_SLOTS)

APP_GUIDANCE = {
    "keepassxc": (
        "Pre-seed portable `keepassxc.ini` inside `stage/` (next to `keepassxc.exe`, AND check KeePassXC portable config path "
        "`keepassxc.ini` with `[General]\\nConfigVersion=2\\nUpdateCheckMessageShown=true\\nRememberLastDatabases=false\\n[GUI]\\nCheckForUpdates=false\\nShowToolbar=true\\n`) "
        "so KeePassXC skips the first-run '시작할 때 업데이트를 확인하시겠습니까?' modal dialog and opens directly to the clean vault home screen with 25+ UIA nodes & ui_act=True."
    ),
    "speedcrunch": (
        "Pre-seed portable `SpeedCrunch.ini` inside `stage/` (next to `speedcrunch.exe`, and check exact SpeedCrunch QSettings keys: "
        "`[General]\\nVersion=0.12\\nLanguage=C\\n[Display]\\nRadixCharacter=.\\nFormat=g\\n[Layout]\\nKeypadVisible=true\\nHistoryDockVisible=true\\n`) "
        "so SpeedCrunch skips the first-run '숫자 형식' modal dialog and lands directly on the live calculator with 45+ UIA nodes & ui_act=True!"
    ),
    "qview": (
        "Eliminate qView's first-run '환영문구' modal and empty black canvas: bundle a crisp high-contrast starter PNG image "
        "`welcome.png` (e.g. 640x420 FreeModOS qView quick-start/shortcuts card generated with Python) in `stage/`, pass "
        "`--args \"/home/apps/qview/app/welcome.png\"` to `build_fmp.py`, AND check if qView supports portable `qview.ini` / `options` "
        "to suppress the welcome dialog (`firstlaunch=false`, `menubarvisible=true` or `updatenotifications=false`). Verify live in QEMU that qView shows real content + UIA semantic nodes & ui_act=True!"
    ),
    "sumatrapdf": (
        "Fix SumatraPDF's black custom tabbar area and maximize usability: add a clean `SumatraPDF-settings.txt` next to `sumatrapdf-3.6.1-64.exe` "
        "with `UseTabs = false`, `ShowMenubar = true`, `ShowToolbar = true`, `ShowToc = false`, `CheckForUpdates = false`, AND optionally bundle a clean minimal 1-page `welcome.pdf` "
        "(or keep clean start screen if better) so the top header is crisp without black CSD overdraw and all Win32 menu/toolbar/search semantic nodes + ui_act=True pass!"
    ),
    "notepadpp": (
        "Investigate why Notepad++ painted solid black (`colors=1`) despite having 64 semantic nodes & ui_act=True: "
        "unpack existing `.fmp`, inspect `config.xml` / `doLocalConf.xml` / `stylers.xml` / `verify_com2.log`! "
        "Try configuring portable `config.xml` (`DarkMode enable=\"no\"`, `directWrite=\"0\"` / `DirectWriteTechnology=0`, `ScintillaPrimaryView` light theme, `noTabbar=\"no\"`, `menuBar=\"show\"`) "
        "and bundling a starter `welcome.txt` passed via `--args \"C:\\\\home\\\\apps\\\\notepadpp\\\\app\\\\welcome.txt\"`! "
        "Check live QEMU screenshots to confirm visible painted UI (or diagnose the exact Win32/Scintilla cause honestly!)."
    ),
    "sevenzip": (
        "7-Zip now renders its ListView + statusbar (`colors=18`, 24 semantic nodes, ui_act=True)! "
        "Improve out-of-the-box usability by passing `--args \"C:\\\\home\\\\\"` to `build_fmp.py` so 7-Zip opens directly into `/home` showing real files instead of empty Root/'컴퓨터', "
        "and verify crisp visual rendering + 24+ semantic nodes + ui_act=True in live QEMU!"
    ),
    "winmerge": (
        "WinMerge currently opens to an empty white MDI workspace (`colors=5`, 4 semantic nodes) when launched with no arguments. "
        "Improve out-of-the-box usability: bundle two clean starter comparison files `sample_left.txt` and `sample_right.txt` inside `stage/`, "
        "and pass `--args \"/e /u /wl /wr C:\\\\home\\\\apps\\\\winmerge\\\\app\\\\sample_left.txt C:\\\\home\\\\apps\\\\winmerge\\\\app\\\\sample_right.txt\"` "
        "(or check `WinMergeU.exe` flags) so WinMerge opens directly into an active diff/workspace view with richer semantic controls & ui_act=True!"
    ),
    "windirstat": (
        "WinDirStat now renders BOTH its upper file/extension ListViews AND lower cushion treemap (`colors=137`, 45 semantic nodes, ui_act=True)! "
        "Audit the new screenshots (`02_app_open.png`, `03_app_interacted.png`) and `semantic_tree.json` to confirm subitems, treemap, and semantic actions work cleanly without defects."
    ),
    "sqlitebrowser": (
        "DB Browser for SQLite renders crisply with 122 Qt UIA semantic nodes! Verify a real `QPushButton` (`적용` or `새 데이터베이스`) works with direct `ui-act` (`semantic_act_hint: '적용'`), "
        "and inspect both screenshots & `semantic_tree.json` for any usability/modal polish needed."
    ),
    "puzzles": (
        "Portable Puzzles (Solo) renders a crisp playable Sudoku grid with 25 Win32 MenuBar semantic nodes (`Game > New`, `Game > Solve`, `Game > Undo`, etc.) and `ui_act=True`! "
        "Inspect both screenshots (`02_app_open.png`, `03_app_interacted.png` proving `Game > New` generated a new board!) and `semantic_tree.json` to verify full Human+LLM usability."
    ),
    "mdok": (
        "mdok renders crisply with 76 Win32 semantic nodes, `mdok-mcp.exe`, and `ui_act=True` switching directly into live Markdown split editor (`편집`)! "
        "Inspect both screenshots and `semantic_tree.json`, verify clean usability and zero defects."
    ),
}

PREP_SCHEMA = {
    "type": "object",
    "properties": {
        "ready_for_qemu": {"type": "boolean"},
        "repacked_fmp": {"type": "boolean"},
        "semantic_act_hint": {"type": "string"},
        "changes": {"type": "array", "items": {"type": "string"}},
        "summary": {"type": "string"},
        "blocker": {"type": "string"},
    },
    "required": ["ready_for_qemu", "repacked_fmp", "summary", "blocker"],
}

REVIEW_SCHEMA = {
    "type": "object",
    "properties": {
        "qa_passed": {"type": "boolean"},
        "repacked_fmp": {"type": "boolean"},
        "semantic_nodes_live": {"type": "integer"},
        "ui_act_verified": {"type": "boolean"},
        "visual_notes": {"type": "string"},
        "ux_summary": {"type": "string"},
        "blocker": {"type": "string"},
    },
    "required": ["qa_passed", "repacked_fmp", "visual_notes", "blocker"],
}


async def run_qemu_track_a(aid: str, sem_hint: str = "") -> dict:
    cmd = [
        PYTHON,
        str(ROOT / "tools/verify_app_qemu.py"),
        "--app",
        aid,
        "--launch-wait",
        "28",
        "--require-semantic",
        "--min-semantic-nodes",
        "3",
    ]
    if sem_hint:
        cmd += ["--semantic-act-hint", sem_hint]
    async with qemu_sem:
        log(f"[QEMU-A-START] {aid} (slots={QEMU_SLOTS})")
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
            log(f"[QEMU-A-TIMEOUT] {aid}")
            return {"passed": False, "error": "QEMU timed out after 300s", "steps": {}, "semantic": {}}
        out_txt = (stdout or b"").decode("utf-8", errors="replace").strip()
        tail = out_txt.splitlines()[-1] if out_txt else ""
        log(f"[QEMU-A-DONE] {aid} rc={proc.returncode} | {tail}")
    rep_path = ROOT / "dist" / aid / "verify_report.json"
    if rep_path.is_file():
        return json.loads(rep_path.read_text(encoding="utf-8"))
    return {"passed": False, "error": f"No verify_report.json (rc={proc.returncode})", "steps": {}, "semantic": {}}


def make_track_a_qa_prompt(app: dict) -> str:
    aid = app["id"]
    guide = APP_GUIDANCE.get(aid, "Perform full visual + semantic + usability QA and fix any modal/config defects.")
    return f"""Goal: Perform thorough Human + LLM QA, polish usability, and verify OS-native Semantic UI support for Track A Win32 PE package `{app['name']}` (id=`{aid}`).

STRICT ISOLATION RULES:
- Work ONLY inside `/Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/` and `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/`.
- NEVER edit `/Users/exa/work/FreeModOS/appstore-sdk`, `/Users/exa/work/FreeModOS/FreeModOS`, `/Users/exa/work/FreeModOS/appstore-apps/crates/*`, or any other app!
- NEVER run QEMU yourself — the workflow orchestrator runs live QEMU Semantic QA in its 4-slot pool!
- Clean up `/Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/stage/` AFTER repacking `.fmp` (so no duplicate binaries stay on disk!).

Specific QA & Usability Target for `{aid}`:
{guide}

How to unpack & repack a Track A `.fmp` cleanly (if you make config/args/starter-file improvements):
1. Inspect existing `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/package.json`, `verify_report.json`, `semantic_tree.json`, and visually inspect `screenshots/02_app_open.png` and `03_app_interacted.png` via `read_file`.
2. If repackaging is needed, extract the existing `.fmp`'s `app/` files into `/Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/stage/` using Python `fmpkg`:
   ```python
   import sys, json
   from pathlib import Path
   sys.path.insert(0, "/Users/exa/work/FreeModOS/appstore-sdk/tools")
   import fmpkg
   pkg = json.loads(Path("/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/package.json").read_text())
   _, files = fmpkg.read_package(Path(pkg["fmp_path"]).read_bytes())
   stage = Path("/Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/stage")
   for rel, data in files:
       if rel.startswith("app/"):
           dst = stage / rel[4:]
           dst.parent.mkdir(parents=True, exist_ok=True)
           dst.write_bytes(data)
   ```
3. Add/edit portable config files or starter files in `stage/` (keep total files <= 250, depth inside `stage/` <= 3, size <= 60 MiB, clean lowercase `fmpkg` paths!).
4. Repack & hybrid-sign with `build_fmp.py` (keep the same upstream `version` from `package.json`, or pass `--args ...` if launcher args changed):
   ```bash
   /Users/exa/work/FreeModOS/appstore-apps/.venv/bin/python /Users/exa/work/FreeModOS/appstore-apps/tools/build_fmp.py \\
     --id {aid} --version <version_from_package_json> \\
     --app-dir /Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/stage \\
     --target-exe <target_exe_from_package_json> \\
     --sanitize-names [--args "<optional_args>"] \\
     --notes "QA + Semantic UI usability polish for FreeModOS"
   ```
5. Remove `/Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/stage/` after `build_fmp.py` succeeds!
6. Call `finish` with `ready_for_qemu: true`, `repacked_fmp`, `semantic_act_hint` (best safe interactive node label to test via `fmos-bus ui-act`), `changes`, and `summary`.
"""


async def run_track_a_goal_loop(app: dict) -> dict:
    aid = app["id"]
    t0 = time.monotonic()
    qa = agent(
        make_track_a_qa_prompt(app),
        role=f"TrackA QA {aid}",
        model="inherit",
    )
    res = {
        "id": aid,
        "track": "A",
        "passed": False,
        "iters": 0,
        "semantic_nodes": 0,
        "ui_act_ok": False,
        "window_colors": 0,
        "changes": [],
        "error": "",
    }
    try:
        p = await qa(
            f"Begin Turn 1: Inspect screenshots, semantic_tree.json, and verify_report.json for `{aid}`. Apply any portable config/modal/starter-file usability improvements and repack `.fmp` if needed.",
            PREP_SCHEMA,
        )
        res["changes"] = p.get("changes") or []
        sem_hint = p.get("semantic_act_hint") or ""
        if not p.get("ready_for_qemu"):
            res["error"] = p.get("blocker") or p.get("summary") or "not ready"
            return res

        for it in range(1, MAX_ITERS + 1):
            res["iters"] = it
            q = await run_qemu_track_a(aid, sem_hint=sem_hint)
            sem = q.get("semantic") or {}
            res["semantic_nodes"] = int(sem.get("child_count") or 0)
            res["ui_act_ok"] = bool((sem.get("ui_act") or {}).get("ok"))
            res["window_colors"] = int(sem.get("window_color_buckets") or 0)

            rev_prompt = f"""Live QEMU Track A Semantic QA Run #{it} for `{aid}` finished!

Result summary:
```json
{json.dumps({"passed": q.get("passed"), "error": q.get("error"), "steps": q.get("steps"), "semantic": sem, "diagnostics": q.get("diagnostics")}, indent=2, ensure_ascii=False)}
```

MANDATORY VERIFICATION STEPS:
1. Read `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/semantic_tree.json` and visually inspect BOTH `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/screenshots/02_app_open.png` and `03_app_interacted.png` via `read_file`!
2. Verify:
   - First-run modal dialogs are eliminated where possible and the main app renders visibly and cleanly.
   - Live semantic tree has real usable nodes (`child_count >= 3`, `interactive_count >= 1`, `secret_leaks == 0`) AND ideally `ui_act.ok == true`!
3. If passing and polished (or if any remaining visual limitation is strictly an upstream Win32 OS limitation outside `appstore-apps` after exhausting config fixes):
   - Call `finish` with `qa_passed: true` (if `q.passed` and semantic tree verified) or `qa_passed: false` (if genuinely broken), `repacked_fmp: false`, detailed honest `visual_notes`, `ux_summary`, and `blocker` (empty if passed, or exact OS blocker if applicable).
4. If you can fix a modal/config/args/visual/semantic-hint defect in `appstore-apps`:
   - Apply the fix, repack `.fmp`, clean up `stage/`, and call `finish` with `qa_passed: false`, `repacked_fmp: true`!
"""
            rev = await qa(rev_prompt, REVIEW_SCHEMA)
            if rev.get("qa_passed") and q.get("passed") and sem.get("ok"):
                res["passed"] = True
                res["visual_notes"] = rev.get("visual_notes", "")
                res["ux_summary"] = rev.get("ux_summary", "")
                res["os_note"] = rev.get("blocker", "")
                break
            if not rev.get("repacked_fmp"):
                res["error"] = rev.get("blocker") or q.get("error") or rev.get("visual_notes") or "QA incomplete"
                res["visual_notes"] = rev.get("visual_notes", "")
                break
    except Exception as exc:
        res["error"] = f"{type(exc).__name__}: {exc}"
    finally:
        del qa
        res["duration_s"] = round(time.monotonic() - t0, 1)
    log(
        f"[TRACK-A-FINAL] {aid:14s} passed={res['passed']} nodes={res['semantic_nodes']} "
        f"ui_act={res['ui_act_ok']} colors={res['window_colors']} iters={res['iters']} ({res['duration_s']}s) {res['error']}"
    )
    return res


phase(f"Track A Win32 QA + Semantic Usability Wave ({len(APPS)} apps, QEMU pool={QEMU_SLOTS})")
log(f"Apps: {[a['id'] for a in APPS]}")
results = await parallel(APPS, run_track_a_goal_loop)

passed = [r for r in results if r["passed"]]
failed = [r for r in results if not r["passed"]]
summary = {
    "wave_apps": [a["id"] for a in APPS],
    "total": len(results),
    "passed": len(passed),
    "failed": len(failed),
    "results": results,
}
out_path = ROOT / "dist/qa_semantic_track_a_summary.json"
out_path.write_text(json.dumps(summary, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
log(f"Track A Wave complete: {len(passed)}/{len(results)} PASS -> {out_path}")
print(json.dumps(summary, indent=2, ensure_ascii=False))
