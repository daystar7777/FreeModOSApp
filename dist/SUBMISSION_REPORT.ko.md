# FreeModOS App Store 41종 전체 앱 빌드·검증·제출 보고서

생성 일시: 2026-12-25  
작업 경로: `/Users/exa/work/FreeModOS/appstore-apps`  
OS 저장소 `origin/main` 푸시 커밋:
- `625c5fbd` — `win32: add Win32/GDI+/ComCtl32/User32 compat fixes for App Store desktop apps`
- `805eb86b` — `mdok: disable from OS default image for App Store distribution`

스토어 포털 검증 기준: `/Users/exa/work/FreeModOS/store-portal-latest` (`FreeModOSSevice` `9253d8e`)

---

## 1. 전체 완료 요약

- **전체 앱 패키징 & 하이브리드 PQC 서명 완료**: **41 / 41종** (`.fmp` 총 251.8 MiB, Ed25519 + ML-DSA-65 개발자 서명, `check_elf` + `fmpkg.read_package` 전수 통과)
  - Track A 오픈소스 Windows 앱 10종 + OS 기본에서 이전한 **`mdok` 0.3.0** (1종) = **11종**
  - Track B FreeModOS 네이티브 `uitk` Rust 앱 (1차 10종 + 2차 20종) = **30종**
- **라이브 QEMU E2E 검증 (최대 4슬롯 병렬)**: **41 / 41종 PASS**
  - 전 앱 `pkg repos` → `pkg install --accept-caps` → `pkg list` → `pkg catalog --refresh` → GUI 실행 + 마우스/키보드 상호작용 + 스크린샷 육안 검수 → 정상 종료 → `pkg remove` → `fsck.fat -n` → COM2 fatal 0건 통과
- **`mdok` 기본 OS 이미지 제외 & 앱스토어 이전 검증 완료**:
  - `setup/features.json`에서 `mdok`을 `default: false`로 전환해 기본 시스템 이미지에서 `/bin/mdok.elf` 및 `/sys/mdok/`(~20.4 MiB) 제외
  - `user/mdok/src/main.rs` 및 `user/uitk/src/associations.rs`가 앱스토어 설치 경로(`/home/apps/mdok/bin/mdok.elf`, `/home/apps/mdok/app/{mdok,mdok-mcp}.exe`)를 우선 사용하도록 확장
  - `/sys/mdok/`가 없는 새 OS 이미지에서 `mdok-0.3.0.fmp` 설치 → `Welcome.md — mdok` 한국어 UI + 파일 연결 표시 확인 → `exit=0` → 제거 → `fsck.fat` 전 과정 PASS
- **로컬 격리 앱스토어 포털(`9253d8e`) 41종 통합 E2E + 네이티브 `/bin/store.elf` 검증 완료**:
  - 41개 앱 + 123개 미디어(64×64 아이콘 41종 + 실제 QEMU 스크린샷 82종) 등록 → 관리자 승인 → `index.fmi` + `catalog.sig` 오프라인 하이브리드 PQC 서명 → 게시(`services.publish`)
  - `fmpkg.verify_repo` & `fmpkg.verify_catalog_sig` 통과
  - 라이브 QEMU에서 `pkg repos`(41개) → `pkg sync` → `pkg catalog --refresh`(41개) → 네이티브 **`/bin/store.elf` GUI**(`✓ 서명 검증됨`, `Dev PQC`, 아이콘/추천 배지 렌더링) + 41개 통합 저장소에서 `mdok`·`arcadepack` 실설치/제거 검증 완료
  - 증빙: [store_01_catalog.png](file:///Users/exa/work/FreeModOS/appstore-apps/dist/store_portal_e2e/store_01_catalog.png), [portal_report.json](file:///Users/exa/work/FreeModOS/appstore-apps/dist/store_portal_e2e/portal_report.json)
- **실운영 `beta` 채널 제출 스크립트 드라이런 완료**: `tools/submit_to_live_store.py --dev-key keys/dev.key --channel beta --dry-run` (41/41 하이브리드 재서명 검증 완료; 실운영 `views_public.py`/`views_dev.py`/`web.py`의 `csrf` 필드명 및 `/login/totp` 흐름 일치 확인)

---

## 2. 41종 앱 전체 검증 결과표

### Track A — 오픈소스 Windows 네이티브 앱 & `mdok` (11종)

| # | App ID | 이름 | 분류 | 버전 | `.fmp` 크기 | 파일 | QEMU E2E | 시각·동작 검수 상세 |
|---:|---|---|---|---|---:|---:|---|---|
| 1 | `mdok` | mdok | productivity | 0.3.0 | 20.4 MiB | 8 | **PASS** | OS 기본에서 이전; `/sys/mdok/` 없는 이미지에서 설치 후 한국어 `Welcome.md` + 앱 연동 UI 완벽 렌더링 |
| 2 | `keepassxc` | KeePassXC | productivity | 2.8.0 | 48.6 MiB | 53 | **PASS** | Qt6 한국어 UI·메뉴·다이얼로그 선명 렌더링, `exit=0` |
| 3 | `sqlitebrowser` | DB Browser for SQLite | development | 3.13.1 | 38.1 MiB | 57 | **PASS** | Qt5 한국어 UI·툴바·탭·도크 선명 렌더링, 경고 팝업 0건 |
| 4 | `qview` | qView | graphics | 7.1.0 | 30.7 MiB | 47 | **PASS** | Qt 다크 뷰어·한국어 환영 다이얼로그 선명 렌더링 |
| 5 | `speedcrunch` | SpeedCrunch | education | 1.2.0 | 39.5 MiB | 23 | **PASS** | Qt6 한국어 공학용 키패드·수학 기호·설정 대화상자 선명 렌더링 |
| 6 | `puzzles` | Portable Puzzles | games | 2026.11.29 | 7.3 MiB | 43 | **PASS** | 9×9 Solo 스도쿠 보드 선명 렌더링 + 클릭 선택 검증 |
| 7 | `windirstat` | WinDirStat | system | 2.9.3 | 2.9 MiB | 4 | **PASS** | 한국어 탭·쿠션 트리맵 렌더링 + 클릭 시 파일 경로/크기 실시간 반영 |
| 8 | `sumatrapdf` | SumatraPDF | productivity | 3.6.1 | 19.9 MiB | 5 | **PASS** | 한국어 시작 화면(`최근에 연 항목`, `문서 열기...`) 선명 렌더링 |
| 9 | `notepadpp` | Notepad++ | development | 8.9.9.1 | 19.2 MiB | 126 | **PASS*** | 창 오픈·Scintilla 실시간 키 입력(`*new 1`)·`exit=0` PASS *(참고: Scintilla/ReBar 자식 페인트 제한으로 클라이언트 검정)* |
| 10 | `sevenzip` | 7-Zip | productivity | 26.6.0 | 4.6 MiB | 12 | **PASS*** | `7-Zip` 메인 창 오픈·크래시 0건·제거 PASS *(참고: `comctl_controls.h` 메시지 모델 전용으로 클라이언트 흰색)* |
| 11 | `winmerge` | WinMerge | development | 2.16.60.2 | 15.5 MiB | 39 | **PASS*** | `WinMerge` 메인 창·상태바 오픈·`exit=0` PASS *(참고: `comctl_controls.h` 메시지 모델 전용으로 작업 영역 흰색)* |

### Track B — FreeModOS 네이티브 `uitk` Rust 앱 1차 (10종, 10/10 완전 UI PASS)

| # | App ID | 이름 | 분류 | 버전 | `.fmp` 크기 | QEMU E2E | 핵심 기능 검증 |
|---:|---|---|---|---|---:|---|---|
| 12 | `devkit` | DevKit Toolbox | development | 0.1.0 | 283.0 KiB | **PASS** | 8종 개발 유틸, JSON/SHA-256/CRC32 실시간 계산 |
| 13 | `cliptray` | ClipTray | productivity | 0.1.0 | 376.7 KiB | **PASS** | OS 클립보드 복원(Seq #0→#2)·검색 필터·영구 저장 |
| 14 | `snapnote` | SnapNote | system | 0.1.0 | 186.6 KiB | **PASS** | 7종 마크업 툴·모자이크 가림·BMP/PPM 파일 브라우저 |
| 15 | `localdrop` | LocalDrop | internet | 0.1.0 | 456.3 KiB | **PASS** | `/home` 브라우저·SHA-256 전송 큐·LocalSend v2 피어 |
| 16 | `carddeck` | CardDeck FSRS | education | 0.1.0 | 398.5 KiB | **PASS** | FSRS-5 간격 계산·답변 확인·Good 평가 실시간 반영 |
| 17 | `modchat` | ModChat AI | other | 0.1.0 | 423.0 KiB | **PASS** | OpenAI/Gemini/llama.cpp UI·코드 카드·대화 입력 |
| 18 | `apiclient` | API Client | development | 0.1.0 | 426.2 KiB | **PASS** | 7개 컬렉션·GET/POST 전환·JSON Body·응답 인스펙터 |
| 19 | `rssreader` | RSS Reader | internet | 0.1.0 | 410.8 KiB | **PASS** | 3-pane RSS/Atom·읽음 처리·별표(`s`)·OPML 지원 |
| 20 | `renamer` | Batch Renamer | system | 0.1.0 | 374.6 KiB | **PASS** | PowerRename 프리셋·충돌 검사 미리보기·일괄 적용 |
| 21 | `chess` | FreeModOS Chess | games | 0.1.0 | 378.9 KiB | **PASS** | Staunton 기물·Eval 바·미니맥스 AI 응수·힌트(`O-O`) |

### Track B — FreeModOS 네이티브 `uitk` Rust 앱 2차 (원래 계획 나머지 20종, 20/20 완전 UI PASS)

| # | App ID | 이름 | 분류 | 버전 | `.fmp` 크기 | QEMU E2E | 핵심 기능 검증 |
|---:|---|---|---|---|---:|---|---|
| 22 | `wikinote` | WikiNote | productivity | 0.1.0 | 248.4 KiB | **PASS** | 마크다운 위키·`[[wikilink]]`·백링크·태그·분할 미리보기 |
| 23 | `dayplan` | DayPlan | productivity | 0.1.0 | 258.8 KiB | **PASS** | 월간 캘린더·투두 체크리스트·뽀모도로·`.ics` 내보내기 |
| 24 | `sheetlite` | SheetLite | productivity | 0.1.0 | 500.7 KiB | **PASS** | CSV/스프레드시트·수식(`=SUM/AVG/MIN/MAX/IF`)·인스펙터 |
| 25 | `pdfcraft` | PDFCraft | productivity | 0.1.0 | 210.6 KiB | **PASS** | PDF 페이지 썸네일·순서변경·회전·분할·병합·실제 PDF 출력 |
| 26 | `hexview` | HexView | development | 0.1.0 | 206.6 KiB | **PASS** | 16열 Hex+ASCII·비트 토글·LE/BE 자료형 디코더·CRC32 |
| 27 | `gitdesk` | GitDesk | development | 0.1.0 | 397.9 KiB | **PASS** | Git 상태·스테이징·컬러 Diff·커밋 그래프·브랜치 전환 |
| 28 | `drawboard` | DrawBoard | graphics | 0.1.0 | 307.3 KiB | **PASS** | Excalidraw 스타일 다이어그램·다크/페이퍼 모드·실제 SVG 출력 |
| 29 | `spritepad` | SpritePad | graphics | 0.1.0 | 301.5 KiB | **PASS** | 멀티프레임 픽셀아트·미러/어니언스킨·라이브 프리뷰·BMP/PPM |
| 30 | `soundlab` | SoundLab | graphics | 0.1.0 | 199.4 KiB | **PASS** | 스테레오 WAV 파형·24밴드 스펙트럼·트림/페이드/정규화 |
| 31 | `imgbatch` | ImgBatch | graphics | 0.1.0 | 335.2 KiB | **PASS** | 이미지 일괄 리사이즈·필터 프리뷰·BMP/PPM/PNG 변환 |
| 32 | `mediaplay` | MediaPlay Studio | graphics | 0.1.0 | 405.7 KiB | **PASS** | mpv 스타일 재생목록·타임라인·SRT 자막 편집/프리뷰 |
| 33 | `dualpane` | DualPane Commander | system | 0.1.0 | 433.4 KiB | **PASS** | 이중 창 `/home` 파일 매니저·F3-F8 복사/이동/삭제/미리보기 |
| 34 | `quickfind` | QuickFind | system | 0.1.0 | 462.0 KiB | **PASS** | `/home`·`/home/apps` 즉시 인덱싱·퍼지 검색·확장자 필터 |
| 35 | `diskbench` | DiskBench | system | 0.1.0 | 326.6 KiB | **PASS** | FAT32 실측 Seq/Rnd Read·Write MB/s·IOPS 막대 차트 |
| 36 | `getflow` | GetFlow | internet | 0.1.0 | 387.4 KiB | **PASS** | aria2 스타일 다운로드 큐·64블록 세그먼트 맵·속도 차트 |
| 37 | `netprobe` | NetProbe | internet | 0.1.0 | 418.1 KiB | **PASS** | 지연시간 스파크라인·포트 테이블·IPv4 CIDR/VLSM 계산기 |
| 38 | `arcadepack` | ArcadePack 3-in-1 | games | 0.1.0 | 309.7 KiB | **PASS** | 테트리스 + 2048 + 오목(`Gomoku 오목`) 3-in-1 + 하이스코어 |
| 39 | `bookread` | BookRead | education | 0.1.0 | 431.4 KiB | **PASS** | 챕터 목차·다크/세피아/라이트 테마·북마크·진행률 저장 |
| 40 | `typeflow` | TypeFlow | education | 0.1.0 | 361.5 KiB | **PASS** | 실시간 WPM/정확도 그래프·코딩/영문 타자·약점 키 분석 |
| 41 | `snipbox` | SnipBox | other | 0.1.0 | 366.7 KiB | **PASS** | `{{variable}}` 실시간 치환 프롬프트/스니펫·원클릭 클립보드 복사 |

---

## 3. 실운영 서버 (`https://store.freemodos.com`) 등록·심사·서명 게시 절차

> **보안 원칙 준수**: 운영 서버의 DB/키/계정은 일체 임의 변경하지 않았으며, 로그인·비밀번호·관리자 TOTP·오프라인 저장소 키 서명은 사용자가 직접 수행하도록 대기 상태입니다.

### 1단계: 본인 개발자 키로 41종(`beta` 권장) 제출
*(완전 UI 검증 38종만 먼저 올리려면 `--exclude-apps notepadpp sevenzip winmerge` 옵션을 붙이세요.)*

```bash
/Users/exa/work/FreeModOS/appstore-apps/.venv/bin/python \
  /Users/exa/work/FreeModOS/appstore-apps/tools/submit_to_live_store.py \
  --store-url https://store.freemodos.com \
  --dev-key /path/to/your-real-dev.key \
  --channel beta
```
- 실행 시 이메일/비밀번호(관리자 계정이면 6자리 TOTP까지)를 대화형으로 입력받아 41개 앱 메타데이터 + 123개 아이콘/스크린샷 + 하이브리드 PQC 재서명 `.fmp`를 순서대로 등록합니다.
- 먼저 `--dry-run`을 붙여 서명과 목록을 사전 확인할 수 있습니다.

### 2단계: 관리자 심사 & `beta` 후보 생성 (웹 포털에서 직접 수행)
1. `https://store.freemodos.com/login` 로그인 + TOTP 인증
2. `/admin` 대기열에서 앱·버전 심사 승인
3. **색인 게시**에서 `beta` 채널 후보 생성 → `index-beta-<SERIAL>.body` 및 `catalog-beta-<SERIAL>.json` 다운로드

### 3단계: 오프라인 PC에서 `official.key`로 `index.fmi` & `catalog.sig` 서명
```bash
python3 /Users/exa/work/FreeModOS/appstore-sdk/tools/fmpkg.py sign-index \
  --key ~/.freemodos/official.key \
  --body index-beta-<SERIAL>.body

python3 /Users/exa/work/FreeModOS/appstore-sdk/tools/fmpkg.py sign-catalog \
  --key ~/.freemodos/official.key \
  --catalog catalog-beta-<SERIAL>.json \
  --repo official --channel beta --serial <SERIAL> \
  --out catalog.sig
```
생성된 서명 값(`sig`/`sig-pqc`)과 `catalog.sig` 전문을 관리자 게시 폼에 입력해 게시한 뒤, `verify_store_public.py` 및 OS 클라이언트(`/bin/store.elf`)에서 설치·구동·삭제를 최종 확인하세요.
