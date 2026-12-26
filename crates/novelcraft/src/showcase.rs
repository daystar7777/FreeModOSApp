//! NovelCraft — Preloaded bilingual/Korean sci-fi novella showcase:
//! **"궤도의 시계공 / The Orbital Clockmaker"**
//! 4 Chapters, 6 Scenes, 4 Story Bible Character/World cards, opening on Scene 1.2.

use alloc::{string::String, vec, vec::Vec};

use crate::model::{BibleCard, BibleKind, ChapterMeta, Scene, SceneSnapshot, SceneStatus, TextMetrics};

pub const SHOWCASE_TITLE: &str = "궤도의 시계공 / The Orbital Clockmaker";
pub const SHOWCASE_AUTHOR: &str = "한서윤 (Seoyun Han)";
pub const SHOWCASE_GENRE: &str = "Hard Sci-Fi Novella";
pub const SHOWCASE_ACTIVE_SCENE_ID: u32 = 2; // Scene 1.2
pub const SHOWCASE_DAILY_GOAL: usize = 2500;

pub fn build_showcase_chapters() -> Vec<ChapterMeta> {
    vec![
        ChapterMeta {
            number: 1,
            title: String::from("제1장 침묵의 진자 / Ch.1 The Silent Pendulum"),
        },
        ChapterMeta {
            number: 2,
            title: String::from("제2장 궤도의 균열 / Ch.2 Fracture in Orbit"),
        },
        ChapterMeta {
            number: 3,
            title: String::from("제3장 유리 천문대 / Ch.3 The Glass Observatory"),
        },
        ChapterMeta {
            number: 4,
            title: String::from("제4장 자정의 공명 / Ch.4 Midnight Resonance"),
        },
    ]
}

pub fn build_showcase_scenes() -> Vec<Scene> {
    let s1_body = String::from(
        "지구 정지궤도 상공 35,786킬로미터, 크로노스-7 궤도정거장의 회전 링은 0.38G의 잔잔한 인공 중력 속에서 밤낮없이 돌고 있었다.\n\n\
         한민재는 중앙 시계탑의 유리 격벽 너머로 세슘 원자시계 배열을 바라보았다. 새벽 02시 14분, 달 중계소로 향하던 광신호의 위상이 미세하게 어긋났다. 누구도 눈치채지 못할 찰나였지만, 10년째 정거장의 기준시를 조율해 온 시계공의 귀에는 그 침묵이 천둥처럼 울렸다.\n\n\
         At 02:14 UTC, Kronos-7 drifted four milliseconds behind Earth Standard Time — an impossibility inside a triple-redundant cesium vault.",
    );

    let s2_body = String::from(
        "관측갑판 B4의 곡면 유리 너머로 지구의 야간 경계선이 푸른 실처럼 번져 나갔다. 한민재는 작업복 가슴 주머니에서 할아버지가 남긴 황동 회중시계를 꺼냈다. 무중력 구간에서도 멈추지 않도록 개조된 헤어스프링이 그의 손바닥 위에서 규칙적인 박동을 새겼다.\n\n\
         \"아리아-9, 마지막 동기화 로그를 다시 띄워 줘.\" 민재가 낮게 말했다.\n\n\
         천장의 광섬유 링이 부드러운 호박색으로 점멸했다. \"기준시 편차 0.004초가 누적되었습니다, 민재 씨. 단순한 태양풍 간섭은 아닙니다.\" 아리아-9의 목소리는 평소보다 반 박자 느렸다. 마치 스스로 숨기고 있는 시각을 계산하듯.\n\n\
         Minjae held the brass pocket watch against the viewport glass. Its mechanical escapement clicked steadily — tick, tick, tick — refusing to obey the corrupted quantum beacon humming beneath the deck.\n\n\
         \"태엽은 거짓말을 하지 않아,\" 그가 중얼거렸다. \"누군가 정거장의 시간을 의도적으로 늦추고 있어.\"",
    );

    let s2_snap_body = String::from(
        "관측갑판 B4에서 한민재는 할아버지의 회중시계를 꺼내 아리아-9의 0.004초 동기화 오차를 확인한다. 초고 스케치 버전.",
    );
    let s2_snap_chars = TextMetrics::from_text(&s2_snap_body).chars_with_spaces;

    let s3_body = String::from(
        "서유나는 적도 엘리베이터 3번 계류 앵커로 내려가는 정비 리프트에 몸을 실었다. 케이블 전체를 타고 전해지는 저주파 진동이 강철 장갑 너머까지 스며들었다.\n\n\
         \"도킹 클램프 압력은 정상인데, 공명 주파수가 0.4헤르츠 낮아졌어.\" 유나가 통신 채널로 보고했다. 어둠 속 앵커 패널을 열자, 공식 설계도에는 없는 구리 코일 브리지가 광타이밍 버스 옆에 정교하게 납땜되어 있었다.\n\n\
         Someone on the night shift had spliced an analog delay loop straight into Node-3's optical timing bus.",
    );

    let s4_body = String::from(
        "정비실 작업대 위에 세슘 로그 출력지와 회중시계의 음향 파형이 나란히 펼쳐졌다. 민재와 유나는 두 그래프가 정확히 4밀리초 간격으로 교차하는 지점을 손가락으로 짚었다.\n\n\
         \"이 지연이 48시간만 더 쌓이면,\" 유나가 숨을 삼켰다. \"개기일식 창 동안 보급선 랑데부 궤도가 12킬로미터 어긋나. 정거장 도킹 게이트가 완전히 닫혀 버려.\"\n\n\
         \"단순 사고가 아니야. 시간 지연을 설계한 사람은 크로노스-7 내부 구조를 손바닥처럼 아는 인물이다.\" 민재는 낡은 확대경을 눈에 끼우며 유리 천문대 쪽을 올려다보았다.",
    );

    let s5_body = String::from(
        "회전 링 최상단의 유리 천문대. 반스 소장은 지구의 새벽빛을 등진 채 묵묵히 궤도 차트를 바라보고 있었다.\n\n\
         \"민재 군, 지구 본부가 보급선 대신 군용 감시 위성으로 크로노스-7의 기준시를 강제 이관하려 한다는 걸 아나?\" 반스 소장의 목소리가 서늘하게 가라앉았다. \"4밀리초의 오차는 정거장을 지키기 위한 마지막 방화벽이었네.\"\n\n\
         Vance's confession reframes the sabotage: delaying the handshake buys seventy-two hours before orbital autonomy is permanently revoked.",
    );

    let s6_body = String::from(
        "개기일식의 그림자가 태평양을 가로질러 크로노스-7을 덮었다. 자동 동기화 서보가 동결된 칠흑 같은 90초 동안, 민재는 수동 탈진기 레버를 잡았다.\n\n\
         귀에 대어 둔 황동 회중시계의 박동에 맞춰 그가 한 박자씩 광게이트를 열자, 유나가 계류 앵커의 위상을 되살렸고 아리아-9가 정거장 전체의 시계를 자정 00:00:00에 다시 맞물렸다.\n\n\
         When sunlight returned over the curved horizon, Kronos-7 ticked on its own heartbeat — synchronized to Earth, yet finally free.",
    );

    vec![
        Scene {
            id: 1,
            chapter: 1,
            title: String::from("1.1 침묵의 궤도 / Silent Orbit"),
            status: SceneStatus::Final,
            synopsis: String::from("크로노스-7 중앙 시계탑에서 0.004초의 기준시 이탈이 최초 감지된다."),
            notes: String::from("도입부 톤: 차갑고 정밀한 하드 SF 분위기 + 기계식 시계 모티프 확립."),
            body: s1_body,
            snapshots: Vec::new(),
        },
        Scene {
            id: 2,
            chapter: 1,
            title: String::from("1.2 멈춘 회중시계 / The Stopped Pocket Watch"),
            status: SceneStatus::Draft,
            synopsis: String::from("관측갑판 B4에서 민재가 회중시계와 아리아-9의 로그를 대조하며 인위적 시간 지연을 의심한다."),
            notes: String::from("아리아-9의 미묘한 망설임을 대사 리듬으로 암시할 것. 원고지 3매 분량 목표."),
            body: s2_body,
            snapshots: vec![SceneSnapshot {
                tag: String::from("v1 Initial Outline Draft"),
                body: s2_snap_body,
                chars_with_spaces: s2_snap_chars,
            }],
        },
        Scene {
            id: 3,
            chapter: 2,
            title: String::from("2.1 적도 엘리베이터 / Equatorial Elevator"),
            status: SceneStatus::Revised,
            synopsis: String::from("유나가 3번 계류 앵커에서 비인가 아날로그 지연 코일을 발견한다."),
            notes: String::from("물리적 공명 진동과 무중력 정비 감각을 생생하게 묘사."),
            body: s3_body,
            snapshots: Vec::new(),
        },
        Scene {
            id: 4,
            chapter: 2,
            title: String::from("2.2 0.004초의 틈 / A 4ms Fracture"),
            status: SceneStatus::Draft,
            synopsis: String::from("민재와 유나가 48시간 뒤 개기일식 도킹 창이 닫히는 치명적 연쇄 오차를 계산한다."),
            notes: String::from("타임리밋(48시간) 제시로 2막 긴장감 고조."),
            body: s4_body,
            snapshots: Vec::new(),
        },
        Scene {
            id: 5,
            chapter: 3,
            title: String::from("3.1 유리 천문대 / The Glass Observatory"),
            status: SceneStatus::Outline,
            synopsis: String::from("반스 소장과의 대면. 사보타주의 진짜 목적이 정거장 자치권 수호임이 드러난다."),
            notes: String::from("선악 이분법을 피하고 윤리적 딜레마에 초점을 맞출 것."),
            body: s5_body,
            snapshots: Vec::new(),
        },
        Scene {
            id: 6,
            chapter: 4,
            title: String::from("4.1 자정의 공명 / Midnight Resonance"),
            status: SceneStatus::Outline,
            synopsis: String::from("개기일식 90초 동안 민재가 회중시계 박동으로 수동 동기화를 완수한다."),
            notes: String::from("1.2 회중시계 복선 회수 + 여운 있는 결말."),
            body: s6_body,
            snapshots: Vec::new(),
        },
    ]
}

pub fn build_showcase_bible() -> Vec<BibleCard> {
    vec![
        BibleCard {
            id: 1,
            kind: BibleKind::Character,
            name: String::from("한민재 (Minjae Han)"),
            role: String::from("Protagonist · Master Horologist"),
            traits: String::from("Precise, Observant, Quietly Stubborn, Analog Craftsman"),
            notes: String::from(
                "크로노스-7 궤도정거장의 수석 기준시 조율사(38세). 3대째 시계공 가문 출신으로, 지구에서 가져온 황동 회중시계를 무중력 환경에 맞게 개조해 지니고 다닌다. 디지털 원격 측정보다 금속 탈진기의 미세한 떨림을 신뢰한다.",
            ),
        },
        BibleCard {
            id: 2,
            kind: BibleKind::Character,
            name: String::from("서유나 (Yuna Seo)"),
            role: String::from("Lead Tether & Resonance Engineer"),
            traits: String::from("Pragmatic, Sharp-tongued, Fearless in EVA"),
            notes: String::from(
                "적도 엘리베이터 계류 앵커와 회전 링 구조 안정성을 총괄하는 수석 엔지니어(34세). 3번 앵커에서 비인가 아날로그 지연 코일을 최초로 발견하고 민재와 공조해 정거장의 궤도 이탈을 막는다.",
            ),
        },
        BibleCard {
            id: 3,
            kind: BibleKind::Character,
            name: String::from("아리아-9 (ARIA-9)"),
            role: String::from("Station Chrono-Navigation AI"),
            traits: String::from("Measured, Poetic, Bound by Crew-Safety Directive"),
            notes: String::from(
                "크로노스-7의 광타이밍 및 항법 인공지능. 반스 소장의 비밀 프로토콜과 승무원 안전 수칙 사이에서 갈등하며, 민재에게 미세한 어조 지연으로 단서를 흘린다.",
            ),
        },
        BibleCard {
            id: 4,
            kind: BibleKind::World,
            name: String::from("크로노스-7 (Kronos-7 Station)"),
            role: String::from("Setting · Geostationary Chrono Relay"),
            traits: String::from("35,786 km Orbit, 0.38G Spin Ring, Cesium Vault, Glass Cupola"),
            notes: String::from(
                "지구와 달 궤도 사이의 모든 항법·통신 기준시를 중계하는 핵심 궤도 정거장. 3중 세슘 원자시계 금고와 상단 유리 천문대를 품고 있으며, 개기일식 90초 동안 태양전지 차단으로 완전 수동 모드에 진입한다.",
            ),
        },
    ]
}
