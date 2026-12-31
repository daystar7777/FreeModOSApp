#!/usr/bin/env python3
"""Build, patch, hybrid-sign, and validate UpGet + all 23 official upstream recipe Store packages.

Pipeline:
  1. Runs `cargo test` and `cargo build --release --target x86_64-unknown-none` on `crates/upget`
     (verifying 0 warnings and generating `/tmp/fmos_interop_v06/upget/recipes_catalog.json`).
  2. Builds & hybrid-signs `dist/upget/upget-0.1.0.fmp` + `package.json`.
  3. For each of the 23 `up-*` recipes, patches the 64-byte `UPGET_DEFAULT_ID:` sentinel in `.rodata`,
     runs `check_elf`, attaches `recipe.json` + `upstream-notice.txt`, and builds + hybrid-signs
     `dist/<id>/<id>-0.1.0.fmp` + `package.json`.
  4. Writes & strictly validates all 24 `catalog_rich/wave_v06/<id>.json` metadata files within
     the 102-app `< 1 MiB` catalog budget.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SDK = ROOT.parent / "appstore-sdk"
CRATE_DIR = ROOT / "crates" / "upget"
TARGET_DIR = ROOT / "target-build" / "upget"
RELEASE_ELF = TARGET_DIR / "x86_64-unknown-none" / "release" / "upget"
INTEROP_CATALOG = Path("/tmp/fmos_interop_v06/upget/recipes_catalog.json")
WAVE_V06_DIR = ROOT / "catalog_rich" / "wave_v06"
MANIFEST_PATH = ROOT / "apps_manifest.json"
BUILD_FMP = ROOT / "tools" / "build_fmp.py"

SLOT_PREFIX = b"UPGET_DEFAULT_ID:"
SLOT_LEN = 64
DEFAULT_SLOT = b"UPGET_DEFAULT_ID:upget" + b"\x00" * (SLOT_LEN - len(b"UPGET_DEFAULT_ID:upget"))
UPGET_VERSION = "0.4.0"
PKG_VERSION = "0.2.0"
RECIPE_VERSION_OVERRIDES = {
    "up-aside": "0.4.0",
    "up-egolite": "0.4.0",
}

sys.path.insert(0, str(SDK / "tools"))
import fmpkg  # noqa: E402
from user_build import validate_elfs  # noqa: E402


# Bespoke bilingual copy accents per upstream recipe (kept compact for <1 MiB 102-app catalog)
RECIPE_COPY: dict[str, dict[str, str]] = {
    "up-vscode": {
        "ko_name": "VS Code (공식 설치기)",
        "en_name": "VS Code (Official Installer)",
        "ko_role": "마이크로소프트의 대표 오픈 확장 코드 에디터(Win64 포터블 ZIP)",
        "en_role": "Microsoft's flagship extensible code editor (Win64 portable ZIP)",
        "ko_extra": "Git 통합·디버거·확장 마켓플레이스를 갖춘 데스크톱 IDE로 `--disable-gpu` 옵션과 함께 `/bin/peldr.elf`로 안정적으로 기동합니다.",
        "en_extra": "Full desktop IDE with Git, debugging, and extensions, launched reliably via `/bin/peldr.elf` with `--disable-gpu`.",
    },
    "up-vscodium": {
        "ko_name": "VSCodium (공식 설치기)",
        "en_name": "VSCodium (Official Installer)",
        "ko_role": "텔레메트리가 제거된 MIT 라이선스 VS Code 커뮤니티 빌드(Win64 ZIP)",
        "en_role": "Telemetry-free MIT-licensed community build of VS Code (Win64 ZIP)",
        "ko_extra": "공식 GitHub 릴리스의 고정 SHA-256 검증을 거쳐 Open VSX 확장 생태계를 `--disable-gpu` 모드로 바로 실행할 수 있습니다.",
        "en_extra": "Verified against its pinned GitHub release SHA-256 and launched via `/bin/peldr.elf --disable-gpu` with Open VSX support.",
    },
    "up-chrome": {
        "ko_name": "Google Chrome (공식 설치기)",
        "en_name": "Google Chrome (Official Installer)",
        "ko_role": "Google 공식 엔터프라이즈 64비트 MSI 웹 브라우저 설치 패키지",
        "en_role": "Google's official 64-bit Enterprise MSI web browser installer",
        "ko_extra": "공식 `dl.google.com` HTTPS에서 MSI를 직접 내려받아 `/bin/msiexec.elf`로 설치하며, FreeModOS 실험적(Experimental) 브라우저 호환 티어로 제공됩니다.",
        "en_extra": "Downloads the Enterprise MSI straight from `dl.google.com`, installs via `/bin/msiexec.elf`, and launches with `--disable-gpu` (Experimental tier).",
    },
    "up-edge": {
        "ko_name": "Microsoft Edge (공식 설치기)",
        "en_name": "Microsoft Edge (Official Installer)",
        "ko_role": "Microsoft 공식 엔터프라이즈 64비트 MSI 웹 브라우저 설치 패키지",
        "en_role": "Microsoft's official 64-bit Enterprise MSI web browser installer",
        "ko_extra": "공식 Microsoft 리디렉터에서 MSI를 직접 수신해 `/bin/msiexec.elf`로 설치하고 `--disable-gpu` 플래그로 실행하는 실험적 브라우저 레시피입니다.",
        "en_extra": "Fetches the official Enterprise MSI via Microsoft's HTTPS link, installs through `/bin/msiexec.elf`, and launches with `--disable-gpu` (Experimental tier).",
    },
    "up-firefox": {
        "ko_name": "Mozilla Firefox (공식 설치기)",
        "en_name": "Mozilla Firefox (Official Installer)",
        "ko_role": "Mozilla Foundation의 MPL-2.0 오픈소스 Win64 웹 브라우저 공식 설치기",
        "en_role": "Mozilla Foundation's MPL-2.0 open-source Win64 web browser installer",
        "ko_extra": "공식 `download.mozilla.org` HTTPS 리디렉터에서 최신 Win64 설치 파일을 직접 받아 `/bin/peldr.elf`로 실행하는 실험적 호환 레시피입니다.",
        "en_extra": "Downloads the latest Win64 installer directly from Mozilla's official HTTPS redirector and runs via `/bin/peldr.elf` (Experimental tier).",
    },
    "up-blender": {
        "ko_name": "Blender 3D (공식 설치기)",
        "en_name": "Blender 3D (Official Installer)",
        "ko_role": "Blender Foundation의 GPL-3.0 3D 모델링·렌더링·애니메이션 스위트",
        "en_role": "Blender Foundation's GPL-3.0 3D modeling, rendering, and animation suite",
        "ko_extra": "405 MiB 공식 Win64 포터블 ZIP을 상수 메모리 스트리밍으로 내려받아 고정 SHA-256을 검증하며, `up-runtime-mesa` 원클릭 의존성 설치를 지원합니다.",
        "en_extra": "Streams the 405 MiB Win64 portable ZIP in constant RAM with pinned SHA-256 verification and one-click `up-runtime-mesa` dependency setup.",
    },
    "up-godot": {
        "ko_name": "Godot Engine (공식 설치기)",
        "en_name": "Godot Engine (Official Installer)",
        "ko_role": "MIT 라이선스 2D/3D 크로스플랫폼 게임 엔진 공식 Win64 단일 바이너리",
        "en_role": "MIT-licensed 2D/3D cross-platform game engine official Win64 binary",
        "ko_extra": "공식 GitHub 릴리스 ZIP의 고정 SHA-256을 검증해 추출하며 별도 외부 런타임 없이 `/bin/peldr.elf`로 즉시 실행됩니다.",
        "en_extra": "Verifies the pinned GitHub release SHA-256, extracts cleanly into `/home/apps-upstream/up-godot`, and launches standalone via `/bin/peldr.elf`.",
    },
    "up-libresprite": {
        "ko_name": "LibreSprite (공식 설치기)",
        "en_name": "LibreSprite (Official Installer)",
        "ko_role": "GPL-2.0 오픈소스 픽셀 아트 및 프레임 스프라이트 애니메이션 편집기",
        "en_role": "GPL-2.0 open-source pixel art and frame sprite animation editor",
        "ko_extra": "공식 GitHub v1.3 Win64 포터블 ZIP을 SHA-256 검증 후 추출해 픽셀 도트 작업과 스프라이트시트 제작에 바로 활용할 수 있습니다.",
        "en_extra": "Extracts the SHA-256-verified v1.3 Win64 portable ZIP for pixel art, palette animation, and spritesheet workflows via `/bin/peldr.elf`.",
    },
    "up-spine": {
        "ko_name": "Spine 2D (공식/트라이얼 설치기)",
        "en_name": "Spine 2D (Official / Trial Installer)",
        "ko_role": "Esoteric Software의 2D 스켈레탈 애니메이션 공식/트라이얼 로컬 설치 안내기",
        "en_role": "Official/trial local installer helper for Esoteric Software Spine 2D",
        "ko_extra": "공식 포털(`esotericsoftware.com`)에서 직접 받은 `SpineSetup.exe`를 `/home/Downloads`에서 로컬 설치·실행하며, 무료 MIT 네이티브 대안 `bonestudio`도 함께 안내합니다.",
        "en_extra": "Guides installing your official trial/licensed `SpineSetup.exe` from `/home/Downloads` with `up-runtime-mesa`, while also highlighting free MIT native `bonestudio`.",
    },
    "up-tailscale": {
        "ko_name": "Tailscale VPN (공식 설치기)",
        "en_name": "Tailscale VPN (Official Installer)",
        "ko_role": "WireGuard 기반 BSD-3-Clause 메시 VPN 공식 Win64 MSI 설치기",
        "en_role": "Official BSD-3-Clause WireGuard mesh VPN Win64 MSI installer",
        "ko_extra": "`--tun=userspace-networking` 및 로컬 SOCKS5/HTTP 프록시(`127.0.0.1:1055`) 실행 인자를 기본 구성해 FreeModOS 사용자 공간 네트워킹에 최적화했습니다.",
        "en_extra": "Preconfigured with `--tun=userspace-networking` and local SOCKS5/HTTP proxy (`127.0.0.1:1055`) for FreeModOS userspace networking.",
    },
    "up-claude-code": {
        "ko_name": "Claude Code CLI (공식 설치기)",
        "en_name": "Claude Code CLI (Official Installer)",
        "ko_role": "Anthropic 공식 `@anthropic-ai/claude-code-win32-x64` 네이티브 에이전트 CLI",
        "en_role": "Anthropic's official `@anthropic-ai/claude-code-win32-x64` native Win64 CLI",
        "ko_extra": "npm 공식 레지스트리 Win64 네이티브 `.tgz`의 고정 SHA-256을 검증·추출해 외부 런타임 없이 `package/claude.exe`를 `/bin/peldr.elf`로 바로 실행합니다.",
        "en_extra": "Verifies the pinned SHA-256 of the official Win64 native `.tgz` tarball and launches standalone `package/claude.exe` directly via `/bin/peldr.elf`.",
    },
    "up-codex-cli": {
        "ko_name": "OpenAI Codex CLI (공식 설치기)",
        "en_name": "OpenAI Codex CLI (Official Installer)",
        "ko_role": "OpenAI 공식 Apache-2.0 Rust 단일 바이너리 AI 코딩 에이전트 CLI",
        "en_role": "OpenAI's official Apache-2.0 standalone Rust AI coding CLI",
        "ko_extra": "외부 런타임이 필요 없는 공식 Win64 네이티브 EXE ZIP(고정 SHA-256 검증)으로 FreeModOS `/bin/peldr.elf`에서 즉시 실행이 검증되었습니다.",
        "en_extra": "Standalone Win64 Rust binary ZIP with pinned SHA-256 verification—no runtime dependencies required, verified on FreeModOS via `/bin/peldr.elf`.",
    },
    "up-gemini-cli": {
        "ko_name": "Gemini CLI (공식 설치기)",
        "en_name": "Gemini CLI (Official Installer)",
        "ko_role": "Google 공식 Apache-2.0 `@google/gemini-cli` 터미널 AI 에이전트",
        "en_role": "Google's official Apache-2.0 `@google/gemini-cli` terminal AI agent",
        "ko_extra": "npm 공식 레지스트리 `.tgz`의 고정 SHA-256을 검증·추출해 `package/bundle/gemini.js`를 `up-runtime-node` 의존성으로 실행합니다.",
        "en_extra": "Verifies the pinned SHA-256 of the official npm `.tgz` archive and runs `package/bundle/gemini.js` using the `up-runtime-node` runtime.",
    },
    "up-opencode": {
        "ko_name": "OpenCode CLI (공식 설치기)",
        "en_name": "OpenCode CLI (Official Installer)",
        "ko_role": "MIT 라이선스 멀티 모델 터미널 AI 코딩 에이전트 Win64 공식 바이너리",
        "en_role": "MIT-licensed multi-model terminal AI coding agent Win64 binary",
        "ko_extra": "공식 GitHub 릴리스 ZIP의 고정 SHA-256을 검증해 추출하며 별도 런타임 의존성 없이 `/bin/peldr.elf`로 바로 실행합니다.",
        "en_extra": "Verifies the pinned GitHub release SHA-256 and extracts standalone `opencode.exe` ready to launch via `/bin/peldr.elf`.",
    },
    "up-aider": {
        "ko_name": "Aider CLI (공식 설치기)",
        "en_name": "Aider CLI (Official Installer)",
        "ko_role": "Apache-2.0 Git 친화적 AI 페어 프로그래밍 CLI 공식 PyPI 패키지",
        "en_role": "Apache-2.0 Git-aware AI pair programming CLI from official PyPI",
        "ko_extra": "PyPI 공식 `aider_chat-0.86.2.tar.gz`의 고정 SHA-256을 검증·추출하며 `up-runtime-python` 원클릭 의존성으로 실행합니다.",
        "en_extra": "Verifies the pinned PyPI SHA-256 for `aider_chat-0.86.2.tar.gz` and executes via the one-click `up-runtime-python` runtime.",
    },
    "up-goose": {
        "ko_name": "Goose AI CLI (공식 설치기)",
        "en_name": "Goose AI CLI (Official Installer)",
        "ko_role": "Block/AAIF의 Apache-2.0 오픈소스 자율 개발 에이전트 Win64 바이너리",
        "en_role": "Block/AAIF's Apache-2.0 open-source autonomous developer CLI",
        "ko_extra": "공식 GitHub 릴리스 Win64 ZIP의 고정 SHA-256을 검증해 추출하며 독립 실행형 `goose.exe`를 `/bin/peldr.elf`로 실행합니다.",
        "en_extra": "Verifies the pinned GitHub release SHA-256 and extracts standalone `goose.exe` for immediate launch via `/bin/peldr.elf`.",
    },
    "up-ollama": {
        "ko_name": "Ollama 로컬 LLM (공식 설치기)",
        "en_name": "Ollama Local LLM (Official Installer)",
        "ko_role": "MIT 라이선스 로컬 대형언어모델 실행 엔진 공식 Win64 포터블 ZIP",
        "en_role": "MIT-licensed local LLM inference engine official Win64 portable ZIP",
        "ko_extra": "대용량 공식 GitHub ZIP을 상수 메모리 스트리밍으로 내려받아 고정 SHA-256 검증 후 추출하며 `ollama.exe serve` 실행을 지원합니다.",
        "en_extra": "Streams the large official Win64 ZIP in constant RAM with pinned SHA-256 verification and launches `ollama.exe serve` via `/bin/peldr.elf`.",
    },
    "up-claude-desktop": {
        "ko_name": "Claude Desktop (공식 설치기)",
        "en_name": "Claude Desktop (Official Installer)",
        "ko_role": "Anthropic 공식 Windows x64 데스크톱 AI 클라이언트 설치기",
        "en_role": "Anthropic's official Windows x64 desktop AI client installer",
        "ko_extra": "공식 Google Cloud Storage 배포 URL에서 직접 내려받아 `--no-stdio-init` 플래그와 함께 `/bin/peldr.elf`로 검증된 실행 환경을 제공합니다.",
        "en_extra": "Downloads directly from Anthropic's official release storage and launches via `/bin/peldr.elf` with `--no-stdio-init` (Verified tier).",
    },
    "up-cherrystudio": {
        "ko_name": "Cherry Studio (공식 설치기)",
        "en_name": "Cherry Studio (Official Installer)",
        "ko_role": "AGPL-3.0 멀티 프로바이더 데스크톱 AI 클라이언트 포터블 Win64 EXE",
        "en_role": "AGPL-3.0 multi-provider desktop AI client portable Win64 EXE",
        "ko_extra": "공식 GitHub 릴리스 포터블 실행 파일의 고정 SHA-256을 검증해 설치하며 `--disable-gpu` 플래그로 실험적 실행을 지원합니다.",
        "en_extra": "Verifies the pinned GitHub SHA-256 for the portable Win64 EXE and launches via `/bin/peldr.elf --disable-gpu` (Experimental tier).",
    },
    "up-jan": {
        "ko_name": "Jan AI Desktop (공식 설치기)",
        "en_name": "Jan AI Desktop (Official Installer)",
        "ko_role": "AGPL-3.0 오프라인 우선 로컬 AI 데스크톱 앱 공식 Win64 설치기",
        "en_role": "AGPL-3.0 offline-first local AI desktop app official Win64 setup",
        "ko_extra": "공식 GitHub 릴리스 설치 파일의 고정 SHA-256을 검증해 배치하며 `--disable-gpu` 옵션과 함께 실험적 티어로 실행합니다.",
        "en_extra": "Verifies the pinned GitHub SHA-256 for the Win64 setup EXE and launches via `/bin/peldr.elf --disable-gpu` (Experimental tier).",
    },
    "up-runtime-node": {
        "ko_name": "Node.js LTS Win64 런타임",
        "en_name": "Node.js LTS Win64 Runtime",
        "ko_role": "OpenJS Foundation 공식 Node.js v22.14.0 LTS Win64 포터블 런타임",
        "en_role": "OpenJS Foundation official Node.js v22.14.0 LTS Win64 portable runtime",
        "ko_extra": "공식 `nodejs.org` SHASUMS256 검증을 거쳐 `node.exe`를 설치하며 `up-claude-code`·`up-gemini-cli`의 공용 실행 기반을 제공합니다.",
        "en_extra": "Verified against official `nodejs.org` SHASUMS256 and installs portable `node.exe` powering `up-claude-code` and `up-gemini-cli`.",
    },
    "up-runtime-python": {
        "ko_name": "Python 3.12 + uv Win64 런타임",
        "en_name": "Python 3.12 + uv Win64 Runtime",
        "ko_role": "PSF 공식 Python 3.12.9 임베디드 ZIP + Astral uv 0.14.0 통합 런타임",
        "en_role": "official Python 3.12.9 embeddable ZIP + Astral uv 0.14.0 bundle",
        "ko_extra": "두 공식 아카이브 모두 고정 SHA-256 검증 후 `/home/apps-upstream/up-runtime-python`에 통합 추출되어 `python.exe`와 `uv.exe`를 즉시 실행합니다.",
        "en_extra": "Verifies both pinned SHA-256 digests and extracts `python.exe` + `uv.exe` for immediate `peldr` execution.",
    },
    "up-runtime-mesa": {
        "ko_name": "Mesa3D Vulkan/OpenGL + DXVK 런타임",
        "en_name": "Mesa3D Vulkan/OpenGL + DXVK Runtime",
        "ko_role": "공식 DXVK 3.2.1(D3D9/10/11/DXGI-over-Vulkan) Win64 그래픽 런타임 팩",
        "en_role": "official DXVK 3.2.1 (D3D9/10/11/DXGI-over-Vulkan) Win64 graphics pack",
        "ko_extra": "공식 GitHub `.tar.gz`의 고정 SHA-256을 검증·추출해 `dxgi.dll` 등 그래픽 DLL을 제공하며 `up-blender`와 3D 앱 호환성을 뒷받침합니다.",
        "en_extra": "Verifies the pinned `.tar.gz` SHA-256 and extracts Win64 `dxgi.dll` + Direct3D DLLs for `up-blender` and 3D apps.",
    },
    "up-aside": {
        "ko_name": "Aside AI 브라우저 (공식 설치기)",
        "en_name": "Aside AI Browser (Official Installer)",
        "ko_role": "AT YOUR SIDE INC 공식 에이전트 AI 데스크톱 브라우저(Win64 CRX3)",
        "en_role": "AT YOUR SIDE INC's official agentic AI desktop browser (Win64 CRX3)",
        "ko_extra": "3중 SHA-256 검증 후 2,226개 파일을 직추출하고 `aside-daemon.exe`(:21420) 선행 기동과 WinUI 3·Chromium 159 샌드박스 실구동을 지원합니다(권장 RAM 4 GiB 이상).",
        "en_extra": "Triple SHA-256 verified, extracts 2,226 files, pre-starts `aside-daemon.exe` (:21420), and runs Aside.exe (WinUI 3 + Chromium 159 sandbox, >=4 GiB RAM recommended).",
    },
    "up-egolite": {
        "ko_name": "Ego Lite AI 브라우저 (공식 설치기)",
        "en_name": "Ego Lite AI Browser (Official Installer)",
        "ko_role": "Citro Labs의 AI 에이전트 병렬 Space 브라우저(`ego.exe`·`ego-browser.exe`)",
        "en_role": "Citro Labs' parallel-Space AI agent browser (`ego.exe`, `ego-browser.exe`)",
        "ko_extra": "공식 Omaha4 CRX3 검증 후 샌드박스 허용 경로(`Programs/EgoLite`)에 716개 파일을 설치해 `ego.exe`(Chromium 160 GUI·V8)·`ego-browser.exe` 실구동을 지원합니다.",
        "en_extra": "Verifies Omaha4 CRX3, installs 716 files into `Programs/EgoLite`, and runs `ego.exe` (Chromium 160 GUI/V8) and `ego-browser.exe`.",
    },
}


def rust_env() -> dict[str, str]:
    env = os.environ.copy()
    prefix = f"/opt/homebrew/opt/rustup/bin:{Path.home() / '.cargo' / 'bin'}"
    env["PATH"] = f"{prefix}:{env.get('PATH', '')}"
    return env


def build_upget_elf(skip_build: bool, elf_override: Path | None = None) -> tuple[Path, bytes]:
    elf_path = elf_override or RELEASE_ELF
    if not skip_build and elf_override is None:
        env = rust_env()
        print("==> Running cargo test for crates/upget...")
        res_t = subprocess.run(
            ["cargo", "test", "--", "--nocapture"],
            cwd=str(CRATE_DIR),
            env=env,
            capture_output=True,
            text=True,
        )
        print(res_t.stdout)
        if res_t.stderr:
            print(res_t.stderr, file=sys.stderr)
        if res_t.returncode != 0:
            raise SystemExit(f"cargo test failed (rc={res_t.returncode})")
        if "warning:" in res_t.stderr:
            raise SystemExit("cargo test emitted compiler warnings!")

        print("==> Building x86_64-unknown-none release ELF for crates/upget...")
        res_b = subprocess.run(
            [
                "cargo",
                "build",
                "--release",
                "--target",
                "x86_64-unknown-none",
                "--target-dir",
                str(TARGET_DIR),
            ],
            cwd=str(CRATE_DIR),
            env=env,
            capture_output=True,
            text=True,
        )
        if res_b.stdout:
            print(res_b.stdout)
        if res_b.stderr:
            print(res_b.stderr, file=sys.stderr)
        if res_b.returncode != 0:
            raise SystemExit(f"cargo build failed (rc={res_b.returncode})")
        if "warning:" in res_b.stderr:
            raise SystemExit("cargo build emitted compiler warnings!")

    if not elf_path.is_file():
        raise SystemExit(f"Missing release ELF: {elf_path}")

    validate_elfs(SDK, [elf_path])
    raw = elf_path.read_bytes()
    cnt = raw.count(DEFAULT_SLOT)
    if cnt != 1:
        raise SystemExit(f"Expected exact 1 UPGET_DEFAULT_ID sentinel in ELF, found {cnt}")
    print(f"==> Verified release ELF: {elf_path} ({len(raw)} bytes, sentinel ok)")
    return elf_path, raw


def patch_elf_sentinel(base_elf: bytes, recipe_id: str) -> bytes:
    payload = SLOT_PREFIX + recipe_id.encode("ascii")
    if len(payload) >= SLOT_LEN:
        raise ValueError(f"Recipe ID too long for 64-byte sentinel: {recipe_id}")
    padded = payload + b"\x00" * (SLOT_LEN - len(payload))
    idx = base_elf.find(DEFAULT_SLOT)
    if idx < 0:
        raise RuntimeError("UPGET_DEFAULT_ID sentinel not found in base ELF")
    out = bytearray(base_elf)
    out[idx : idx + SLOT_LEN] = padded
    return bytes(out)


def make_upstream_notice(recipe: dict | None) -> str:
    if recipe is None:
        return (
            "UpGet Official Upstream App Installer & Runtime Manager (MIT License)\n"
            "=====================================================================\n\n"
            "ZERO-REHOSTING LEGAL POLICY:\n"
            "- FreeModOS and UpGet NEVER host, mirror, bundle, or redistribute third-party\n"
            "  copyrighted binaries inside this Store package.\n"
            "- Every recipe points exclusively to the original vendor's official HTTPS download\n"
            "  endpoint, displays the vendor's publisher and license terms, requires explicit\n"
            "  user consent, and installs directly into /home/apps-upstream/<id>/.\n"
            "- All third-party product names, logos, and trademarks remain the sole property\n"
            "  of their respective owners. FreeModOS is not affiliated with or endorsed by them.\n"
        )
    return (
        f"UPSTREAM OFFICIAL DOWNLOAD NOTICE — {recipe['title']} ({recipe['id']})\n"
        "=====================================================================\n\n"
        f"Official Publisher : {recipe['publisher']}\n"
        f"Upstream License   : {recipe['license']}\n"
        f"Upstream Version   : {recipe['version']}\n"
        f"Official HTTPS URL : {recipe['url']}\n"
        f"Compat Tier        : {recipe['compat_tier']}\n\n"
        "NON-AFFILIATION & ZERO-REHOSTING POLICY:\n"
        "- This FreeModOS Store package contains ONLY the MIT-licensed UpGet native\n"
        "  installer binary and this public recipe metadata. It contains ZERO third-party\n"
        "  vendor binaries.\n"
        "- Upon your explicit consent, UpGet downloads the official release directly from\n"
        "  the publisher's HTTPS URL above, verifies SHA-256 / file integrity, and installs\n"
        f"  it locally under /home/apps-upstream/{recipe['id']}/.\n"
        "- All trademarks and copyrights belong strictly to their respective owners.\n"
    )


def run_build_fmp(
    pkg_id: str,
    elf_path: Path,
    extra_files: list[tuple[str, Path]],
    notes: str,
    version: str = PKG_VERSION,
) -> dict:
    cmd = [
        sys.executable,
        str(BUILD_FMP),
        "--id",
        pkg_id,
        "--version",
        version,
        "--elf",
        str(elf_path),
        "--notes",
        notes,
    ]
    for pkg_path, src in extra_files:
        cmd.extend(["--extra-file", f"{pkg_path}={src}"])
    res = subprocess.run(cmd, cwd=str(ROOT), capture_output=True, text=True)
    if res.returncode != 0:
        sys.stderr.write(res.stdout)
        sys.stderr.write(res.stderr)
        raise SystemExit(f"build_fmp failed for {pkg_id}")
    print("  " + res.stdout.strip())
    pkg_json = ROOT / "dist" / pkg_id / "package.json"
    meta = json.loads(pkg_json.read_text(encoding="utf-8"))
    # Re-verify .fmp structure via fmpkg
    fmp_path = Path(meta["fmp_path"])
    manifest_map, file_names = fmpkg.read_package(fmp_path.read_bytes())
    assert manifest_map["id"] == pkg_id
    assert f"bin/{pkg_id}.elf" in file_names
    return meta


def tier_ko(tier_key: str) -> str:
    return {
        "verified": "Verified(FreeModOS 검증 완료)",
        "runtime-ready": "Runtime Ready(런타임 준비 완료)",
        "experimental": "Experimental(실험적 지원)",
    }[tier_key]


def tier_en(tier_key: str) -> str:
    return {
        "verified": "Verified on FreeModOS",
        "runtime-ready": "Runtime Ready",
        "experimental": "Experimental",
    }[tier_key]


def build_wave_v06_metadata(recipes: list[dict]) -> list[Path]:
    WAVE_V06_DIR.mkdir(parents=True, exist_ok=True)
    manifest = json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))
    by_id = {a["id"]: a for a in manifest["apps"]}
    written: list[Path] = []

    # 1. Master UpGet catalog metadata (ko: 950-1350 chars, en: 1000-1450 chars, 4 '## ' sections)
    upget_m = by_id["upget"]
    upget_doc = {
        "app_id": "upget",
        "category": upget_m["category"],
        "target_scope": "common",
        "languages": "common,ko,en",
        "featured": bool(upget_m.get("featured", True)),
        "notes_ko": "v0.3.0 — 25종 공식 업스트림 설치기: Aside 3중 SHA-256 BCJ2+LZMA 직추출, Ego Lite 공식 Omaha4 CRX3+Copy-7z 직추출, 상수 메모리 ZIP/CRX3/7z/TAR.GZ 스트리밍 추출",
        "ko": {
            "name": "UpGet 업스트림 설치기",
            "summary": "25종 공식 업스트림 Win64 앱·AI 브라우저·LLM CLI·런타임을 벤더 공식 HTTPS에서 직접 검증·설치하는 FreeModOS 네이티브 관리자",
            "description": (
                "UpGet은 FreeModOS `uitk` 네이티브 Rust(`no_std + alloc`, 제로 플로트)로 제작된 100% 오리지널 MIT 라이선스 공식 업스트림 앱 설치기 및 런타임 관리자입니다. "
                "제3자 바이너리를 재배포·호스팅하지 않으며, 사용자가 명시적으로 동의할 때만 각 벤더 공식 HTTPS 서버에서 직접 스트리밍 다운로드·무결성 검증·압축 해제 후 실행합니다.\n\n"
                "## 주요 기능\n"
                "- **25종 공식 업스트림 레시피 카탈로그**: `LLM/AI`(10), `Dev/3D`(6), `Browsers`(6: Aside·Ego Lite·Chrome·Edge·Firefox·Tailscale), `Runtimes`(3) 필터와 원클릭 의존성(`Node.js`/`Python+uv`/`Mesa+DXVK`) 설치를 지원합니다.\n"
                "- **상수 메모리 스트리밍 다운로드 & 압축 해제**: `fetch` 네이티브 TLS 클라이언트와 `write_file_bulk`로 수백 MiB 설치 파일도 약 256 KiB RAM으로 `/home/apps-upstream/.cache`에 저장하며, SHA-256 검증과 `..` 경로 탈출·ZIP 폭탄 방어를 갖춘 ZIP·CRX3·TAR.GZ 스트리밍 추출을 수행합니다.\n"
                "- **CLI · GUI 듀얼 모드**: 터미널에서 `list`·`info`·`install --accept-license`·`verify`·`launch`·`remove`를 헤드리스로 실행하거나 다크글래스 GUI(`900x600`)로 대화형 관리가 가능합니다.\n\n"
                "## 제로 리호스팅 정책 및 실행 연동\n"
                "- **공식 출처 고지**: 모든 레시피는 공식 퍼블리셔·라이선스·HTTPS URL·비제휴 고지를 명시하고 동의 체크박스 확인 후에만 다운로드를 시작합니다.\n"
                "- **Win64 런처 연동**: 설치된 앱을 `/bin/peldr.elf`·`/bin/msiexec.elf`로 직접 실행하며 오프라인 `/home/Downloads` 로컬 설치도 지원합니다.\n\n"
                "## 단축키 · AI 시멘틱 지원\n"
                "- **단축키**: `↑`/`↓` 선택, `Space` 라이선스 동의 토글, `Enter` 설치, `L` 실행, `V` 검증, `Ctrl+F` 검색, `Ctrl+R` 새로고침, `Alt+F4` 종료.\n"
                "- **시멘틱 UI**: `fmos-bus ui-tree`/`ui-act`로 50여 개 라벨링된 컨트롤을 좌표 없이 자동 제어할 수 있습니다.\n\n"
                "## 설치 및 실행\n"
                "- **설치**: 터미널에서 `pkg install upget`으로 설치합니다.\n"
                "- **실행**: 런처에서 **UpGet 업스트림 설치기**(`bin/upget.elf`)를 실행하거나 터미널에서 `upget list`를 입력합니다."
            ),
        },
        "en": {
            "name": "UpGet Upstream Installer",
            "summary": "Native FreeModOS installer and runtime manager for 25 official upstream Win64 apps, AI browsers, AI CLIs, and runtimes via direct vendor HTTPS",
            "description": (
                "UpGet is an original MIT-licensed native FreeModOS `uitk` Rust (`no_std + alloc`, zero-float) upstream app installer and runtime manager. "
                "It never hosts or redistributes third-party binaries; after explicit user consent, it streams official releases straight from each vendor's HTTPS URL into `/home/apps-upstream/`.\n\n"
                "## Key Features\n"
                "- **25 Official Recipes**: Filter by `LLM/AI` (10), `Dev/3D` (6), `Browsers` (6, including Aside & Ego Lite), and `Runtimes` (3), check compatibility tiers (`Verified`, `Ready`, `Exp`), and install `Node.js`/`Python+uv`/`Mesa+DXVK` in one click.\n"
                "- **Constant-RAM Streaming**: Downloads 10–400+ MiB packages via native TLS and `write_file_bulk` in ~256 KiB RAM, verifies SHA-256 or file magic, and extracts ZIP/CRX3/TAR.GZ with `..` and zip-bomb guards.\n"
                "- **CLI & GUI Dual Mode**: Run `list`, `info`, `install --accept-license`, `verify`, `launch`, and `remove` headless or via the `900x600` GUI.\n\n"
                "## Zero-Rehosting & Execution\n"
                "- **Vendor Provenance**: Displays publisher, license, HTTPS URL, and non-affiliation notice before consent; launches via `/bin/peldr.elf` or `/bin/msiexec.elf`.\n\n"
                "## Shortcuts & Semantic UI\n"
                "- **Controls**: `Up`/`Down` select, `Space` consent, `Enter` install, `L` launch, `V` verify, `Alt+F4` quit; 50+ `ui-tree`/`ui-act` controls.\n\n"
                "## Installation & Launch\n"
                "- **Install**: Run `pkg install upget`, then open **UpGet** (`bin/upget.elf`) or run `upget list`."
            ),
        },
    }

    ko_len = len(upget_doc["ko"]["description"])
    en_len = len(upget_doc["en"]["description"])
    assert 950 <= ko_len <= 1350, f"upget ko.description len={ko_len} outside 950..1350"
    assert 1000 <= en_len <= 1450, f"upget en.description len={en_len} outside 1000..1450"
    assert upget_doc["ko"]["description"].count("## ") == 4
    assert upget_doc["en"]["description"].count("## ") == 4
    upget_path = WAVE_V06_DIR / "upget.json"
    upget_path.write_text(json.dumps(upget_doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    written.append(upget_path)
    print(f"  wave_v06/upget.json: ko={ko_len}c, en={en_len}c [OK]")

    # 2. All 23 up-* recipe metadata files (ko: 650-950 chars, en: 700-1000 chars, 4 '## ' sections)
    for r in recipes:
        rid = r["id"]
        m = by_id[rid]
        cp = RECIPE_COPY[rid]
        deps_ko = ", ".join(f"`{d}`" for d in r["deps"]) if r["deps"] else "없음(단독 실행)"
        deps_en = ", ".join(f"`{d}`" for d in r["deps"]) if r["deps"] else "None (standalone)"
        sha_ko = (
            f"고정 SHA-256(`{r['sha256'][:12]}...`) 검증"
            if r["sha256"]
            else "공식 HTTPS TLS + 파일 매직 헤더 검증"
        )
        sha_en = (
            f"pinned SHA-256 (`{r['sha256'][:12]}...`)"
            if r["sha256"]
            else "HTTPS TLS + file magic verification"
        )

        ko_desc = (
            f"**{r['title']}** 공식 업스트림 설치기(`{rid}`)는 {cp['ko_role']}를 벤더 공식 HTTPS에서 직접 내려받아 설치·실행하는 MIT 라이선스 UpGet 런처입니다. "
            f"FreeModOS는 제3자 바이너리를 호스팅·재배포하지 않으며 사용자 동의 후에만 공식 서버에서 직접 수신합니다.\n\n"
            f"## 공식 출처 및 라이선스\n"
            f"- **퍼블리셔 · 라이선스**: `{r['publisher']}` / `{r['license']}` (비제휴 공식 다운로드 레시피).\n"
            f"- **버전 · 무결성**: `{r['version']}`(약 {r['size_hint_mb']} MiB), {sha_ko} 후 `/home/apps-upstream/{rid}/`에 설치합니다.\n\n"
            f"## FreeModOS 호환성 및 실행\n"
            f"- **호환 티어 · 의존성**: `{tier_ko(r['compat_tier'])}` / 의존성: {deps_ko}.\n"
            f"- **실행 구성**: {cp['ko_extra']}\n\n"
            f"## 단축키 · 시멘틱 UI\n"
            f"- **단축키 · 제어**: `Space` 동의, `Enter` 설치, `L` 실행, `V` 검증, `Alt+F4` 종료 및 50+ `ui-tree`/`ui-act` 컨트롤을 지원합니다.\n\n"
            f"## 설치 및 실행\n"
            f"- **설치 · 실행**: `pkg install {rid}` 후 런처에서 실행하거나 `upget install {rid} --accept-license`를 사용합니다."
        )

        ver_en = r["version"] if r["version"] in ("stable", "latest") else f"v{r['version']}"
        en_desc = (
            f"**{r['title']}** (`{rid}`) is an MIT UpGet launcher fetching {cp['en_role']} directly from the vendor's HTTPS URL. "
            f"FreeModOS never hosts third-party binaries; explicit consent is required.\n\n"
            f"## Official Source & License\n"
            f"- **Vendor / License**: `{r['publisher']}` / `{r['license']}` (unaffiliated).\n"
            f"- **Release**: `{ver_en}` (~{r['size_hint_mb']} MiB), {sha_en} -> `/home/apps-upstream/{rid}/`.\n\n"
            f"## FreeModOS Compatibility\n"
            f"- **Tier / Deps**: `{tier_en(r['compat_tier'])}` / Deps: {deps_en}.\n"
            f"- **Runtime**: {cp['en_extra']}\n\n"
            f"## Shortcuts & Semantic UI\n"
            f"- `Space` consent, `Enter` install, `L` launch, `V` verify, `Alt+F4` quit; 50+ `ui-tree`/`ui-act` controls.\n\n"
            f"## Install & Launch\n"
            f"- `pkg install {rid}` or `upget install {rid} --accept-license`."
        )

        klen = len(ko_desc)
        elen = len(en_desc)
        assert 650 <= klen <= 950, f"{rid} ko.description len={klen} outside 650..950:\n{ko_desc}"
        assert 700 <= elen <= 1000, f"{rid} en.description len={elen} outside 700..1000:\n{en_desc}"
        assert ko_desc.count("## ") == 4, f"{rid} ko sections != 4"
        assert en_desc.count("## ") == 4, f"{rid} en sections != 4"

        ko_sum = f"{r['title']} 공식 업스트림 설치기 — {r['publisher']}({r['license']}) 공식 HTTPS 직접 다운로드·검증·실행"
        en_sum = f"Official upstream installer for {r['title']} — direct verified HTTPS download from {r['publisher']} ({r['license']})"
        assert 10 <= len(ko_sum) <= 200
        assert 10 <= len(en_sum) <= 200

        pkg_ver = RECIPE_VERSION_OVERRIDES.get(rid, PKG_VERSION)
        doc = {
            "app_id": rid,
            "category": m["category"],
            "target_scope": "common",
            "languages": "common,ko,en",
            "featured": bool(m.get("featured", False)),
            "notes_ko": f"v{pkg_ver} — {r['title']} {r['version']}({r['publisher']}, {r['license']}) 공식 HTTPS 직접 다운로드·무결성 검증·FreeModOS 런처 패키지",
            "ko": {
                "name": cp["ko_name"],
                "summary": ko_sum,
                "description": ko_desc,
            },
            "en": {
                "name": cp["en_name"],
                "summary": en_sum,
                "description": en_desc,
            },
        }
        out_p = WAVE_V06_DIR / f"{rid}.json"
        out_p.write_text(json.dumps(doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        written.append(out_p)
        print(f"  wave_v06/{rid}.json: ko={klen}c, en={elen}c [OK]")

    return written


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--skip-build", action="store_true", help="Reuse existing release ELF")
    ap.add_argument("--elf", type=Path, default=None, help="Path to prebuilt upget release ELF")
    ap.add_argument(
        "--skip-metadata",
        action="store_true",
        help="Skip rewriting catalog_rich/wave_v06/*.json metadata files",
    )
    ap.add_argument("--only", nargs="+", default=None, help="Build only the specified package IDs")
    args = ap.parse_args()
    only_set = set(args.only) if args.only else None

    elf_path, base_elf = build_upget_elf(args.skip_build, args.elf)
    if not INTEROP_CATALOG.is_file():
        raise SystemExit(f"Missing interop catalog JSON (run cargo test first): {INTEROP_CATALOG}")
    catalog = json.loads(INTEROP_CATALOG.read_text(encoding="utf-8"))
    manifest_ids = {a["id"] for a in json.loads(MANIFEST_PATH.read_text(encoding="utf-8"))["apps"]}
    recipes: list[dict] = [r for r in catalog["recipes"] if r["id"] in manifest_ids]
    assert len(recipes) == 25, f"Expected 25 manifest up-* recipes, got {len(recipes)}"

    print("\n==> Packaging hybrid-signed .fmp packages...")
    built_metas: list[dict] = []

    with tempfile.TemporaryDirectory(prefix="upget_pack_") as td:
        tdir = Path(td)

        # 1. Master upget .fmp
        if only_set is None or "upget" in only_set:
            master_notice = tdir / "upget-notice.txt"
            master_notice.write_text(make_upstream_notice(None), encoding="utf-8")
            meta = run_build_fmp(
                "upget",
                elf_path,
                [("upstream-notice.txt", master_notice)],
                f"v{UPGET_VERSION} — UpGet Official Upstream App Installer & Runtime Manager (pixel-fitted text layout, middle-ellipsized URLs, wrapped notes & logs)",
                version=UPGET_VERSION,
            )
            built_metas.append(meta)

        # 2. All up-* recipe packages (or filtered subset)
        for r in recipes:
            rid = r["id"]
            if only_set is not None and rid not in only_set:
                continue
            patched_bytes = patch_elf_sentinel(base_elf, rid)
            patched_elf = tdir / f"{rid}.elf"
            patched_elf.write_bytes(patched_bytes)
            validate_elfs(SDK, [patched_elf])

            expected_slot = SLOT_PREFIX + rid.encode("ascii") + b"\x00"
            assert patched_bytes.count(expected_slot) == 1, f"Patch verify failed for {rid}"

            recipe_file = tdir / f"{rid}.recipe.json"
            recipe_file.write_text(json.dumps(r, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            notice_file = tdir / f"{rid}.notice.txt"
            notice_file.write_text(make_upstream_notice(r), encoding="utf-8")

            r_ver = RECIPE_VERSION_OVERRIDES.get(rid, PKG_VERSION)
            meta = run_build_fmp(
                rid,
                patched_elf,
                [
                    ("recipe.json", recipe_file),
                    ("upstream-notice.txt", notice_file),
                ],
                f"v{r_ver} — Official upstream installer recipe for {r['title']} ({r['publisher']}, {r['license']})",
                version=r_ver,
            )
            built_metas.append(meta)

    total_fmp_bytes = sum(m["size"] for m in built_metas)
    if args.skip_metadata:
        print(
            f"\nALL DONE: {len(built_metas)} hybrid-signed .fmp packages "
            f"(total {total_fmp_bytes / 1024:.1f} KiB) [metadata untouched]!"
        )
    else:
        print(f"\n==> Writing & validating all 26 catalog_rich/wave_v06/*.json files...")
        wave_files = build_wave_v06_metadata(recipes)
        total_meta_bytes = sum(p.stat().st_size for p in wave_files)
        print(
            f"\nALL DONE: {len(built_metas)} hybrid-signed .fmp packages "
            f"(total {total_fmp_bytes / 1024:.1f} KiB) + "
            f"{len(wave_files)} wave_v06 JSON files ({total_meta_bytes / 1024:.1f} KiB total)!"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
