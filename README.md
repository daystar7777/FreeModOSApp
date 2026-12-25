# FreeModOS App Store Catalog (`FreeModOSApp`)

Official community & native desktop application repository for **FreeModOS App Store** (`https://store.freemodos.com`), containing **41 verified `.fmp` applications** across all 8 App Store categories.

![FreeModOS App Store running all 41 verified packages](docs/store_01_catalog.png)

## Highlights

- **30 Native FreeModOS `uitk` Rust Desktop Apps (`crates/`, v0.2.0)**: Zero-dependency bare-metal `x86_64-unknown-none` GUI applications (<500 KiB each) with OS-native Semantic UI trees (`shared/app-semantic/`, direct `OP_SEMANTIC_ACT`), **455 / 455** host unit tests, keyboard/shortcut usability (`Alt+F4`, `Ctrl+K`/tabs), and dark-glass UI.
- **11 Open-Source Windows / Migrated Packages (Track A + `mdok`)**: Unmodified upstream Win64 binaries packaged with the universal slot-patched `peldr-launcher` (`shared/peldr-launcher/`) or native `mdok.elf` launcher, zero first-run blocking modals, bundled welcome assets (`welcome.pdf`, `welcome.png`, `welcome.txt`), and Win32/Qt OS-native Semantic UI support.
- **41 / 41 Live QEMU E2E + OS-Native Semantic QA Verified**: Every package passes `pkg repos` → `pkg install --accept-caps` → `pkg list` → `pkg catalog --refresh` → GUI launch & interactive screenshot verification → `fmos-bus ui-tree --force-full` & `fmos-bus ui-act` semantic verification (0 secret leaks) → clean exit → `pkg remove` → `fsck.fat -n` with 0 fatal kernel/user logs.
- **Prebuilt `.fmp` Packages on GitHub Releases**: All 41 built `.fmp` archives (plus `SHA256SUMS.txt`) are published on [GitHub Releases (`v0.2.0`)](https://github.com/daystar7777/FreeModOSApp/releases/tag/v0.2.0) and wired into the FreeModOS App Store via `mirror_url`.

## Repository Layout

| Path | Description |
|---|---|
| `crates/<app>/` | 30 native FreeModOS `uitk` Rust apps (`src/engine.rs` + `src/main.rs` + host unit tests) |
| `shared/app-semantic/` | Shared `no_std + alloc` OS-native Semantic UI tree builder, validator, and `OP_SEMANTIC_ACT` dispatcher |
| `shared/peldr-launcher/` | Universal slot-patched ELF launcher for Track A Windows PE `.fmp` packages |
| `shared/linker.ld` | FreeModOS userland ELF linker script |
| `apps_manifest.json` | Canonical metadata, categories, capabilities, licenses, and icon styles for all 41 apps |
| `dist/<id>/icon.png` | 41 bespoke 64×64 RGBA PNG App Store icons |
| `docs/QA_SEMANTIC_REPORT.ko.md` | Full 41-app Korean OS-Native Semantic UI & Usability QA report |
| `dist/SUBMISSION_REPORT.ko.md` | Initial 41-app Korean verification & App Store submission report |
| `tools/` | `build_fmp.py`, `icon_gen.py`, `verify_app_qemu.py`, `verify_live_prod_qemu.py`, `deploy_41_apps_via_ssh.py`, `run_qa_semantic_workflow.py`, `run_track_a_qa_workflow.py`, `make_staging_sys_img.py` |

## App Lineup (41 Apps)

- **Productivity (9)**: `mdok`, `sevenzip`, `sumatrapdf`, `keepassxc`, `cliptray`, `wikinote`, `dayplan`, `sheetlite`, `pdfcraft`
- **Development (7)**: `notepadpp`, `sqlitebrowser`, `winmerge`, `devkit`, `apiclient`, `hexview`, `gitdesk`
- **Graphics (6)**: `qview`, `drawboard`, `spritepad`, `soundlab`, `imgbatch`, `mediaplay`
- **System (6)**: `windirstat`, `snapnote`, `renamer`, `dualpane`, `quickfind`, `diskbench`
- **Internet (4)**: `localdrop`, `rssreader`, `getflow`, `netprobe`
- **Games (3)**: `puzzles`, `chess`, `arcadepack`
- **Education (4)**: `carddeck`, `speedcrunch`, `bookread`, `typeflow`
- **Other / AI (2)**: `modchat`, `snipbox`

## Building a Native App

Clone `FreeModOS` alongside `FreeModOSApp` (or symlink `../appstore-sdk -> ../FreeModOS`) and run:

```bash
cd crates/devkit
cargo test
cargo build --release --target x86_64-unknown-none
```

## Connecting Releases to FreeModOS App Store (`https://store.freemodos.com`)

Prebuilt `.fmp` files are hosted on GitHub Releases (`v0.2.0`) and linked as each version's `mirror_url`:

```bash
python3 tools/submit_to_live_store.py \
  --store-url https://store.freemodos.com \
  --dev-key /path/to/your-developer.key \
  --mirror-release-base https://github.com/daystar7777/FreeModOSApp/releases/download/v0.2.0 \
  --channel stable
```

After submission, approve pending apps/versions in the Store Admin UI (`/admin`, with TOTP), generate the channel candidate, and offline-sign `index.fmi` and `catalog.sig` with `fmpkg.py sign-index` and `fmpkg.py sign-catalog`.

## Licensing

- All 30 native Rust apps in `crates/` and tooling in `tools/` are licensed under **MIT**.
- Track A open-source Windows packages (`7-Zip`, `SumatraPDF`, `Notepad++`, `KeePassXC`, `DB Browser for SQLite`, `WinMerge`, `qView`, `WinDirStat`, `SpeedCrunch`, `Portable Puzzles`) and `mdok` remain under their respective upstream licenses; full license files and notices are bundled inside each `.fmp` release archive.
