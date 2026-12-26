# RetroMod & RetroMod 3D 통합 설계서 (FreeModOS 공식 앱스토어 에뮬레이터 생태계)

- **작성일**: 2026-12-26
- **대상 저장소**:
  - 앱 1 (`RetroMod`): `FreeModOSApp` (`crates/retromod`, Track B 네이티브 `uitk` Rust, **100% 자체 MIT**)
  - 앱 2 (`RetroMod 3D`): Track A / GPU 가속 전용 별도 앱 (`win-runner` WHPX+FMVK Vulkan 1.3/D3D11 및 향후 실기 `drvhost`)
  - 호스트 플레이어 조이패드 브리지: `FreeModOS` (`utils/player-core/src/gamepad.rs`, `utils/mac-player/`, `utils/win-runner/`)
- **핵심 원칙**:
  1. **Zero-GPL / 상업적 무위험(MIT)**: `RetroMod` 본체는 100% 자체 MIT Rust (`no_std + alloc`)이며, 기본 번들 ROM은 코드·그래픽·사운드 에셋까지 전부 `CC0 / Public Domain / MIT / BSD / zlib / CC-BY 4.0` 검증본 및 자체 MIT 오리지널 ROM만 수록한다.
  2. **저작권 경계 엄수**: 상용 게임 ROM · BIOS · 불법 다운로드 링크 · 유저 간 ROM 파일 공유(P2P/게시판)는 절대 포함하지 않는다.
  3. **MAME64의 직관성 + 현대적 편의성**: 설명서 없이 설치 직후 0초 만에 플레이·관리·조이패드·코인·키맵·실행/실패 진단을 완료한다.

---

## 1. 주요 에뮬레이터 프론트엔드 UX 벤치마크 반영

| 레퍼런스 | 채택한 UX 강점 | 배제한 안티패턴 |
|---|---|---|
| **MAMEUI64 / Arcade64** | 3단 데스크톱 레이아웃(좌 필터 트리 · 중 상태 아이콘 리스트 · 우 스냅샷/상세), `F5` 원클릭 ROM 오딧, 더블클릭 즉시 실행, 아케이드 코인(`5`~`8`)·Start(`1`~`4`)·Service(`9`)·Test(`F2`)·DIP 스위치 | 수동 경로/스냅샷 설정, 구식 UI |
| **OpenEmu** | 폴더 투하 시 매직바이트+헤더+CRC32로 기종 자동 판별(코어 선택 제거), 썸네일 세이브 선반, 종료 시 자동 저장/이어하기 | 단일 OS 종속 |
| **DuckStation / PCSX2 (Qt)** | 파일명이 아닌 **CRC32 해시 기반 게임별 속성**, 플레이 중 `Esc`/`Tab` 퀵 오버레이, BIOS 누락 상세 진단 | 단일 기종 전용 |
| **Mesen2 / mGBA** | **실시간 되감기(Rewind)**, **배속(Fast-Forward)**, **소프트 패칭(IPS/BPS/UPS)** (원본 ROM 무훼손) | 멀티 시스템 통합 관리 부재 |
| **ares** | 전 기종 공유 글로벌 키맵, 세이브/로드 실수 방지 **1단계 Undo** | 라이브러리 관리 부재 |
| **LaunchBox / Playnite** | 리스트 ↔ 커버 그리드 전환, 즐겨찾기·최근 실행·플레이 타임 | 수동 외부 에뮬레이터 연결 |
| **RetroArch** | 공통 `EmuCore` 트레이트, 리플레이 입력 로그(`.inp`) | ❌ 코어 선로드 역순 UX, 중첩 메뉴 미로, 오버라이드 혼란 |

---

## 2. 2-앱 분할 구조 및 연동 규격

| 구분 | 앱 1: `RetroMod` | 앱 2: `RetroMod 3D` |
|---|---|---|
| **실행 트랙** | Track B 네이티브 `uitk` Rust (`x86_64-unknown-none`, MIT) | Track A Win64 PE / 향후 네이티브 GPU ABI |
| **렌더링** | CPU 소프트웨어 렌더링 (`ShmWindow` BGRX 고속 블릿) | Vulkan 1.3 / D3D11 (`FMVK` / `drvhost`) + x64 Dynarec |
| **대상 기종** | **Phase 1**: `CHIP-8`, `GB/GBC`, `NES`<br>**Phase 2**: `SMS/GG`, `GBA`, `SNES`<br>**Phase 3**: `Mega Drive`, 고전 아케이드(Z80/68000), `PS1(SW)`, `NDS(SW)` | **Phase 4**: `N64`, `PSP`, `Dreamcast`, `PS2`, `GameCube/Wii` |
| **공유 규격** | `/home/roms/`, `/home/.appdata/retromod/` (라이브러리 DB, 해시별 키맵/속성, `sessions.jsonl`, `failures.jsonl`, `stats.json`, `.rmpack` 합법 공유 번들) | `RetroMod`와 100% 동일 폴더·스키마 공유; `RetroMod` 목록에서 3D ROM 선택 시 `RetroMod 3D`로 자동 연계 |

---

## 3. UI & 조작 UX 명세 (`RetroMod`)

### 3.1 메인 3단 레이아웃 + 그리드 토글
- **상단 툴바**: 즉시 검색(`Ctrl+F` / `/`), `[F5 오딧]`, `[가져오기]`, `[키맵/패드]`, `[공유(.rmpack)]`, `[리스트/그리드 전환]`, `[실행/일시정지]`
- **좌측 트리(Sidebar)**:
  - 라이브러리: `★ 즐겨찾기`, `⏱ 최근 실행`, `✓ 실행 가능`, `🎁 기본 제공(CC0/MIT)`, `⚠ BIOS/누락`
  - 기종별: `CHIP-8`, `GB/GBC`, `NES`, `SMS/GG`, `GBA`, `SNES`, `Mega Drive`, `Arcade`, `PS1/NDS`, `3D 기종(→RetroMod 3D)`
  - 기록/진단: **`📜 실행 기록`**, **`❌ 실패 기록 (N)`**, **`📊 플레이 통계`**
- **중앙 뷰**: 상태 배지(`●` 실행 가능 / `▲` 패치·BIOS 참고 / `✕` 손상·누락) + 게임명 + 기종 + CRC32 + 플레이 시간 + 성공/실패 카운트
- **우측 인스펙터**: 스냅샷/마지막 세이브 썸네일, `[▶ 실행 (Enter)]`, `[↻ 이어하기]`, 오딧 상세, 적용 패치(IPS/BPS), 세이브 슬롯(1~8 + Undo), `[키맵]`, `[DIP]`, `[공유]`, 실패 시 원클릭 복구 액션

### 3.2 아케이드 코인 · DIP · 2단계 버튼 매핑
- **아케이드 전용 컨트롤**:
  - `Coin 1~4`: 기본 `5`/`6`/`7`/`8` + 조이패드 `Select/Back/Share` (60ms 실제 코인 펄스 에뮬레이션 + HUD `COIN +1` 표시 + 누적 코인 카운터 기록)
  - `1P~4P Start`: 기본 `1`/`2`/`3`/`4` + 조이패드 `Start/Options`
  - `Service` (`9`), `Test/DIP` (`F2`), `Tilt` (`T`), `Reset` (`F3`)
  - DIP 스위치 편집기: 난이도 · 잔기 · 코인당 크레딧 · 프리플레이 · 데모 사운드를 해시별 영구 저장
- **2단계 버튼 매핑 (전역 기종 기본 + 게임 해시별 오버라이드)**:
  - 원클릭 캡처 바인딩(3초 대기, 키보드/조이패드 동시 OR 바인딩 지원, 충돌 시 노란 배지 경고)
  - 격투/슈팅용 **동시 입력 매크로(AND)** + **연사(Turbo 10/15/30 Hz)**
  - 원클릭 프리셋: `아케이드 6버튼`, `네오지오 4버튼`, `슈팅(연사)`, `휴대용 2버튼`, `로컬 2P 키보드`
  - 실시간 입력 모니터(연결된 1P~4P 패드 상태, 눌린 버튼, 데드존 실시간 시각화)
  - 플레이 중 `Tab`/`Esc` 퀵 오버레이에서 게임을 끄지 않고 코인·키맵·필터·세이브 슬롯(1~8 + Undo)·되감기(`Backspace`)·배속(`Tab`) 즉시 조작

---

## 4. 실행 기록 & 실패 기록 영구 보존 스키마

모든 기록은 `/home/.appdata/retromod/history/` 아래에 append-only JSONL 및 집계 파일로 저장한다.

- **`sessions.jsonl`**: 성공·실패·강제종료를 포함한 모든 실행 시도 1건당 1줄
- **`failures.jsonl`**: `status != "OK"`인 실패·오딧 실패·코어 크래시만 별도 보관
- **`stats.json`**: ROM `crc32`별 총 실행 수, 성공 수, 실패 수, 누적 플레이 시간(초), 누적 코인 투입 수, 마지막 결과 코드

```json
{
  "run_id": 42,
  "started_ms": 1798290000000,
  "ended_ms": 1798290320000,
  "duration_sec": 320,
  "rom_title": "Chip8 Breakout (MIT)",
  "rom_path": "builtin://chip8/breakout.ch8",
  "crc32": "A1B2C3D4",
  "system": "CHIP-8",
  "core": "retromod-chip8-0.1.0",
  "bios": "none",
  "patch": "",
  "input_profile": "arcade-default",
  "pads_connected": 1,
  "coins_inserted": 3,
  "audio_ok": true,
  "status": "OK",
  "error_code": "",
  "error_detail": "",
  "recovery_hint": ""
}
```

### 실패 상태 코드 체계
| 코드 | 의미 | UI 우측 패널 원클릭 복구 액션 |
|---|---|---|
| `OK` | 정상 실행 및 종료 | `[다시 실행]`, `[이어하기]` |
| `AUDIT_FAIL` | ROM 손상·크기 초과·필수 BIOS 누락 | `[F5 재오딧]`, `[BIOS 안내 보기]` |
| `UNSUPPORTED` | 미지원 기종·매퍼(예: NES Mapper 미구현)·3D 기종 | `[RetroMod 3D 안내]`, `[지원 기종 보기]` |
| `PATCH_FAIL` | IPS/BPS 패치 형식 오류 또는 대상 CRC 불일치 | `[패치 끄고 재실행]` |
| `CORE_CRASH` | 에뮬레이터 코어 비정상 명령/예외 | `[기본 설정으로 재실행]`, `[진단 내보내기]` |
| `AUDIO_FALLBACK` | `audiosrv` 미연결로 무음 실행 | `[오디오 재연결 시도]` |
| `INTERRUPTED` | 비정상 종료(강제 종료 등) | `[자동 슬롯에서 이어하기]` |

---

## 5. 합법 관리·가져오기·공유(`.rmpack`) 및 공개 ROM 라이선스 정책

1. **합법 공유 번들 (`.rmpack`)**:
   - **포함 허용**: 세이브(`.sav`), 세이브스테이트, 리플레이 입력 로그(`.inp`), 키맵 프로필, IPS/BPS/UPS 차분 패치(원본 ROM 미포함), 검증된 CC0/MIT 홈브류.
   - **엄격 차단**: 상용 게임 ROM 및 BIOS 파일은 공유 패키지 생성 단계에서 확장자·해시·내장 태그 검사로 자동 제외.
2. **기본 번들 ROM 라이선스 검증 기준**:
   - 허용: `CC0-1.0`, `Public Domain`, `MIT`, `BSD`, `zlib`, `CC-BY 4.0`(출처·원문 동봉).
   - 금지: `mamedev.org/roms/` 비상업(NC) ROM, `CC-BY-NC`, `GPL/AGPL`, 저작권 미확인 ROM.
   - Phase 1 기본 번들: **자체 100% MIT 오리지널 ROM** (CHIP-8 4종, GB/GBC 2종, NES 2종 — 모두 실제 CPU 명령어·PPU/디스플레이·사운드·코인/입력 테스트를 구동하는 실행 가능한 바이너리 ROM) + 사용자가 `/home/roms/`에 CC0/MIT 공개 홈브류([chip8Archive](https://github.com/JohnEarnest/chip8Archive), [Tobu Tobu Girl](https://github.com/SimonLarsen/tobutobugirl), [PostBot](https://github.com/MasterIV/PostBot), [HonkeyPong](https://github.com/HonkeyKong/HonkeyPong) 등) 및 본인 소유 백업 ROM을 자유롭게 추가.

---

## 6. 호스트 플레이어 조이패드 브리지 & `[타 트랙 요청]`

### 6.1 즉시 동작 브리지 (메인 1 소유 경로 구현)
- **`utils/player-core/src/gamepad.rs`**: Mac/Win 공용 무의존 조이패드 상태머신 (`GamepadBridge`, 최대 4P, 16버튼 + 아날로그 스틱 2축×2 + 트리거, 데드존/히스테리시스, 아케이드 코인(`5`~`8`)·Start(`1`~`4`)·Service(`9`)·Test(`F2`)·Menu(`Tab`) 포함 프리셋 3종, 참조 카운팅 기반 다중 패드 키 추적, 분리/포커스 상실 시 자동 키 해제).
- **`utils/mac-player/`**: `GameController.framework` (`GCController` / `GCExtendedGamepad` / `GCMicroGamepad`) 기반 `shell/ShellGamepad.{h,mm}` + `src/player/mod.rs` C-ABI(`fm_mac_gamepad_*`) → `FMMetalGuestView` 포커스 시 60Hz 폴링하여 `[sess pushKeyCode:pressed:]`로 주입, 포커스 해제 시 즉시 전체 해제.
- **`utils/win-runner/`**: `xinput1_4.dll` / `xinput9_1_0.dll` 동적 로딩(`LoadLibraryW`) 기반 `src/gamepad.rs` → `src/display.rs` 프레임 루프에서 포커스 시 폴링하여 `kbd.send_key()`로 주입, `WM_KILLFOCUS` 시 즉시 전체 해제.

### 6.2 `[타 트랙 요청]` — 정식 네이티브 아날로그·진동 게임패드 파이프라인
메인 1 소유 경계(`utils/mac-player/**`, `utils/win-runner/**`, `utils/player-core/**`) 밖의 커널/프로토콜/Win32 레이어에 아래 확장 스펙을 요청합니다.

1. **`kernel/**` (입력 드라이버 트랙)**:
   - `kernel/src/virtio_input.rs` 및 USB HID 드라이버에 Gamepad/Joystick (`Usage Page 0x01`, `Usage 0x04/0x05`, `EV_KEY` `BTN_GAMEPAD` `0x130..0x13E`, `EV_ABS` `ABS_X..ABS_HAT0Y`) 전달 경로 추가.
2. **`shared/winproto/**` & `user/compsrv/**` & `user/uitk/**` (GUI 프로토콜 트랙)**:
   - `UiEvent::Gamepad { pad_id: u8, buttons: u16, lx: i16, ly: i16, rx: i16, ry: i16, lt: u8, rt: u8 }` 이벤트 추가 (네이티브 `RetroMod` 앱이 키보드 브리지 없이 4P 아날로그 스틱·트리거·핫플러그를 직접 수신).
3. **`win32/xinput1_4.c` & `win32/dinput8.c` (Win32 호환 트랙)**:
   - 커널 게임패드 장치 노드가 존재할 때 `XInputGetState(0..3)`가 실제 물리 패드 상태를 반환하도록 연결 (`MINDOW_XINPUT_VPAD=1` 가상 패드는 물리 패드 미연결 시 폴백 유지).
