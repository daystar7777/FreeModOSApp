# fmonto

프로그램 안에 넣어 쓰는, 온톨로지를 지원하는 저장소다. 읽기는 메모리에서 하고, 쓰기는 디스크에 확정한 뒤 메모리에 반영한다. FreeModOS에서 가장 잘 동작하게 만들되 다른 OS에서도 쓸 수 있게 한다. `fmonto`는 작업 이름이고 공개하기 전에 확정한다.

**2단계 Rust 저장 엔진(`no_std + alloc`, 외부 크레이트 0)이 구현·검증되어 있다.**

| 폴더 | 내용 |
|---|---|
| [`src/`](src/) | 순수 `no_std + alloc` 저장 엔진 (부분 상주 16 KiB 블록 캐시 + 256 KiB 슬랩, §6.4/§7.4-1/§7.6 프로덕션 복구, 선택적 `std` 호스트 어댑터) |
| [`tests/`](tests/) | 215개 `vectors.txt` 교차 검증(정상·2블록 저캐시), `vectors.py read` 양방향 검증, 8모드 정전 시험, 10만 회 손상 퍼징, §9 중단 기준 게이트 |
| [`docs/FORMAT.ko.md`](docs/FORMAT.ko.md) | 파일의 바이트 배치와, 정전에도 안전하도록 쓰고 읽는 순서. 이 문서가 기준이다 |
| [`spec/`](spec/) | 문서를 그대로 옮긴 파이썬 참조 구현, 실제 바이트로 정전과 고장을 흉내 내는 시험, 엔진이 대조할 시험값(`vectors.txt`, 저장소 215개) |
| [`model/`](model/README.ko.md) | 쓰기 순서의 규칙만 뽑아, 작은 저장소에서 가능한 모든 정전 시점을 훑는 모형 |

## 시험

```sh
cargo test --locked --manifest-path shared/fmonto/Cargo.toml --features std --release   # L1+L2+L5 (215벡터×2, 양방향, 8모드 정전, 10만 퍼징, §9 게이트)
cargo check --manifest-path shared/fmonto/Cargo.toml --target x86_64-unknown-none       # 순수 no_std + alloc 빌드 확인
cargo test --manifest-path kernel/Cargo.toml --lib fmonto_fat32                         # L3 커널 실제 FAT32 + FMJNL001 드라이버 정전 시험
python3 -B tools/fmonto_crash/run.py --cycles 20 --fmjnl-cycles 10                      # L4 QEMU NBD 5종 고장 주입 게스트 종단 시험
python3 -B -m unittest discover -s shared/fmonto/spec -p 'test_*.py'                    # 파이썬 참조 구현 단위 시험 (~25초)
python3 -B shared/fmonto/model/run.py quick                                             # 정전 상태 모형 검증
```

정전 시험의 종류는 다음과 같다. 마지막 두 가지는 형식이 다 지켜 주지 못하는 환경이라, 무엇을 잃을 수 있는지까지 함께 확인한다.

| 종류 | 흉내 내는 것 |
|---|---|
| `cuts` | 쓰는 도중의 정전. 복구하다가 또 꺼지는 경우를 포함한다 |
| `blinks` | 정전, 그리고 한 번 여는 동안만 읽히지 않는 섹터 |
| `flaky` | 정전, 그리고 얼마 동안 가끔만 읽히거나 전혀 읽히지 않는 섹터 |
| `faults` | 정전, 실패하는 쓰기, 불량 섹터, 잃어버린 헤더와 파일, 잘못 쓴 프레임, 되살아난 옛 헤더 |
| `dead` | 끝내 쓸 수 없는 섹터 하나 |
| `full` | 자리를 클러스터 단위로 내주는 작은 볼륨. 파일 하나를 잃은 사이에 남이 자리를 차지하는 경우를 포함한다 |
| `shifted` | 볼륨이 디스크의 4 KiB 블록과 어긋남 |
| `noflush` | 플러시를 무시하는 디스크 |

손상을 알리면 프로그램이 할 일(문서 9.3절)까지 흉내 낸다. 보여 준 것보다 더 잃지 않는지, 도중에 꺼져도 이어지는지 확인한다.

여기 있는 것은 모두 흉내 낸 디스크에서의 시험이다. FreeModOS나 실제 디스크에서 실행한 결과는 아직 없다.

## 라이선스

이 폴더는 [MIT](LICENSE-MIT)와 [Apache-2.0](LICENSE-APACHE) 가운데 고르는 쪽으로 쓸 수 있다(`MIT OR Apache-2.0`). 저장소의 나머지 부분에 적용되는 FreeModOS-1.0과 다르다. 이 폴더의 코드는 밖의 코드를 끌어 쓰지 않는다.
