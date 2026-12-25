"""Parallel 9-agent workflow to build, host-test, cross-compile, and package 9 original MIT
native FreeModOS uitk Rust desktop apps replacing the 9 third-party GPL/LGPL/MPL Track A apps.
"""
import json
from pathlib import Path

ROOT = Path("/Users/exa/work/FreeModOS/appstore-apps")

APPS = [
    {
        "id": "arcbox",
        "name": "ArcBox Archive Manager",
        "window_title": "ArcBox Archive Manager",
        "size": (820, 560),
        "ref_crate": "dualpane",
        "extra_deps": 'miniz_oxide = { version = "0.8.9", default-features = false, features = ["with-alloc"] }',
        "spec": """
Build ArcBox — a native MIT-licensed FreeModOS archive manager (replaces 7-Zip with zero third-party binaries).
Core capabilities (pure no_std + alloc Rust, 100% original):
1. Archive Engine (`src/archive.rs`):
   - Real ZIP reader & writer (Local File Header, Central Directory, EOCD, Store method 0 & Deflate method 8 via `miniz_oxide::inflate` / `miniz_oxide::deflate`, exact IEEE CRC32).
   - Real TAR (USTAR 512-byte header) reader & writer with checksum validation.
   - Real FreeModOS `.fmp` container inspector (magic `FMPK`, manifest + file table + per-file SHA-256 display).
   - Safe extraction path sanitizer (rejects `..`, absolute paths, NUL bytes, path traversal).
   - Built-in sample demo archive in memory on launch (containing `/home/sample.txt`, `README.md`, `notes/changelog.txt`, `config.toml` — plus auto-scans `/home` for real `.zip`, `.tar`, `.fmp` files via `syscall::readdir_ex`!).
2. UI & Usability (`src/ui.rs`, `src/engine.rs`):
   - Left sidebar: Quick Sources (`Demo ZIP`, `Demo TAR`, `/home Files`, `/home/repo .fmp`), Archive Stats card (entry count, raw vs compressed bytes, ratio %, CRC32/SHA-256 status).
   - Top toolbar: `New ZIP`, `Add /home/sample.txt`, `Extract Selected`, `Extract All`, `Verify Integrity`, `Create TAR`, `Refresh /home`.
   - Main table: Name, Type, Size, Packed, Ratio, CRC32/Method columns with row selection, keyboard Up/Down navigation, Enter to preview text content in bottom preview pane!
   - Filter/search textbox + bottom preview/log panel + status bar.
3. OS-Native Semantic UI (`src/semantic.rs`):
   - Expose source tabs, toolbar buttons, search textbox, entry list items, integrity status label, preview panel, and status bar via `app_semantic::SemanticTree`.
   - Support direct `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `SetValue`, `Focus`) for every button, tab, row, and search box!
   - `Alt+F4` clean exit via `app_semantic::is_alt_f4`.
""",
    },
    {
        "id": "docview",
        "name": "DocView Reader",
        "window_title": "DocView Reader",
        "size": (840, 580),
        "ref_crate": "pdfcraft",
        "extra_deps": 'miniz_oxide = { version = "0.8.9", default-features = false, features = ["with-alloc"] }',
        "spec": """
Build DocView — a native MIT-licensed FreeModOS PDF, Markdown & Text Document Reader (replaces SumatraPDF).
Core capabilities (pure no_std + alloc Rust, 100% original):
1. Document & PDF Engine (`src/doc_parse.rs`):
   - Real PDF parser: detects `%PDF-`, extracts catalog/pages/streams (supporting both uncompressed and `/FlateDecode` streams via `miniz_oxide::inflate`), decodes `BT...ET`, `Tj`, `TJ`, `Td`, `T*` text operators into readable pages with page count & metadata (`/Title`, `/Author`).
   - Real Markdown & plain-text paginator: parses headings (`#`, `##`, `###`) into a clickable Table of Contents (Outline), paragraphs, bullet lists, code blocks, and horizontal rules.
   - Built-in multi-page "FreeModOS Welcome & Keyboard Guide" document loaded immediately on launch (3 rich pages with outline headings, code examples, and shortcuts), PLUS `/home` document browser (auto-discovers `.pdf`, `.md`, `.txt` files in `/home` via `syscall::readdir_ex`!).
2. UI & Usability (`src/ui.rs`, `src/engine.rs`):
   - Left sidebar toggle (`Outline` / `Files` / `Bookmarks` tabs) showing clickable headings, `/home` documents, or bookmarked pages.
   - Top toolbar: `Prev Page`, `Next Page`, page indicator (`1 / 3`), `Zoom -`, `Zoom +`, `Bookmark`, `Toggle Outline`, `Theme` (Dark / Paper Light reading mode!), and live `Search` textbox with match counter & `Next Hit`.
   - Main crisp page canvas (crisp paper card or dark card depending on reading theme, crisp typography with `uitk::fonts::draw_text`, highlighted search hits, smooth wheel/PgUp/PgDn/Up/Down scroll).
3. OS-Native Semantic UI (`src/semantic.rs`):
   - Expose sidebar mode tabs, outline/file items, toolbar buttons, paper-theme checkbox/toggle, search textbox, active page `Role::Document` preview, and status bar via `app_semantic::SemanticTree`.
   - Full `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `SetValue`, `Focus`) + `Alt+F4` clean exit!
""",
    },
    {
        "id": "codepad",
        "name": "CodePad Editor",
        "window_title": "CodePad Editor",
        "size": (840, 580),
        "ref_crate": "devkit",
        "extra_deps": "",
        "spec": """
Build CodePad — a native MIT-licensed FreeModOS multi-tab source code editor (replaces Notepad++).
Core capabilities (pure no_std + alloc Rust, 100% original):
1. Editor & Syntax Engine (`src/highlight.rs`, `src/engine.rs`):
   - Multi-tab buffer manager: opens with 3 crisp ready-to-edit tabs (`welcome.rs` with Rust sample code, `notes.md` with Markdown guide, and auto-loads `/home/sample.txt` if present on disk!).
   - Real tokenizer/syntax highlighter for Rust, C/C++, Python, JSON, Markdown, and INI/TOML (distinct colors for keywords, types, strings, numbers, comments, macros/punctuation).
   - Full editing: cursor movement (arrows, Home/End, PgUp/PgDn, mouse click placement), insert/backspace/delete/Enter with auto-indent, Tab -> 4 spaces, multi-level Undo/Redo stack (`Ctrl+Z`/`Ctrl+Y`), Find & Replace bar (`Ctrl+F`, match count, `Find Next`, `Replace`, `Replace All`), Word Wrap toggle, Save to `/home` (`Ctrl+S`), New Tab (`Ctrl+N`), Close Tab, Copy/Paste clipboard (`Ctrl+C`/`Ctrl+V`).
2. UI & Usability (`src/ui.rs`):
   - Top tab bar with active tab accent, dirty dot (`*`), and `+ New` button.
   - Toolbar: `New`, `Open /home`, `Save`, `Undo`, `Redo`, `Find`, `Word Wrap` (checkbox), `Language` cycle (`Rust`/`C`/`JSON`/`MD`/`Plain`).
   - Collapsible Find/Replace bar with `Find` & `Replace` textboxes and `Next` / `Replace` buttons.
   - Crisp syntax-colored code viewport with line-number gutter, active-line highlight, visible blinking/solid cursor bar, and status bar (`Ln X, Col Y | UTF-8 | Lang | Wrap | Saved/Modified`).
3. OS-Native Semantic UI (`src/semantic.rs`):
   - Expose document tabs, toolbar buttons, Word Wrap checkbox, Find/Replace textboxes, active editor `Role::Document` (with bounded safe preview), and status bar via `app_semantic::SemanticTree`.
   - Full `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `SetValue`, `Focus`) + `Alt+F4` clean exit!
""",
    },
    {
        "id": "keyvault",
        "name": "KeyVault Password Manager",
        "window_title": "KeyVault Password Manager",
        "size": (820, 560),
        "ref_crate": "cliptray",
        "extra_deps": "",
        "spec": """
Build KeyVault — a native MIT-licensed FreeModOS offline encrypted password vault (replaces KeePassXC).
SECURITY & ZERO-LEAK REQUIREMENT (CRITICAL!):
- NEVER expose ANY plaintext password, secret, or master passphrase in `SemanticTree` labels or values!
- Every password input MUST use `tree.password(id, rect, label, focused)` (`Role::Password` + `ST_SECRET`, value MUST ALWAYS be empty `""`).
- Detail pane password display MUST be masked (`••••••••••••`) by default and its semantic node MUST NEVER contain the raw password string (even if user toggles Reveal visually on screen, the semantic node MUST keep `ST_SECRET` and empty value `""`!).
- Include dedicated host unit tests proving ZERO secret strings ever appear anywhere in `build_semantic_tree(&state)` across all views (unlocked, revealed, generator, locked)!

Core capabilities (pure no_std + alloc Rust, 100% original):
1. Real Authenticated Vault Crypto (`src/crypto.rs`):
   - Pure Rust SHA-256, HMAC-SHA256, PBKDF2-HMAC-SHA256 (configurable iterations), and ChaCha20 stream cipher (RFC 8439) + Encrypt-then-MAC (`KVLT0001` binary file format persisted to `/home/.appdata/keyvault/vault.kvlt`!).
   - Strong password generator (configurable length 12..32, uppercase, lowercase, digits, symbols checkboxes + entropy bit estimate + kernel CSPRNG `syscall::getrandom32()`).
   - Zero first-run modal blocker! Launches directly into a clean unlocked Demo/Personal Vault (with 4 realistic placeholder entries: `GitHub Dev`, `FreeModOS Store`, `Home Router`, `Work Email` — clearly labeled demo entries) AND a one-click `Lock Vault` button to test locking & unlocking with a master passphrase (default demo passphrase: `freemodos`), plus `Save Vault` (encrypts to disk!).
2. UI & Usability (`src/ui.rs`, `src/engine.rs`):
   - Left sidebar: Categories (`All Items`, `Logins`, `Developer`, `Network`, `Notes`) + `Generator` tab + `Lock Vault` button.
   - Middle list: Search textbox + scrollable credential list (title + username, NO passwords in list).
   - Right inspector: Title, Username (`Copy User`), Password (`••••••••••••`, `Copy Pass`, `Reveal` toggle), URL, Notes, `New Entry`, `Save Vault`, `Delete`.
   - Generator view: generated password preview (masked or visually displayed with strength meter), length `-`/`+`, charset checkboxes (`A-Z`, `a-z`, `0-9`, `!@#`), `Regenerate`, `Copy`.
3. OS-Native Semantic UI (`src/semantic.rs`):
   - Expose category tabs, search textbox, entry list items, buttons (`New Entry`, `Copy User`, `Copy Pass`, `Lock Vault`, `Save Vault`, `Regenerate`), generator checkboxes, password field via `tree.password(...)`, and status bar.
   - Full `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `SetValue`, `Focus`) + `Alt+F4` clean exit!
""",
    },
    {
        "id": "tabledb",
        "name": "TableDB SQL Studio",
        "window_title": "TableDB SQL Studio",
        "size": (840, 580),
        "ref_crate": "sheetlite",
        "extra_deps": "",
        "spec": """
Build TableDB — a native MIT-licensed FreeModOS SQL & Database Studio (replaces DB Browser for SQLite).
Core capabilities (pure no_std + alloc Rust, 100% original):
1. SQL & SQLite3 File Engine (`src/sql.rs`, `src/sqlite_fmt.rs`):
   - Real SQLite3 file format header & page-1 `sqlite_master` schema inspector (detects `"SQLite format 3\0"`, reads page size, encoding, schema version, and extracts `CREATE TABLE` SQL statements from real `.db`/`.sqlite` files in `/home`!).
   - Built-in relational in-memory + CSV/TSV persistent SQL database engine supporting:
     - `CREATE TABLE name (col1, col2, ...)`
     - `INSERT INTO name (...) VALUES (...)`
     - `SELECT cols|*|COUNT(*)|SUM(col)|AVG(col) FROM table [WHERE col op val] [ORDER BY col ASC|DESC] [LIMIT n]`
     - `UPDATE table SET col = val [WHERE ...]`
     - `DELETE FROM table [WHERE ...]`
     - `SHOW TABLES` / `.schema`
   - Preloaded on launch with a clean multi-table workspace (`apps`, `tasks`, `metrics` tables with realistic rows) PLUS CSV export to `/home/.appdata/tabledb/export.csv` and `/home` `.db`/`.csv` scanner!
2. UI & Usability (`src/ui.rs`, `src/engine.rs`):
   - Left sidebar: Database Tables list (`apps`, `tasks`, `metrics`), column schema inspector for selected table, and quick sample SQL presets (`Top Apps`, `Pending Tasks`, `Group Stats`, `Insert Row`).
   - Top mode tabs: `Browse Data` | `Execute SQL` | `Table Schema`.
   - Top toolbar: `Run SQL (Ctrl+Enter)`, `Add Row`, `Export CSV`, `Open /home DB`, `Clear Query`.
   - Main pane: crisp color-coded data grid with column headers, alternating row shading, row selection, SQL query editor box, and execution status (`4 rows in <1 ms`).
3. OS-Native Semantic UI (`src/semantic.rs`):
   - Expose mode tabs, table list items, preset buttons, toolbar buttons, SQL query textbox, result grid rows/summary, and status bar via `app_semantic::SemanticTree`.
   - Full `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `SetValue`, `Focus`) + `Alt+F4` clean exit!
""",
    },
    {
        "id": "diffmerge",
        "name": "DiffMerge Studio",
        "window_title": "DiffMerge Studio",
        "size": (840, 580),
        "ref_crate": "gitdesk",
        "extra_deps": "",
        "spec": """
Build DiffMerge — a native MIT-licensed FreeModOS Visual Diff & Merge Tool (replaces WinMerge).
Core capabilities (pure no_std + alloc Rust, 100% original):
1. Real Myers/LCS Diff & Hunk Merge Engine (`src/diff.rs`):
   - Exact line-level LCS diff computing `Equal`, `Delete` (left-only), `Insert` (right-only), and paired `Modified` rows with intra-line character diff spans!
   - Hunk grouping with `Next Diff` / `Prev Diff` navigation, `Merge Left -> Right`, `Merge Right -> Left`, `Swap Sides`, `Ignore Whitespace` checkbox, and `Unified Patch` (`--- a / +++ b / @@`) generator!
   - On launch: loads `/home/sample.txt` vs `/home/sample2.txt` if BOTH exist on disk (or a rich built-in multi-hunk code comparison preset so launch is immediately vibrant and informative!), plus 3 built-in comparison presets (`Config Diff`, `Rust Refactor`, `/home Samples`) and `Save Merged` to `/home/.appdata/diffmerge/merged.txt`!
2. UI & Usability (`src/ui.rs`, `src/engine.rs`):
   - Top toolbar: View mode tabs (`Side-by-Side` | `Unified Patch`), `Prev Hunk`, `Next Hunk`, `Copy L->R`, `Copy R->L`, `Swap`, `Ignore Space` checkbox, `Load /home`, `Save Right`.
   - Summary bar: `+added`, `-removed`, `~changed`, `=equal` badges + active hunk indicator (`Hunk 1 / 3`).
   - Main pane: synchronized dual-pane side-by-side diff with line numbers, crisp green/red/amber diff tinting, active hunk outline, or unified diff view; Up/Down/PgUp/PgDn scrolling.
3. OS-Native Semantic UI (`src/semantic.rs`):
   - Expose view tabs, preset buttons, hunk navigation & merge buttons, Ignore Whitespace checkbox, hunk list items/document summaries, and status bar via `app_semantic::SemanticTree`.
   - Full `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `Focus`) + `Alt+F4` clean exit!
""",
    },
    {
        "id": "picview",
        "name": "PicView Image Viewer",
        "window_title": "PicView Image Viewer",
        "size": (840, 580),
        "ref_crate": "imgbatch",
        "extra_deps": 'miniz_oxide = { version = "0.8.9", default-features = false, features = ["with-alloc"] }',
        "spec": """
Build PicView — a native MIT-licensed FreeModOS fast image viewer (replaces qView).
Core capabilities (pure no_std + alloc Rust, 100% original):
1. Pure-Rust Multi-Format Image Decoder (`src/decode.rs`):
   - Real PNG decoder (IHDR, IDAT inflate via `miniz_oxide::inflate`, all 5 PNG scanline filters None/Sub/Up/Average/Paeth, color types 0/2/3(PLTE)/4/6, 8-bit).
   - Real BMP decoder (24-bit & 32-bit uncompressed BI_RGB, top-down & bottom-up).
   - Real PPM (P6 binary & P3 ASCII) and TGA (uncompressed 24/32-bit) decoders.
   - Pixel transforms: `Rotate 90° CW`, `Rotate 90° CCW`, `Flip H`, `Flip V`, `Zoom In/Out/Fit/100%` (nearest-neighbor & bilinear), RGB channel histogram calculation!
   - Built-in procedural showcase gallery on launch (3 crisp high-color generated images: `FreeModOS Sunset Landscape`, `Color Calibration Chart`, `Geometric Vector Grid`) PLUS auto-scans `/home` & `/home/apps` icons/images for real `.png`/`.bmp`/`.ppm`/`.tga` files!
2. UI & Usability (`src/ui.rs`, `src/engine.rs`):
   - Top toolbar: `Prev`, `Next`, `Zoom -`, `Fit`, `100%`, `Zoom +`, `Rotate`, `Flip H`, `Flip V`, `Info HUD` checkbox, `Scan /home`.
   - Main dark checkerboard canvas displaying the crisp decoded image centered with mouse drag panning, wheel zoom, and optional translucent Info/Histogram HUD overlay (dimensions, format, zoom %, RGB histogram bars).
   - Bottom filmstrip bar showing clickable gallery thumbnails/pills + status bar.
3. OS-Native Semantic UI (`src/semantic.rs`):
   - Expose toolbar buttons, Info HUD checkbox, gallery image items, active image canvas panel (with dimensions/zoom/format value), and status bar via `app_semantic::SemanticTree`.
   - Full `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `Focus`) + `Alt+F4` clean exit!
""",
    },
    {
        "id": "treemap",
        "name": "TreeMap Disk Analyzer",
        "window_title": "TreeMap Disk Analyzer",
        "size": (840, 580),
        "ref_crate": "diskbench",
        "extra_deps": "",
        "spec": """
Build TreeMap — a native MIT-licensed FreeModOS disk usage & cushion treemap analyzer (replaces WinDirStat).
Core capabilities (pure no_std + alloc Rust, 100% original):
1. Real Directory Scanner & Squarified Treemap Engine (`src/scanner.rs`, `src/layout_tm.rs`):
   - On FreeModOS: recursively scans `/home` (bounded depth <= 6, max 1024 entries, skipping `.` and `..` via `syscall::readdir_ex` + file size via `ent.size` or `open`/`fstat` — fall back cleanly to rich sample tree if `/home` is tiny or in host tests, AND merge real `/home` stats so it ALWAYS shows rich real data on FreeModOS!).
   - Computes exact hierarchical directory totals, percentage share, file counts, extension breakdown (`.elf`, `.fmp`, `.png`, `.txt`, `.log`, `.json`, etc.) with distinct vibrant colors, and Top Largest Files list.
   - Real **squarified treemap layout algorithm** (Bruls-Huizing-van Wijk aspect-ratio optimization) with **3D cushion shading** (smooth bevel/radial highlight per file rectangle!) and click-to-select / double-click or button drill-down + `Up Folder` navigation!
2. UI & Usability (`src/ui.rs`, `src/engine.rs`):
   - Top toolbar: `Rescan /home`, `Up Folder`, `Reset Root`, View tabs (`Treemap + Tree` | `Largest Files` | `Extensions`), `Show Labels` checkbox, `Cushion Shading` checkbox.
   - Upper split: Left = interactive Directory/File Tree with size bar & %; Right = File Extensions color legend table (`Ext`, `Count`, `Size`, `%`).
   - Lower vibrant 3D cushion treemap canvas covering ~45% of window height with crisp folder borders, selected-file highlight border, and hover/selected file path + size in status bar!
3. OS-Native Semantic UI (`src/semantic.rs`):
   - Expose view tabs, toolbar buttons, checkboxes (`Show Labels`, `Cushion Shading`), directory tree list items, extension rows, treemap summary panel, and status bar via `app_semantic::SemanticTree`.
   - Full `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `Focus`) + `Alt+F4` clean exit!
""",
    },
    {
        "id": "scicalc",
        "name": "SciCalc Scientific Calculator",
        "window_title": "SciCalc Scientific Calculator",
        "size": (820, 560),
        "ref_crate": "devkit",
        "extra_deps": 'libm = { version = "0.2.16", default-features = false }',
        "spec": """
Build SciCalc — a native MIT-licensed FreeModOS scientific & programmer calculator (replaces SpeedCrunch).
Core capabilities (pure no_std + alloc Rust, 100% original):
1. Real Expression AST Parser & Evaluator (`src/expr.rs`):
   - Full recursive-descent parser supporting: `+`, `-`, `*`, `/`, `%`, `^` (right-associative power), unary `-`/`+`, parentheses, implicit multiplication (`2*pi`, `3(4+5)`), hex (`0xFF`), binary (`0b1010`), octal (`0o77`), scientific notation (`1.5e-3`).
   - Built-in constants: `pi`, `e`, `tau`, `phi`, `c`, `g`.
   - Built-in functions (via `libm` + integer math): `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`, `sqrt`, `cbrt`, `abs`, `ln`, `log10`, `log2`, `exp`, `floor`, `ceil`, `round`, `fact(n)`, `ncr(n,k)`, `npr(n,k)`, `gcd(a,b)`, `min`, `max`, `pow`.
   - Named variables & assignment (`x = 42`, `r = 5`, `ans` auto-updated on every Enter), Degree/Radian angle mode toggle!
   - Programmer bit-inspector mode: live `HEX`, `DEC`, `OCT`, `BIN` representations + bitwise ops (`&`, `|`, `^`, `<<`, `>>`)!
   - Built-in Unit Converter tab (Length, Mass, Temperature, Data Storage KiB/MiB/GiB, Time).
2. UI & Usability (`src/ui.rs`, `src/engine.rs`):
   - Mode tabs: `Scientific` | `Programmer` | `Units` | `Variables`.
   - Live Expression Input bar with real-time evaluated preview badge (`= 141.37166941`) right beside it!
   - Scrollable calculation history tape (pre-seeded with 3 helpful starter expressions on launch, click any history row to re-insert).
   - Interactive crisp keypad grid (numbers, operators, `sin`/`cos`/`tan`/`ln`/`sqrt`/`^`/`pi`/`ans`/`=`/`C`/`Bksp`) + `DEG`/`RAD` toggle checkbox + `Copy Result` + `Clear History`.
3. OS-Native Semantic UI (`src/semantic.rs`):
   - Expose mode tabs, expression textbox, live result label, DEG/RAD checkbox, key scientific buttons (`Evaluate (=)`, `sin`, `cos`, `sqrt`, `Copy Result`, `Clear`), history/variable/unit list items, and status bar via `app_semantic::SemanticTree`.
   - Full `OP_SEMANTIC_ACT` (`Invoke`, `Select`, `Toggle`, `SetValue`, `Focus`) + `Alt+F4` clean exit!
""",
    },
]

RESULT_SCHEMA = {
    "type": "object",
    "properties": {
        "id": {"type": "string"},
        "ok": {"type": "boolean"},
        "host_tests_passed": {"type": "integer"},
        "fmp_path": {"type": "string"},
        "fmp_kb": {"type": "number"},
        "semantic_nodes": {"type": "integer"},
        "summary": {"type": "string"},
        "error": {"type": "string"},
    },
    "required": ["id", "ok", "host_tests_passed", "fmp_path", "fmp_kb", "semantic_nodes", "summary", "error"],
}


def build_prompt(spec: dict) -> str:
    aid = spec["id"]
    w, h = spec["size"]
    extra_deps = spec["extra_deps"]
    deps_block = f"{extra_deps}\n" if extra_deps else ""
    return f"""Build the brand-new 100% original MIT-licensed native FreeModOS `uitk` Rust app `{aid}` (`{spec['name']}`).

Owned workspace paths (DO NOT modify any files outside these):
- `/Users/exa/work/FreeModOS/appstore-apps/crates/{aid}/` (create from scratch)
- `/Users/exa/work/FreeModOS/appstore-apps/dist/{aid}/` (packaged output via `build_fmp.py`; icon.png already exists)

First, quickly read these reference files to match exact FreeModOS `uitk` & `app_semantic` APIs:
- `/Users/exa/work/FreeModOS/appstore-apps/TRACK_B_GUIDE.md`
- `/Users/exa/work/FreeModOS/appstore-apps/shared/app-semantic/src/lib.rs`
- `/Users/exa/work/FreeModOS/appstore-apps/crates/{spec['ref_crate']}/src/main.rs` (for exact `app_semantic::commit_if_changed`, `app_semantic::dispatch_semantic_act`, `app_semantic::is_alt_f4`, and `uitk` event-loop wiring)

## App Specification
{spec['spec']}

## Strict Engineering & Packaging Contract
1. **Cargo.toml** at `/Users/exa/work/FreeModOS/appstore-apps/crates/{aid}/Cargo.toml`:
   ```toml
   [package]
   name = "{aid}"
   version = "0.1.0"
   edition = "2021"

   [dependencies]
   gui-core = {{ path = "../../../appstore-sdk/user/gui-core" }}
   app-semantic = {{ path = "../../shared/app-semantic" }}
   {deps_block}
   [target.'cfg(target_os = "none")'.dependencies]
   abi = {{ path = "../../../appstore-sdk/shared/abi" }}
   winproto = {{ path = "../../../appstore-sdk/shared/winproto" }}
   uitk = {{ path = "../../../appstore-sdk/user/uitk" }}
   userlib = {{ path = "../../../appstore-sdk/user/userlib", features = ["alloc", "verbose-panic"] }}

   [profile.release]
   opt-level = "s"
   lto = true
   codegen-units = 1
   panic = "abort"
   debug = false
   strip = "symbols"
   ```
2. **Window Geometry**: `{w}x{h}` positioned at `(92, 48)` (fits cleanly inside 1024x768 above the taskbar). Title: `"{spec['window_title']}"`.
3. **Zero Panics & Bare-Metal Safety**:
   - `#![cfg_attr(target_os = "none", no_std)]` `#![cfg_attr(target_os = "none", no_main)]`
   - Never panic on malformed files, empty input, out-of-bounds clicks, or syscall errors.
   - Always avoid unnecessary floats in hot painting loops (use integer math for layout/drawing; `libm` / `f64` is fine for `scicalc` math engine).
   - Never use `std::` anywhere compiled on `target_os = "none"`; use `core::` and `alloc::`.
   - Always handle `UiEvent::SemanticAct(act)` via `app_semantic::dispatch_semantic_act`, publish semantic tree after every frame draw via `app_semantic::commit_if_changed`, and exit cleanly on `Alt+F4` (`app_semantic::is_alt_f4`), `UiEvent::CloseRequest`, and titlebar X click!
4. **Tests & Verification (MUST ALL PASS before calling `finish`)**:
   - Write at least 12 comprehensive host unit tests in `src/engine.rs` / `src/semantic.rs` (including `app_semantic::assert_valid(&tree, {w}, {h})`, direct `handle_semantic_act` state transitions, and zero secret leaks).
   - Run host tests using isolated target dir `/tmp/cargo-host-{aid}`:
     ```bash
     PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH" \\
       CARGO_TARGET_DIR="/tmp/cargo-host-{aid}" \\
       cargo test --manifest-path /Users/exa/work/FreeModOS/appstore-apps/crates/{aid}/Cargo.toml
     ```
   - Cross-compile bare-metal ELF using isolated target dir `/tmp/cargo-bare-{aid}` (IMPORTANT: run from `/Users/exa/work/FreeModOS/appstore-apps` so `.cargo/config.toml` applies!):
     ```bash
     cd /Users/exa/work/FreeModOS/appstore-apps && \\
     PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:$PATH" \\
       CARGO_TARGET_DIR="/tmp/cargo-bare-{aid}" \\
       cargo build --manifest-path crates/{aid}/Cargo.toml --release --target x86_64-unknown-none
     ```
   - Package & hybrid-sign `.fmp`:
     ```bash
     /Users/exa/work/FreeModOS/appstore-apps/.venv/bin/python \\
       /Users/exa/work/FreeModOS/appstore-apps/tools/build_fmp.py \\
       --id {aid} --version 0.1.0 \\
       --elf /tmp/cargo-bare-{aid}/x86_64-unknown-none/release/{aid} \\
       --notes "Initial 100% original MIT native FreeModOS release with OS-native Semantic UI"
     ```
   - Immediately clean up `/tmp/cargo-host-{aid}` and `/tmp/cargo-bare-{aid}` after `build_fmp.py` succeeds!
   - Call `finish` with the exact verified JSON fields.
"""


phase("Build, Host-Test & Package 9 Original Native MIT Apps")
results = await parallel(
    APPS,
    lambda spec: agent(
        build_prompt(spec),
        schema=RESULT_SCHEMA,
        role=f"Build {spec['id']} ({spec['name']})",
    ),
)

passed = [r for r in results if r["ok"]]
failed = [r for r in results if not r["ok"]]
summary_path = ROOT / "dist" / "build_9_native_summary.json"
summary_path.write_text(
    json.dumps({"total": len(results), "passed": len(passed), "failed": len(failed), "results": results}, indent=2, ensure_ascii=False) + "\n",
    encoding="utf-8",
)
for r in results:
    log(f"{r['id']:12s} ok={r['ok']} tests={r['host_tests_passed']} fmp={r['fmp_kb']:.1f}KiB sem_nodes={r['semantic_nodes']} err={r['error']!r}")

print(json.dumps({"passed": len(passed), "failed": len(failed), "summary": str(summary_path)}, indent=2))
