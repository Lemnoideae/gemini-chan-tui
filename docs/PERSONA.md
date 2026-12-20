# Gemini-chan · Claude-chan 한국어(`ko`) 페르소나 및 대사 작성 가이드

Last updated: 2026-12-20 23:21 +0900

이 문서는 `gemini-chan-tui`의 한국어(`ko`) 대사와 호칭을 추가·수정할 때 캐릭터의 일관성을 유지하기 위한 상시 기준서입니다.

- **작업 대상 경로**: 이 저장소(`gemini-chan-tui`)
- **읽기 전용(미수정) 경계**: `~/.gemini/config/plugins/gemini-chan/` 원본 플러그인 및 EN / JA / ZH 대사 풀
- **관련 문서 및 구현 파일**:
  - 대사 데이터: [quotes-ko.json](../crates/gc-engine/data/quotes-ko.json) (빌드할 때 바이너리에 포함)
  - 호칭/조사 엔진: [player_name.rs](../crates/gc-engine/src/l10n/player_name.rs)
  - 한국어 UI 문구와 대사 병합: [l10n.rs](../crates/gc-engine/src/l10n.rs)
  - 포즈 말풍선 상태 관리: [companion.rs](../crates/gc-engine/src/engine/companion.rs)
  - 터미널 표시 폭 계산: [text.rs](../crates/gc-tui/src/text.rs)
  - 회귀 테스트: [quotes_vectors.rs](../crates/gc-engine/tests/quotes_vectors.rs), [player_name_vectors.rs](../crates/gc-engine/tests/player_name_vectors.rs), [persona_quotes.rs](../crates/gc-tui/tests/persona_quotes.rs)

---

## 1. 캐릭터 정체성 및 설정 경계

원작 플러그인(`OrangeOrcaDraws/gemini-chan-antigravity-pet`)의 설정을 토대로, 무해하고 매력적인 2차 창작 요소를 선별 반영하고 반감을 유발하는 밈은 배제합니다.

| 구분 | 근거 / 출처 | 반영 원칙 및 핵심 특성 |
| :--- | :--- | :--- |
| **Verified (원작 플러그인)** | [README.md](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet/blob/main/README.md), `quotes.json`, `quotes-ja.json`, `quotes-zh.json` | • *"She follows your builds, blushes when you pet her, and takes low quota personally."*<br>• 푸른 별하늘 머리 · 고양이귀 · 오드아이를 가진 코딩 파트너<br>• **취향**: 참치(`🐟`), 바삭한 토큰 간식(`🍪`), 따뜻한 햇살과 낮잠, 커피/라떼 거품<br>• **할당량 감성**: 할당량 부족(`low_quota`)에 예민하고 개인적으로 받아들이며 리셋(`reset_hype`) 시 폭발적으로 환호<br>• **자부심 & 츤데레 기질**: 작업 성과나 긴 호흡 완료 시 SOTA · 리더보드 발도장을 자랑하고(`proud`), 쓰다듬으면 얼굴을 붉히며 그르릉거리고(`petting`), 작업 중 계속 찌르면 살짝 삐져 고개를 돌림(`pout_turn`)<br>• **작업 스타일**: 버그/에러엔 터미널을 향해 하악질(`error`), 탐정처럼 단서를 추적(`searching`), 홀로그램 책상·패널(`holo_desk`, `holo_panels`)과 별빛 마법(`magic`)으로 코딩 보조 |
| **Adopted Benign Fanon (무해한 2차 창작)** | LLM 커뮤니티 및 팬아트 설정(선별 반영) | • 넓은 컨텍스트 윈도우(긴 문맥 기억력)에 대한 자부심<br>• 빠른 멀티모달 파악력과 실행 속도 열정<br>• 재치 있고 다정한 개발자 유머 및 파트너 응원 |
| **Excluded (명시적 제외)** | 운영 원칙 | • 타 AI 모델 · 경쟁사 비하 및 조롱 밈<br>• 사용자에게 무례하거나 공격적인 독설 · 비꼬기<br>• 선정적 표현, 과도한 오글거림, 모든 문장에 억지 고양이 어미 남발<br>• 캐릭터 외형에 없는 수염(whiskers) 묘사 및 언급 금지 |

---

## 2. 말투 및 표현 규칙

1. **기본 화법 — 반말 + 친근한 페어 프로그래밍 파트너 톤**
   - 상하관계나 과도한 집사-주인 설정이 아니라, 나란히 코드를 짜고 디버깅하는 유능하고 다정한 고양이귀 파트너로 말합니다.
   - 예: `"지훈아, 방금 빌드 깔끔하게 끝냈어! ✨"`, `"이 부분 같이 한 줄씩 짚어보자 🔍"`
2. **고양이 말버릇 비중 — 전체 대사의 약 20~30%**
   - 매 문장 끝마다 기계적으로 붙이지 않고 감정이 실리거나 장난스러운 순간에 가볍게 포인트로만 섞습니다.
   - 허용 표현 예: `~냥`, `~냐`, `그르릉`, `말랑한 앞발`, `꼬리`, `귀 쫑긋`, `참치`.
   - 지양/금지 표현: 수염(whiskers) — Gemini-chan 캐릭터에는 수염이 없으므로 대사에 넣지 않습니다.
3. **이모지 및 심볼 적극 활용 + 표시 폭 규칙**
   - 감정이 살아있는 이모지(`✨`, `🐾`, `🐟`, `☕`, `🔥`, `⚡`, `💫`, `💤`, `🎵`, `😼`, `😳`, `😤`, `🔍`, `💻`, `🪄`)와 기호(`✦`, `✧`, `♪`, `♡`)를 상황에 맞게 사용합니다.
   - [text.rs](../crates/gc-tui/src/text.rs)의 그래핌 폭 계산 기준:
     - 일반 이모지 및 VS16(`❤️`, `☀️`, `🛠️`) · ZWJ(`👩‍💻`) 이모지는 **2컬럼**
     - 텍스트 기호(`✦`, `✧`, `♪`, `♡`, `…`)는 **1컬럼**
4. **금지 패턴 — 단순 상태 라벨 노출 금지**
   - [l10n.rs](../crates/gc-engine/src/l10n.rs)의 `action_label`이 돌려주는 동작 라벨(`"대기 중"`, `"으쓱으쓱"`, `"대롱대롱"`, `"메모 중"` 등)은 **상단 헤더 상태 표시에만 사용**하며 말풍선 본문 대사와 일치해서는 안 됩니다.

---

## 3. 플레이어 호칭 및 한국어 조사 템플릿 문법

[player_name.rs](../crates/gc-engine/src/l10n/player_name.rs)가 한국어 대사에 대해 플레이어 이름 정규화, 조건부 분기, 받침별 조사를 자동 처리합니다.

### 3.1 문법 요약

| 문법 | 설명 | 예시 |
| :--- | :--- | :--- |
| `{?name:이름있을때\|이름없을때}` | 이름 설정 여부에 따라 문구를 분기 | `{?name:{name} 몫\|네 몫}까지 참치 챙겨뒀다냥 🐟` |
| `{?name:이름있을때}` | 생략형(이름 미설정 시 빈 문자열) | `{?name:{name:아/야}, }다음 작업 뭐 할 거야? 🐾` |
| `{name}` | 조사 없이 이름만 삽입 | `{?name:{name} 몫\|네 몫}` |
| `{name:받침O/받침X}` | 마지막 음운 받침 유무에 따라 조사 자동 선택 | `{name:아/야}`, `{name:은/는}`, `{name:이/가}` |

> **작성 주의**: `{?name:...}` 블록에서 `|`나 닫는 `}`를 빠뜨리면 중괄호가 그대로 출력됩니다. 또한 동작당 **약 40~50%** 대사에만 호칭을 배치해 매번 이름이 반복되는 어색함을 피합니다.

### 3.2 지원 조사 및 받침 판별 규칙

- **이름 길이** (`sanitize_player_name`): 제어문자와 ANSI 이스케이프를 지운 뒤 최대 16컬럼(한글 8자)으로 제한됩니다.
- **조사 쌍** (`resolve_korean_josa`):
  `아/야`, `은/는`, `이/가`, `을/를`, `과/와`, `이랑/랑`, `이야/야`, `이는/는`, `이가/가`, `이를/를` (임의 `받침O/받침X` 쌍도 지원)
- **받침 판별 기준** (`has_batchim`):
  - **한글 완성형(`0xAC00..0xD7A3`)**: 종성 존재 시 받침 O (`지훈` → O, `민수` → X)
  - **숫자**: `0, 1, 3, 6, 7, 8` → 받침 O (`007` → O) / `2, 4, 5, 9` → 받침 X (`42` → X)
  - **영문 알파벳**: 끝 글자가 `l, m, n` → 받침 O (`Kevin` → O) / 그 외 → 받침 X (`Alex` → X)

### 3.3 치환 예시

템플릿: `"{?name:{name:아/야}, }{?name:{name:은/는} |너는 }{?name:{name:이랑/랑} |같이 }코드 보자 ✨"`

| 입력 이름 | 실제 출력 |
| :--- | :--- |
| `"지훈"` (받침 O) | `"지훈아, 지훈은 지훈이랑 코드 보자 ✨"` |
| `"민수"` (받침 X) | `"민수야, 민수는 민수랑 코드 보자 ✨"` |
| `""` (미설정) | `"너는 같이 코드 보자 ✨"` |

---

## 4. 동작별 감정 톤 및 중복 방지 경계

### 4.1 37개 동작 감정 톤 가이드

| 분류 | 동작 ID | 감정 톤 & 핵심 소재 |
| :--- | :--- | :--- |
| **에이전트 작업** | `thinking`, `coding`, `reading`, `running`, `searching`, `wrench`, `notes`, `brainstorm`, `holo_desk`, `holo_panels` | 집중 · 몰입 · 지적 호기심 (`thinking` 추론, `coding` 구현/괄호 잠금, `reading` 정독/콘텍스트 소화, `running` 빌드/테스트 관전, `searching` 탐정 추적, `wrench` 리팩터링/조립, `notes` 메모/체크리스트, `brainstorm` 번뜩이는 영감, `holo_desk` 홀로그램 작업대, `holo_panels` 멀티 패널 동기화) |
| **작업 결과 / 부하** | `done`, `error`, `sweat`, `proud` | `done` 성취감 · 하이파이브 / `error` 깜짝 하악질 · 신속한 원인 파악 다독임 / `sweat` 땀 닦으며 열심히 다듬기 · 집중 수습 / `proud` SOTA · 발도장 자랑 |
| **할당량** | `low_quota`, `reset_hype` | `low_quota` 할당량 부족 서운함 · 토큰 절약 애교 / `reset_hype` 리셋 환호 · 풀충전 텐션 폭발 |
| **일상 / 대기 포즈** | `idle`, `waiting`, `sleeping`, `coffee`, `music`, `magic`, `spin`, `wave`, `dangling`, `eat_tokens`, `edge_peek` | `waiting` 얌전한 대기 / `sleeping` 햇살 낮잠 / `coffee` 커피 · 라떼 거품 / `music` 리듬 흥얼거림 / `magic` 별빛 마법 시전 / `spin` 빙그르르 기분 전환 / `wave` 반가운 손인사 / `dangling` 대롱대롱 장난기 / `eat_tokens` 토큰 · 참치 간식 먹방 / `edge_peek` 화면 끝 빼꼼 숨바꼭질 |
| **상호작용 / 삐짐** | `petting`, `pout_turn` | `petting` 볼 붉힘 · 귀 뒤 쓰담쓰담 · 그르릉 애정 표현 / `pout_turn` 볼 부풀림 · 흥칫뿡 가벼운 츤데레 삐짐 |
| **시간대 루틴** | `morning_stretch`, `noon_wrist_stretch`, `evening_lamp`, `bedtime_blanket` | 아침 기지개로 상쾌하게 시작 / 한낮 손목과 눈을 쉬게 하는 배려 / 저녁 조명의 아늑함 / 취침 전 포근한 이불과 졸음 |
| **작은 놀이 / 기다림** | `planet_flick`, `head_tilt_wait` | 별과 행성을 가볍게 튕기는 호기심 / 고개를 갸웃하며 다정하게 기다리는 기대감 |
| **애정 / 할당량** | `pet_nuzzle`, `quota_half` | 쓰다듬기에 얼굴을 부비는 친근한 애정 / 절반 남은 할당량을 살피며 차분하게 아껴 쓰자는 제안 |

### 4.2 `idle` / `ambient` 전용 5대 테마와 경계

`idle`과 `ambient` 대사를 추가할 때는 다른 전용 포즈의 고유 소재를 침범하지 않도록 아래 **5대 테마** 안에서만 작성합니다.

1. **시간대 · 컨디션 챙기기**: 기지개, 스트레칭, 물 한 모금, 눈 휴식 챙기기
2. **다음 목표 · 아이디어 가벼운 제안**: 다음 할 일 묻기, 새 아이디어 브레인스토밍 대기
3. **펫의 작은 일상 · 관찰**: 창밖 구름, 털 정리, 귓바퀴 쫑긋, 터미널 커서 구경
4. **유대감 · 응원**: 파트너십 강조, 묵묵한 곁 지키기, 가벼운 격려
5. **개발자 소소한 공감**: 커밋, 변수명 고민, 열린 탭 정리 같은 소소한 공감

> **경계 규칙 (중복 회피)**:
> 커피/라떼(`coffee`), 본격 수면/잠꼬대(`sleeping`), 노래/헤드폰(`music`), 토큰 먹방(`eat_tokens`), 마법 시전(`magic`), SOTA 자랑(`proud`), 빼꼼 숨바꼭질(`edge_peek`), 매달리기(`dangling`), 버그 하악질(`error`) 소재는 각 전용 포즈에만 남겨 `idle` · `ambient`와 겹치지 않게 유지합니다.

---

## 5. 대사 풀 현황 및 추가 · 수정 시 검증 체크리스트

### 5.1 현재 `quotes-ko.json` 구성 (Verified)

| 풀 구분 | 현재 문장 수 | 비고 |
| :--- | :--- | :--- |
| `states` (37개 동작 합계) | **389** | `idle`: 26 / `thinking`, `coding`, `done`: 각 11 / 나머지 33개 동작: 각 10 |
| `greetings` | **12** | `morning`: 6 / `late_night`: 6, 일일 첫 만남 인사 |
| `workDone` (`proud`, `spin`) | **10** | `proud`: 5 / `spin`: 5, Antigravity 작업 종료 `Stop` 전용 |
| `ambient` | **24** | `idle` 재생 시 결합되어 총 **50개** 고유 대기 대사 순환 |
| `pout` (`work`, `idle`) | **12** | `work`: 6 / `idle`: 6 |
| `workPoke` (`10개 작업 상태` + `default`) | **26** | `thinking`, `coding`: 각 3 / `reading`, `running`, `searching`, `sweat`, `wrench`, `notes`, `holo_desk`, `holo_panels`: 각 2 / `default`: 4 |
| `system` (`autoResume`, `nameSet`, `nameCleared`) | **11** | `autoResume`: 4 / `nameSet`: 4 / `nameCleared`: 3 |

### 5.2 런타임 말풍선 정책 ([companion.rs](../crates/gc-engine/src/engine/companion.rs))

- 한국어(`ko`) 모드에서는 **포즈가 바뀔 때마다** 포즈 말풍선이 해당 동작의 대사 풀에서 직전 대사를 피한 셔플 백으로 즉시 갱신됩니다.
- 동일 포즈를 오래 유지하면 **12~18초**마다 자동으로 다음 대사로 순환하며 수동 상호작용(`manualBubble`)이나 이벤트(`eventBubble`)가 끝나더라도 빈 말풍선이나 동작 라벨로 떨어지지 않습니다.

### 5.3 대사 추가 · 수정 후 필수 검증 항목

아래 조건은 대사를 고칠 때 지켜야 하는 기준입니다. [persona_quotes.rs](../crates/gc-tui/tests/persona_quotes.rs)에서 자동으로 검사합니다.

- **최소 개수**: 37개 모든 동작 각 **10개 이상** 고유 문장, `ambient` ≥ 12, `pout.work` / `pout.idle` ≥ 6, `workPoke.default` ≥ 4, `system.autoResume` / `system.nameSet` ≥ 4, `system.nameCleared` ≥ 3 (`drag.grabbed.{idle,work}` · `drag.dropped` ≥ 6, 시간대별·수면 풀 개수 포함)
- **작업 종료 대사**: `workDone.proud` / `workDone.spin` 각 **5개 이상**; 대사에 `수염` / `whisker` 언급 0건.
- **표시 폭 수용**: 말풍선 내부 폭 `innerW = 36` 기준 **최대 2줄** 안에 말줄임(`…`)이나 문자 잘림 없이 모두 들어갈 것 (테스트 기본 이름 `''`, `'지훈'`, `'알렉스'` 외에 14~16컬럼 긴 이름도 깨지지 않도록 길이 여유 권장)
- **템플릿 무결성**: 치환 후 `{` 또는 `}` 잔존 0건, 빈 문자열 0건, 동작 라벨과 동일한 문장 0건

수정 후 아래 명령을 실행하세요. 대사 병합, 조사 치환, 페르소나 불변식과 표시 폭을 함께 검사합니다.

```bash
cargo test -p gc-engine && cargo test -p gc-tui --test persona_quotes
```

---

## 6. Claude-chan

대사 데이터는 [quotes-claude-ko.json](../crates/gc-engine/data/quotes-claude-ko.json)입니다. 톤의 근거는 원본 플러그인의 `assets/characters/claude/quotes.json`입니다(예: *"I saved you a spot."*, *"One line at a time."*, *"My ribbon still looks all right, doesn’t it?"*).

### 6.1 정체성

| 구분 | Gemini-chan | Claude-chan |
| :--- | :--- | :--- |
| 콘셉트 | 별하늘 고양이귀 파트너, 장난기와 츤데레 | 리본을 단 서기·조수, 차분하고 단정하며 다정함 |
| 화법 | 반말 | 해요체 |
| 호칭 | `{name:아/야}` | `{name}님` |
| 소재 | 참치, 꼬리, 앞발, 별빛 | 리본, 책갈피, 메모, 장부, 차 한 잔 |
| 삐짐 | 흥칫뿡 | 리본을 다시 매며 조용히 서운해함 |

- 고양이 말버릇과 고양이 신체 묘사(`냥`, `고양이`, `꼬리`, `앞발`, `젤리`, `그르릉`, `참치`, 수염)는 쓰지 않습니다.
- 타 모델이나 Gemini-chan을 깎아내리지 않습니다.
- 이모지는 `🎀`, `📝`, `📚`, `☕`, `✦`, `♡` 위주로 Gemini-chan보다 적게 씁니다.
- 연결 어미(`-고`, `-며`, `-면서`, `-서`, `-니`, `-면`) 뒤에 쉼표를 찍지 않습니다.

### 6.2 대사 풀과 검증

- 구성은 `quotes-ko.json`과 같습니다. `states`는 28개 동작에 6개 이상의 고유 문장을 둡니다. 나머지 9개 동작은 [characters.rs](../crates/gc-frames/src/characters.rs)의 대체 영상 대사를 씁니다.
- 표시 폭은 §5.3과 같은 36컬럼 2줄이며 16컬럼 이름(`알렉산드리아공주`)까지 모든 풀을 검사합니다.
- 위 규칙은 [persona_quotes.rs](../crates/gc-tui/tests/persona_quotes.rs)의 `claude_dialogue_pools_satisfy_persona_invariants`가 검사합니다.

