"""Dynamic workflow: 20 parallel goal-loop app dev/packaging sessions + strictly 4-slot QEMU verification pool.

Run via `run_workflow(ScriptPath=...)`.
Optional Args:
  - app_ids: list[str] (subset of apps to run; default: all 20 from apps_manifest.json)
  - max_iters: int (goal-loop max iterations per app; default: 4)
  - qemu_concurrency: int (max parallel QEMU VMs; default: 4)
"""
import asyncio
import json
import shutil
import time
from pathlib import Path

ROOT = Path("/Users/exa/work/FreeModOS/appstore-apps")
SDK = Path("/Users/exa/work/FreeModOS/appstore-sdk")
PYTHON = str(ROOT / ".venv/bin/python")
MANIFEST = json.loads((ROOT / "apps_manifest.json").read_text(encoding="utf-8"))

req_ids = set(args.get("app_ids") or [])
MAX_ITERS = int(args.get("max_iters") or 4)
QEMU_SLOTS = int(args.get("qemu_concurrency") or 4)

APPS = [a for a in MANIFEST["apps"] if not req_ids or a["id"] in req_ids]
qemu_sem = asyncio.Semaphore(QEMU_SLOTS)

BUILD_SCHEMA = {
    "type": "object",
    "properties": {
        "ready_for_qemu": {"type": "boolean"},
        "version": {"type": "string"},
        "summary": {"type": "string"},
        "interact_click": {"type": "string"},
        "interact_keys": {"type": "string"},
        "launch_wait": {"type": "number"},
        "os_blocker": {"type": "string"},
    },
    "required": ["ready_for_qemu", "summary", "os_blocker"],
}

VISUAL_SCHEMA = {
    "type": "object",
    "properties": {
        "visual_ok": {"type": "boolean"},
        "rebuilt_fmp": {"type": "boolean"},
        "diagnosis": {"type": "string"},
        "os_blocker": {"type": "string"},
    },
    "required": ["visual_ok", "rebuilt_fmp", "diagnosis", "os_blocker"],
}


async def run_qemu_verify(app_id: str, interact_click: str, interact_keys: str, launch_wait: float) -> dict:
    cmd = [
        PYTHON,
        str(ROOT / "tools/verify_app_qemu.py"),
        "--app",
        app_id,
        "--launch-wait",
        str(max(15.0, min(45.0, float(launch_wait or 22.0)))),
        "--interact-click",
        interact_click or "512,340",
    ]
    if interact_keys:
        cmd += ["--interact-keys", interact_keys]
    async with qemu_sem:
        log(f"[QEMU-START] {app_id} (slot acquired, max={QEMU_SLOTS})")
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
            log(f"[QEMU-TIMEOUT] {app_id}")
            return {
                "passed": False,
                "error": "QEMU verification timed out after 300s",
                "steps": {},
                "diagnostics": {},
                "screenshots": {},
            }
        out_txt = (stdout or b"").decode("utf-8", errors="replace").strip()
        log(f"[QEMU-DONE] {app_id} rc={proc.returncode} | {out_txt.splitlines()[-1] if out_txt else ''}")
    rep_path = ROOT / "dist" / app_id / "verify_report.json"
    if rep_path.is_file():
        return json.loads(rep_path.read_text(encoding="utf-8"))
    return {
        "passed": False,
        "error": f"No verify_report.json (rc={proc.returncode}): {out_txt[-500:]}",
        "steps": {},
        "diagnostics": {},
        "screenshots": {},
    }


def make_track_a_prompt(app: dict) -> str:
    aid = app["id"]
    return f"""Goal: Package the open-source Windows application `{app['name']}` (id=`{aid}`) into a verified FreeModOS `.fmp` App Store package and iterate until it passes live QEMU GUI verification.

STRICT ISOLATION RULES:
- Work ONLY inside `/Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/` and `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/`.
- NEVER edit files in `/Users/exa/work/FreeModOS/appstore-sdk` or `/Users/exa/work/FreeModOS/FreeModOS` or any other app's directory!
- NEVER run QEMU yourself — the workflow orchestrator runs QEMU in its 4-slot pool after you finish packaging!

App metadata (`apps_manifest.json`):
- ID: `{aid}`
- Name: `{app['name']}`
- Category: `{app['category']}`
- Capabilities: `{app['caps']}`
- Homepage: `{app['homepage']}`
- License: `{app['license']}`
- Upstream hint: `{app['upstream_hint']}`

Steps for Turn 1:
1. Fetch the official unmodified Windows x64 portable/release archive (or official x86 if no x64 exists) from upstream using `curl -fL` (use GitHub Releases API `https://api.github.com/repos/.../releases/latest` if hosted on GitHub).
2. Extract it into `/Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/stage/` (using `unzip` or `7z x`). Immediately delete the raw downloaded `.zip`/`.exe`/`.msi`/`.7z` installer archive to save disk space!
3. Trim unnecessary bloat (extra non-EN/KO localization files, `.pdb`, docs/chm, uninstallers, updaters) so the staged payload satisfies ALL strict `fmpkg` limits:
   - Total files in `stage/` <= 250 (fmpkg max is 256 including `bin/{aid}.elf`).
   - Max directory depth inside `stage/` <= 3 (because `build_fmp.py` prefixes `app/`, and fmpkg max path depth is 4 segments!). E.g. `stage/platforms/qwindows.dll` -> `app/platforms/qwindows.dll` (3 segments, valid!). Flatten or drop anything 4+ deep!
   - Total package size <= 60 MiB (fmpkg max is 64 MiB).
   - Keep required runtime DLLs (for Qt apps: keep `Qt*Core/Gui/Widgets/...`, `platforms/qwindows.dll`, `styles/`, `imageformats/`, and create `stage/qt.conf` with `[Paths]\nPlugins = .\n` if plugins live in `stage/platforms/`).
   - Include upstream license file + write `stage/notice.txt` containing the upstream project name, exact version, license, and official download/source URL.
   - Note: `build_fmp.py --sanitize-names` lowercases filenames automatically (safe on FAT32 + case-insensitive `peldr`), and replaces spaces/`+` with `_`/`p` — double check that no required DLL filename contains spaces or `+` (standard Windows DLL names are alphanumeric + `_`/`-`/`.`, so lowercasing preserves them!).
4. Run PE import census to record any missing OS exports BEFORE QEMU:
   ```bash
   python3 /Users/exa/work/FreeModOS/appstore-sdk/tools/pe_import_census.py \\
     --repo-root /Users/exa/work/FreeModOS/appstore-sdk \\
     --root /Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/stage \\
     --roots <relative_path_inside_stage_e.g._7zfm.exe> --recursive \\
     --out-tsv /Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/unresolved_imports.tsv || true
   ```
   (Do NOT skip packaging/QEMU even if `pe_import_census` lists unresolved symbols — `peldr` aliases some DLLs at runtime! Always build `.fmp` and let QEMU test it.)
5. Build & hybrid-sign the `.fmp` package:
   ```bash
   /Users/exa/work/FreeModOS/appstore-apps/.venv/bin/python \\
     /Users/exa/work/FreeModOS/appstore-apps/tools/build_fmp.py \\
     --id {aid} \\
     --version <numeric_version_like_24.9.0_or_1.0.0> \\
     --payload-dir /Users/exa/work/FreeModOS/appstore-apps/track_a/{aid}/stage \\
     --target-exe <relative_path_inside_stage_e.g._7zfm.exe> \\
     --sanitize-names \\
     --notes "Packaged official upstream <version> for FreeModOS App Store"
   ```
   (Remember: version MUST be 1..4 dot-separated non-negative integers without leading zeros, e.g. `24.9.0`, NOT `24.09`!)
6. Finish with `ready_for_qemu: true`, `version`, `interact_click` (good x,y coordinate inside the expected window, e.g. `"420,300"`), `interact_keys` (safe optional keystroke or `""`), `launch_wait` (e.g. `22` for Win32 or `30` for Qt), `os_blocker: ""`.
"""


def make_track_b_prompt(app: dict) -> str:
    aid = app["id"]
    return f"""Goal: Design, implement, host-test, compile, and package the FreeModOS native `uitk` Rust desktop application `{app['name']}` (id=`{aid}`) into a verified `.fmp` App Store package, and iterate until it passes live QEMU GUI verification.

STRICT ISOLATION RULES:
- Work ONLY inside `/Users/exa/work/FreeModOS/appstore-apps/crates/{aid}/` and `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/`.
- NEVER edit files in `/Users/exa/work/FreeModOS/appstore-sdk` or `/Users/exa/work/FreeModOS/FreeModOS` or any other app's directory!
- NEVER run QEMU yourself — the workflow orchestrator runs QEMU in its 4-slot pool after you finish packaging!

App specification:
- ID: `{aid}`
- Name: `{app['name']}`
- Category: `{app['category']}`
- Capabilities: `{app['caps']}`
- Summary: `{app['summary']}`
- Description: `{app['description']}`

Steps for Turn 1:
1. FIRST read `/Users/exa/work/FreeModOS/appstore-apps/TRACK_B_GUIDE.md` (and optionally glance at `/Users/exa/work/FreeModOS/appstore-sdk/user/calc/src/main.rs` if you want a live reference).
2. Create `/Users/exa/work/FreeModOS/appstore-apps/crates/{aid}/Cargo.toml`, `src/engine.rs`, and `src/main.rs` (plus additional modules if clean).
   - Make this a REAL, genuinely useful, visually crisp, rich desktop application — NOT a minimal placeholder!
   - Include rich default sample data/presets/starter content so that on first launch the UI immediately looks complete, informative, and interactive.
   - Support BOTH mouse clicks (buttons, tabs, list rows, board/canvas) AND keyboard shortcuts.
   - Persist state safely under `/home/.appdata/{aid}/` using `userlib::syscall` (ignore missing dirs/files cleanly; never panic!).
   - For network apps (`network` in caps), use `fetch::net::NetClient::connect_until(...)` with a 5-second timeout ONLY when the user explicitly clicks a Send/Refresh/Sync button — NEVER block startup on network so offline QEMU runs instantaneously!
   - Window size: 740–840 px wide × 500–580 px tall, positioned at `(90, 55)`, fitting cleanly inside 1024×768.
   - Write at least 6 thorough `#[cfg(test)]` unit tests in `src/engine.rs` covering all core logic.
3. Run host tests AND bare-metal FreeModOS release build (ALWAYS using shared `CARGO_TARGET_DIR`!):
   ```bash
   cd /Users/exa/work/FreeModOS/appstore-apps/crates/{aid} && \\
   PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH" \\
     CARGO_TARGET_DIR="/Users/exa/work/FreeModOS/appstore-sdk/build/cargo" \\
     CARGO_BUILD_JOBS=4 cargo test && \\
   PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH" \\
     CARGO_TARGET_DIR="/Users/exa/work/FreeModOS/appstore-sdk/build/cargo" \\
     CARGO_BUILD_JOBS=4 cargo build --release --target x86_64-unknown-none
   ```
4. Package & hybrid-sign `.fmp`:
   ```bash
   /Users/exa/work/FreeModOS/appstore-apps/.venv/bin/python \\
     /Users/exa/work/FreeModOS/appstore-apps/tools/build_fmp.py \\
     --id {aid} --version 0.1.0 \\
     --elf /Users/exa/work/FreeModOS/appstore-sdk/build/cargo/x86_64-unknown-none/release/{aid} \\
     --notes "Initial native FreeModOS uitk release"
   ```
5. Finish with `ready_for_qemu: true`, `version: "0.1.0"`, `interact_click` (an actual interactive button/tab coordinate on screen = window_x + local_x, window_y + local_y!), `interact_keys` (optional safe lowercase alphanumeric/space text ONLY — never `!` or punctuation — or `""`), `launch_wait: 18`, `os_blocker: ""`.
"""


async def run_app_goal_loop(app: dict) -> dict:
    aid = app["id"]
    track = app["track"]
    t0 = time.monotonic()
    res = {
        "id": aid,
        "track": track,
        "name": app["name"],
        "status": "failed",
        "version": "",
        "iterations": 0,
        "os_blocker": "",
        "summary": "",
        "duration_s": 0.0,
    }
    dev = agent(
        f"You are the dedicated owner of FreeModOS App Store package `{aid}` ({app['name']}, Track {track}). "
        "Work strictly inside your own app directory and dist directory. Never edit appstore-sdk or other apps.",
        role=f"App {aid} (Track {track})",
        workspace="inherit",
        model="inherit",
    )
    try:
        turn1_prompt = make_track_a_prompt(app) if track == "A" else make_track_b_prompt(app)
        build = await dev(turn1_prompt, BUILD_SCHEMA)
        res["version"] = build.get("version") or ""
        res["summary"] = build.get("summary") or ""
        if build.get("os_blocker"):
            res["status"] = "os_blocked"
            res["os_blocker"] = build["os_blocker"]
            log(f"[OS-BLOCKED] {aid}: {res['os_blocker']}")
            return res
        if not build.get("ready_for_qemu"):
            res["status"] = "build_failed"
            log(f"[BUILD-FAIL] {aid}: {res['summary']}")
            return res

        interact_click = build.get("interact_click") or "512,340"
        interact_keys = build.get("interact_keys") or ""
        launch_wait = float(build.get("launch_wait") or (28.0 if track == "A" else 18.0))

        for it in range(1, MAX_ITERS + 1):
            res["iterations"] = it
            qrep = await run_qemu_verify(aid, interact_click, interact_keys, launch_wait)

            if qrep.get("passed"):
                open_png = qrep.get("screenshots", {}).get("open", "")
                int_png = qrep.get("screenshots", {}).get("interacted", "")
                vis_prompt = (
                    f"QEMU verification iteration {it} PASSED automated checks for `{aid}`!\n"
                    f"Steps: {json.dumps(qrep.get('steps', {}))}\n"
                    f"COM2 diagnostics: {json.dumps(qrep.get('diagnostics', {}))}\n\n"
                    f"Inspect the captured screenshots using `read_file`:\n"
                    f"- Open screenshot: `{open_png}`\n"
                    f"- Interacted screenshot: `{int_png}`\n\n"
                    "Verify visually that:\n"
                    "1. The real application window painted cleanly (NOT a blank box, crash error dialog, or raw terminal error).\n"
                    "2. Text/layout/widgets look legible and usable.\n"
                    "If everything looks good, set `visual_ok: true, rebuilt_fmp: false` (and for Track A, delete your temporary `track_a/<id>/stage/` folder now to save disk space!).\n"
                    "If you spot a real UI/packaging bug (like an error popup, missing DLL dialog, garbled layout, or clipped UI), fix it now, rebuild `.fmp` with `build_fmp.py`, and return `visual_ok: false, rebuilt_fmp: true`."
                )
                vis = await dev(vis_prompt, VISUAL_SCHEMA)
                res["summary"] = vis.get("diagnosis") or res["summary"]
                if vis.get("os_blocker"):
                    res["status"] = "os_blocked"
                    res["os_blocker"] = vis["os_blocker"]
                    log(f"[OS-BLOCKED] {aid} (visual): {res['os_blocker']}")
                    return res
                if vis.get("visual_ok"):
                    res["status"] = "passed"
                    log(f"[PASS] {aid} v{res['version']} in {it} iter(s): {res['summary']}")
                    return res
                if not vis.get("rebuilt_fmp"):
                    res["status"] = "visual_failed"
                    log(f"[VIS-FAIL] {aid}: {res['summary']}")
                    return res
                continue

            # QEMU failed -> send exact diagnostics + screenshot + tail of COM2/serial back to dev to fix!
            com2_tail = ""
            com2_file = ROOT / "dist" / aid / "verify_com2.log"
            if com2_file.is_file():
                lines = com2_file.read_text(errors="replace").splitlines()
                com2_tail = "\n".join(lines[-80:])
            serial_tail = ""
            serial_file = ROOT / "dist" / aid / "verify_serial.log"
            if serial_file.is_file():
                lines = serial_file.read_text(errors="replace").splitlines()
                serial_tail = "\n".join(lines[-50:])
            census_tsv = ""
            census_file = ROOT / "dist" / aid / "unresolved_imports.tsv"
            if census_file.is_file():
                clines = census_file.read_text(errors="replace").splitlines()
                census_tsv = "\n".join(clines[:60])
            open_png = str(ROOT / "dist" / aid / "screenshots" / "02_app_open.png")

            fix_prompt = (
                f"QEMU verification iteration {it}/{MAX_ITERS} FAILED for `{aid}`.\n"
                f"Error: {qrep.get('error')}\n"
                f"Steps reached: {json.dumps(qrep.get('steps', {}))}\n"
                f"Diagnostics: {json.dumps(qrep.get('diagnostics', {}))}\n"
                f"Screenshot (if captured, inspect with read_file): `{open_png}`\n\n"
                f"--- Unresolved PE imports (if Track A) ---\n{census_tsv}\n\n"
                f"--- COM2 tail ---\n{com2_tail}\n\n"
                f"--- Serial tail ---\n{serial_tail}\n\n"
                "Diagnose the root cause:\n"
                "- If this is an app bug, packaging/DLL/qt.conf/path issue, launcher arg issue, or layout/timeout issue, FIX IT in your directory, rebuild `.fmp` with `build_fmp.py`, and return `ready_for_qemu: true` (you can adjust `launch_wait`/`interact_click`).\n"
                "- If this is a genuine FreeModOS OS kernel/Win32 DLL missing symbol/bug that CANNOT be fixed inside the app package (do NOT edit appstore-sdk!), set `ready_for_qemu: false` and put the exact DLL name(s), ALL missing export symbols from `unresolved_imports.tsv` + `peldr`, and COM2 error trace in `os_blocker`."
            )
            fix = await dev(fix_prompt, BUILD_SCHEMA)
            res["summary"] = fix.get("summary") or res["summary"]
            if fix.get("version"):
                res["version"] = fix["version"]
            if fix.get("interact_click"):
                interact_click = fix["interact_click"]
            if fix.get("interact_keys") is not None:
                interact_keys = fix["interact_keys"]
            if fix.get("launch_wait"):
                launch_wait = float(fix["launch_wait"])
            if fix.get("os_blocker"):
                res["status"] = "os_blocked"
                res["os_blocker"] = fix["os_blocker"]
                log(f"[OS-BLOCKED] {aid}: {res['os_blocker']}")
                return res
            if not fix.get("ready_for_qemu"):
                res["status"] = "failed"
                log(f"[GIVE-UP] {aid}: {res['summary']}")
                return res

        res["status"] = "max_iters_exceeded"
        log(f"[MAX-ITERS] {aid}: did not pass in {MAX_ITERS} iterations")
        return res
    except BudgetExceeded:
        raise
    except Exception as exc:
        res["status"] = "error"
        res["summary"] = f"{type(exc).__name__}: {exc}"
        log(f"[ERROR] {aid}: {res['summary']}")
        return res
    finally:
        res["duration_s"] = round(time.monotonic() - t0, 1)
        del dev


phase(f"Goal-Loop Dev ({len(APPS)} parallel) + QEMU Verification (max {QEMU_SLOTS} concurrent)")
results = await parallel(APPS, run_app_goal_loop)

summary_name = str(args.get("summary_name") or "workflow_summary.json")
summary_path = ROOT / "dist" / summary_name
summary_path.parent.mkdir(parents=True, exist_ok=True)
summary_path.write_text(json.dumps(results, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

passed = [r for r in results if r["status"] == "passed"]
os_blocked = [r for r in results if r["status"] == "os_blocked"]
failed = [r for r in results if r["status"] not in ("passed", "os_blocked")]
log(f"=== SUMMARY: {len(passed)}/{len(results)} PASSED | {len(os_blocked)} OS_BLOCKED | {len(failed)} FAILED ===")
for r in results:
    log(f"  {r['id']:14s} Track {r['track']} | {r['status']:18s} | iters={r['iterations']} | {r['duration_s']}s | {r['os_blocker'] or r['summary'][:100]}")
print(json.dumps({"passed": len(passed), "os_blocked": len(os_blocked), "failed": len(failed), "results": results}, ensure_ascii=False))
