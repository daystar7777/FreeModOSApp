# fmonto-onto

[`fmonto`](../fmonto/README.ko.md) 저장 엔진 위에 올라가는 순수 `no_std + alloc` 온톨로지 층이다. 외부 크레이트 의존성이 전혀 없고(`fmonto` 경로 의존성 하나만 사용), FreeModOS 사용자 공간과 호스트 표준 환경(`--features std`) 양쪽에서 동일하게 동작한다.

## 구성

| 파일 | 역할 |
|---|---|
| [`src/lib.rs`](src/lib.rs) | 9개 물리 테이블 상수(`FORMAT.ko.md` §12), 예약 어휘 ID(`1..=63`), 핵심 자료형(`TermVal`, `Fact`, `OntoOp`, `QueryResult`, `OntoError`) |
| [`src/codec.rs`](src/codec.rs) | 1~9B 순서 보존 가변 정수(`OrderVarint`), 그래프 상대 압축(`pack_rel`/`unpack_rel`), 9개 테이블 키·값 직렬화 |
| [`src/schema.rs`](src/schema.rs) | 스키마 컴파일러 — `(속성, 방향)` 포함 클로저, 클래스 계층 클로저, 4종 스키마 거부 규칙 |
| [`src/reason.rs`](src/reason.rs) | 질의 시점 지연 추론 — `subClassOf`/`equivalentClass`/`subPropertyOf`/`equivalentProperty`/`inverseOf`/`Symmetric`/`Transitive` 1+홉 BFS, 순환 안전, 단일 근거(`Proof`) |
| [`src/validate.rs`](src/validate.rs) | 커밋 전 증분 검사기 — `Datatype`, `Domain`, `Range`, `MinCount`, `MaxCount`, `UniqueKey`, `Acyclic`(`MAX_ACYCLIC_VISITS = 65_536`), `Reject`/`Report` 모드, `Store`/`Graph` 범위 |
| [`src/query.rs`](src/query.rs) | `OntoStore<E, C>` 수명주기, `Retract`/`Invalidate`/`Purge`/`ReplaceGraph` 원자적 커밋, 7개 질의 API(`search`, `scan`, `reach`, `recent`, `first_of`, `changes`, `explain`) |
| [`src/io.rs`](src/io.rs) | 무손실 JSON Lines 가져오기·내보내기, N-Quads 내보내기, D31 레코드 파서 |

## 9개 물리 테이블

`1: term`, `2: text`, `3: spo`, `4: pos`, `5: gs`, `6: commit`, `7: name`, `8: meta`, `9: time`.

## 시험

```sh
cargo test --locked --manifest-path shared/fmonto-onto/Cargo.toml --features std --release
cargo check --manifest-path shared/fmonto-onto/Cargo.toml --target x86_64-unknown-none
```

- `tests/o1_core_and_io.rs`: 코덱·스키마 거부·3종 제거(`Purge` 0바이트)·7종 질의·JSONL/N-Quads 왕복·단일 사실 커밋 `4 KiB / 1 flush`
- `tests/o2_reason_oracle.rs`: 무작위 저장소 6,000개 · 질의 111만 회 · 근거 2,540건 단순 고정점 추론기 대조 (차이 0)
- `tests/o3_validate_oracle.rs`: 무작위 거래 20,000건 전체 재검사기 대조 (놓침 0, 오경보 0)
- `tests/o5_stage3_gate.rs`: 결합 엔진 코드 10,000줄 이하 게이트, `ReplaceGraph` + 재열기 정합, 스키마 소급 검증 및 AI 에이전트 작업 메모리 워크플로

## 라이선스

[MIT](LICENSE-MIT) 또는 [Apache-2.0](LICENSE-APACHE) 가운데 선택할 수 있다(`MIT OR Apache-2.0`). FreeModOS-1.0 코드를 끌어 쓰지 않는다.
