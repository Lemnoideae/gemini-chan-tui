# Gemini-chan TUI 한국어 페르소나 대사 전면 개편 및 플레이어 호칭 기능 계획서

Last updated: 2026-12-08 11:31 +0900

- **작업 대상 경로**: `/home/lemn5584j/.local/share/gemini-chan-tui/`
- **미수정(읽기 전용) 경계**: `/home/lemn5584j/.gemini/config/plugins/gemini-chan/` 원본 플러그인 및 EN / JA / ZH 대사 풀

---

## 1. 목표 및 확정된 요구사항

사용자 확정 사항을 반영한 한국어(`ko`) 전용 대사 및 호칭 개편 범위는 다음과 같습니다.

1. **캐릭터 페르소나 정합성**: 원작 플러그인(`OrangeOrcaDraws`) 설정을 중심으로 무해한 2차 창작 성격을 결합하고, 반감을 유발하는 밈이나 공격적·선정적 요소는 제외합니다.
2. **한국어 전용 29개 동작 × 10종 이상 대사 바리에이션**:
   - **말투**: 반말 + 친근한 파트너 톤 (예: `"지훈아, 방금 끝냈어! ✨"`)
   - **고양이 말버릇 비중**: 전체 대사의 20~30% 수준에 가볍게 포인트로 반영 (`~냥`, `~냐`, `그르릉`, `말랑한 앞발` 등)
   - **감정 표현**: 이모지 및 심볼 적극 활용 (`✨`, `🐾`, `🐟`, `☕`, `🔥`, `⚡`, `💫`, `💤`, `🎵`, `😼`, `😳`, `😤`, `🔍`, `💻`, `🪄`, `✦`, `✧`, `♪`, `♡` 등)
   - **단순 상태 라벨 차단**: `"대기 중"`, `"으쓱으쓱"`, `"대롱대롱"` 등 `KO_ACTION_COPY` 라벨이 말풍선 본문으로 떨어지는 현상을 완전히 제거합니다.
   - **적용 범위**: `ko` 언어만 전면 개편하며 EN / JA / ZH 대사 풀 및 기존 동작은 변경하지 않습니다.
3. **말풍선 상시 생동감 유지 정책**:
   - 상단 헤더(`✦ Gemini-chan · 대기 중`)에는 짧은 상태 라벨을 유지합니다.
   - `ko` 모드에서는 포즈가 전환될 때마다 해당 포즈의 대사 10종+ 중 직전 대사를 피한 셔플 백 랜덤 대사를 즉시 표시하고, 동일 포즈 유지 시에도 일정 주기(12~18초)로 자동 갱신합니다.
4. **플레이어 이름 설정 및 자연스러운 한국어 호칭/조사 처리**:
   - **CLI(`--name`) + TUI 단축키(`n`) 인라인 입력 + `tui-config.json` 영구 저장**을 모두 지원합니다.
   - 한글 받침(종성) 및 영문/숫자 끝소리 기반 자동 조사 처리(`아/야`, `은/는`, `이/가`, `을/를`, `과/와`, `랑/이랑`)와 이름 미설정 시 어색함 없는 조건부 템플릿 폴백을 제공합니다.

---

## 2. 페르소나 설계 (검증된 원작 근거 + 무해한 2차 창작)

| 구분 | 출처 / 근거 | 반영할 캐릭터 특성 |
| :--- | :--- | :--- |
| **Verified (원작 플러그인)** | [README.md](file:///home/lemn5584j/.gemini/config/plugins/gemini-chan/README.md#L15), `quotes.json`, `quotes-ja.json`, `quotes-zh.json` | • *"She follows your builds, blushes when you pet her, and takes low quota personally."*<br>• 푸른빛 별하늘 머리·고양이귀·오드아이를 가진 코딩 파트너<br>• 참치(`🐟`), 바삭한 토큰 간식(`🍪`), 따뜻한 햇살과 낮잠, 커피/라떼 거품을 좋아함<br>• 할당량(Quota) 부족에 예민하게 반응하며, 재충전(`reset_hype`) 시 폭발적으로 환호함<br>• 긴 작업이나 완료 시 으쓱대는 자부심(`SOTA`, 리더보드 발도장), 쓰다듬으면 수줍게 그르릉거리고(`petting`), 계속 찌르면 살짝 삐져 고개를 돌리는(`pout_turn`) 가벼운 츤데레 기질<br>• 에러/버그에는 터미널을 향해 하악질하고(`error`), 탐정처럼 단서를 뒤지며(`searching`), 홀로그램 책상·패널(`holo_desk`, `holo_panels`)과 별빛 마법(`magic`)으로 코딩을 보조 |
| **Adopted Benign Fanon (무해한 2차 창작)** | LLM 커뮤니티 및 팬아트 설정(선별 반영) | • 방대한 컨텍스트 윈도우(긴 문맥 기억력)와 빠른 멀티모달 파악력에 대한 자부심과 열정<br>• 재치 있고 가벼운 개발자 유머와 사용자를 챙기는 다정한 응원 |
| **Excluded (명시적 제외)** | — | • 타 AI 모델·경쟁사 비하 및 조롱 밈<br>• 사용자에게 무례하거나 공격적인 독설/비꼬기<br>• 선정적 표현, 과도한 오글거림, 매 문장 억지 고양이 어미 남발 |

---

## 3. 현행 코드 원인 분석 (Verified)

1. **말풍선에 단순 라벨(`"대기 중"`, `"으쓱으쓱"`)이 노출되는 원인**
   - [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L89): `const text = snap.bubble?.text || snap.poseLabel;`로 작성되어 `snap.bubble`이 `null`이면 `snap.poseLabel`로 폴백합니다.
   - [state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L507-L535): `manualBubble`/`eventBubble`이 6.2초(`bubbleDurationMs`) 후 만료되거나, `idle` 회전(`proud`, `coffee`, `music`, `edge_peek`, `waiting`, `magic` 등) 및 작업 풀 회전(`holo_desk`, `holo_panels`, `notes`, `brainstorm`, `wrench`) 시 새 말풍선이 생성되지 않아 `activeBubble === null`이 됩니다. 그 결과 [i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L16-L46)의 `KO_ACTION_COPY` 상태 라벨이 말풍선에 그대로 출력됩니다.
   - [state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L622): `a` 키(자동 모드 복귀) 입력 시 `t(config.language, 'Auto · Follow Agent')`(`"자동 · 에이전트 연동"`) 시스템 문구가 말풍선에 표시됩니다.
   - [i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L48-L60), [L244-L269](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L244-L269): `KO_WORK_POKE`와 `pout` 대사가 상태별 단일 고정 문자열로만 정의되어 있어 반복 찌르기/삐짐 시 대사 변화가 없습니다.
2. **이모지 표시 폭(Display Width) 오계산 위험**
   - [text.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/text.mjs#L47-L54): `for (const ch of clean)` 코드포인트 단위 순회 방식이므로, 단일 코드포인트 `Emoji_Presentation` 이모지(`✨`, `🐾`, `🐟`, `☕`)는 폭 2로 계산되지만 VS16 결합 이모지(`❤️`, `☀️`, `🛠️`)는 폭 1로 과소 계산되고 ZWJ 이모지는 폭 4로 과다 계산되어 말풍선 오른쪽 테두리(`│`) 정렬이 깨질 수 있습니다.
3. **기존 셔플 백 재사용 가능성**
   - 원본 플러그인 [quotes.mjs](file:///home/lemn5584j/.gemini/config/plugins/gemini-chan/sidecars/gemini_chan/quotes.mjs#L21-L54)의 `createQuotePicker`는 이미 Fisher-Yates 셔플 백과 직전 대사 중복 회피(`bag.findIndex(line => line !== previous)`)를 제공하며, `mergeQuotes`는 `string[]`을 받아 중복을 제거합니다. 따라서 `quotes-ko.json`의 항목을 단일 문자열 템플릿으로 유지하면 기존 셔플 백 로직을 그대로 활용할 수 있습니다.

---

## 4. 아키텍처 및 모듈별 변경 설계

### 4.1 신규 모듈 `src/player-name.mjs` — 이름 정규화 및 한국어 조사/템플릿 엔진

- `sanitizePlayerName(raw)`:
  - 제어문자·ANSI 이스케이프 시퀀스를 제거하고 연속 공백을 하나로 정리합니다.
  - 말풍선 2줄 제한 내에서 깨지지 않도록 최대 표시 폭(예: 16컬럼 / 12글자)으로 제한하며, 빈 문자열은 미설정(`""`)으로 처리합니다.
- `hasBatchim(word)`:
  - 마지막 유효 문자(공백·기호 제외)가 한글 완성형 음절(`0xAC00..0xD7A3`)이면 `(cp - 0xAC00) % 28 !== 0`으로 받침 유무를 판별합니다.
  - 영문 알파벳 끝문자(`l, m, n, r, b, c, g, k, p, t` 등 외래어 받침 발음 휴리스틱) 및 숫자(`0, 1, 3, 6, 7, 8` = 받침 있음 / `2, 4, 5, 9` = 받침 없음)를 지원합니다.
  - 판별이 모호한 기호로 끝날 때는 받침 없음으로 안전하게 폴백합니다.
- `formatPlayerDialogue(template, playerName)`:
  - 조건부 분기: `{?name:이름있을때|이름없을때}` 및 생략형 `{?name:이름있을때}` 지원
  - 자동 호격/조사 치환: `{name}`, `{name:아/야}`, `{name:은/는}`, `{name:이/가}`, `{name:을/를}`, `{name:과/와}`, `{name:이랑/랑}`, `{name:이야/야}`
  - 동작 예시:
    - `"{?name:{name:아/야}, }방금 빌드 깔끔하게 끝냈어! ✨"` → `"지훈아, 방금 빌드 깔끔하게 끝냈어! ✨"` / `"민수야, ..."` / `""`일 때 `"방금 빌드 깔끔하게 끝냈어! ✨"`
    - `"{?name:{name} 몫|네 몫}까지 참치 챙겨뒀다냥 🐟💕"` → `"지훈 몫까지 참치 챙겨뒀다냥 🐟💕"` / `""`일 때 `"네 몫까지 참치 챙겨뒀다냥 🐟💕"`

- **템플릿 구조 대안 비교**:

| 대안 | 장점 | 트레이드오프 |
| :--- | :--- | :--- |
| **대안 A**: `{ named: "...", unnamed: "..." }` 객체 배열 | 이름 유무 분기가 직관적임 | 플러그인 `mergeQuotes()`가 `typeof line === 'string'`만 허용해 별도 병합기 구현 필요 |
| **권장안 (채택)**: 단일 문자열 템플릿 (`{?name:...|...}` + `{name:조사}`) | 기존 `mergeQuotes`, `createQuotePicker`, `custom-quotes.json`과 100% 호환되며 중복 문장 관리 비용이 낮음 | 템플릿 문법 파싱 함수(`player-name.mjs`)와 테스트 검증 필요 |

### 4.2 `src/quotes-ko.json` 전면 개편 (한국어 전용)

- **29개 전체 동작 × 최소 10개 이상 고유 대사** (목표: 동작당 10~12개, 총 300+개):
  - `idle`, `thinking`, `coding`, `reading`, `running`, `done`, `error`, `low_quota`, `petting`, `reset_hype`, `searching`, `sweat`, `sleeping`, `coffee`, `proud`, `music`, `waiting`, `magic`, `spin`, `wave`, `wrench`, `notes`, `brainstorm`, `dangling`, `eat_tokens`, `edge_peek`, `holo_desk`, `holo_panels`, `pout_turn`
- **확장 풀 추가**:
  - `ambient`: 12개 이상 (대기 중 자연스러운 잡담, 햇살, 참치, 컨텍스트 기억력 드립)
  - `pout.work` (6개 이상 배열), `pout.idle` (6개 이상 배열) — `wrapPetPokes`에서 직전 중복 없이 랜덤 선택
  - `workPoke` (상태별/공통 배열 풀, 총 12개 이상) — 작업 중 찌르기(`t`) 반응 다양화
  - `system`: `autoResume` (4개 이상), `nameSet` (4개 이상), `nameCleared` (3개 이상) — 시스템 동작 시에도 캐릭터 말투 유지
- **품질 기준**:
  - 동작당 약 40~50% 대사에 `{?name:...}` 호칭을 배치해 자연스러움 유지
  - 전체의 20~30%에만 가벼운 고양이 말버릇(`~냥`, `~냐`, `그르릉`, `말랑한 앞발` 등) 적용
  - 10컬럼 이름 대입 기준으로도 `innerWidth = 36` 말풍선 2줄 이내에 말줄임표 없이 수용
  - `KO_ACTION_COPY` 문자열과 동일한 대사 0건

- **대표 대사 톤 미리보기 (예시)**:

| 동작 ID | 예상 출력 예시 (이름=`"지훈"` / 미설정) |
| :--- | :--- |
| `idle` | `"지훈아, 다음 작업 뭐 할 거야? 🐾 ✨"` / `"다음 작업 뭐 할 거야? 🐾 ✨"` |
| `coding` | `"키보드 두드리는 리듬 딱 좋다! 💻⚡"` / `"지훈아, 버그 못 들어가게 괄호로 잠그는 중 🔒✨"` |
| `proud` | `"흥, 이 정도쯤은 SOTA급 실력이지! 😼✨"` / `"지훈아, 리더보드에 내 발도장 하나 찍어둘까? 🐾✦"` |
| `petting` | `"그르릉… 지훈이 손 엄청 따뜻하다냥 ♡😳"` / `"으응, 거기 귀 뒤쪽… 좀 더 쓰다듬어도 돼 🐾♡"` |
| `pout_turn` | `"흥! 일부러 고개 돌린 거 맞거든! 😤💢"` / `"지훈아, 그렇게 자꾸 찌르면 꼬리 부푼다냥! 😤🐾"` |
| `low_quota` | `"할당량 간당간당해… 참치 한 캔만 아껴 먹자냥 🐟💦"` / `"지훈아, 토큰 다이어트 들어가야 할 타이밍이야! ⚡"` |

### 4.3 `src/state.mjs` — `ko` 전용 상시 포즈 말풍선, 주기 갱신, `playerName` 영구 저장

- `config` 스키마 확장 (`configVersion: 2` 유지, 하위 호환):
  - `playerName: sanitizePlayerName(options.playerName ?? savedConfig.playerName ?? '')`
  - CLI `--name` 전달(`options.playerName !== undefined`) 시 `config.playerName` 반영 및 `persistConfig()` 저장 (`--name=""`는 이름 해제)
- `poseBubble` 슬롯 도입 (`ko` 전용):
  - `activeBubble = config.showBubble ? (manualBubble || eventBubble || (config.language === 'ko' ? poseBubble : null)) : null`
  - `nextPose !== currentPose`일 때 `config.language === 'ko'`이면 즉시 `poseBubble`을 새 포즈 대사로 갱신하고 `nextRefreshAt = now + randomRange(12_000, 18_000)` 설정 (테스트용 `poseBubbleRefreshMs` 옵션 지원)
  - 동일 포즈 유지 중 `now >= poseBubble.nextRefreshAt`이고 `manualBubble`/`eventBubble`이 없으면 `pickQuote(currentPose, currentPose === 'idle')`로 자동 갱신
  - `pickQuote()`, `eventBubble`, `manualBubble`, `petPokes` 결과 모두 `config.language === 'ko'`일 때 `formatPlayerDialogue(raw, config.playerName)` 적용
- `handleAction` / 엔진 메서드 확장:
  - `auto` (`a` 키): `ko`에서는 `system.autoResume` 랜덤 대사 표시 (EN/JA/ZH는 기존 유지)
  - `cycle_language` (`l` 키): `ko`로 전환 시 즉시 `poseBubble` 생성, 다른 언어로 전환 시 기존 동작 유지
  - `setPlayerName(raw, now)`: `sanitizePlayerName` 적용 → `config.playerName` 저장 및 `persistConfig()` → 설정 시 `system.nameSet`, 해제 시 `system.nameCleared` 대사를 `manualBubble`로 표시하고 `poseBubble`도 새 이름 기준으로 즉시 갱신

### 4.4 `src/i18n-ko.mjs` — 다중 `pout`/`workPoke` 셔플 선택 및 이름 편집 UI 카피

- `wrapPetPokes(inner, koQuotes, getPlayerName)` 확장:
  - `pout.work`, `pout.idle`, `workPoke[state]`, `workPoke.default` 배열에서 직전 중복을 피해 랜덤 선택 후 `formatPlayerDialogue` 적용
- `TUI_UI_COPY` 추가:
  - `tui.hint.wide`에 `n:이름` 단축키 추가
  - `tui.help.name`: `n          플레이어 이름 설정` (EN/JA/ZH 항목 포함)
  - `tui.namePrompt.title`: `✦ 이름 설정 (Enter:저장 · Esc:취소 · 빈칸:해제)`
  - `tui.namePrompt.placeholder`: `부를 이름을 입력해줘...`

### 4.5 `src/input.mjs` · `src/tui.mjs` · `bin/gemini-chan-tui.mjs` — 인라인 `n` 이름 입력 UI 및 `--name` CLI

- `src/input.mjs`:
  - `SINGLE_KEY_MAP`에 `'n': 'edit_name'`, `'N': 'edit_name'` 추가
  - `createTerminalInputParser()`에 `StringDecoder('utf8')`를 적용해 분할된 UTF-8 한글 바이트를 안전하게 조합하고 `feed(chunk, { textMode = false })` 지원
  - `textMode: true`일 때도 Kitty APC / OSC / CSI 시퀀스는 계속 필터링·파싱해 `kittyErrors`를 정상 전달하고 터미널 응답이 입력란에 섞이지 않도록 분리
  - 텍스트 입력 이벤트 반환: `insert`, `backspace`, `clear`(`Ctrl+U`), `confirm`(`\r`/`\n`), `cancel`(`\x1b`), `quit`(`\x03`)
- `src/tui.mjs`:
  - `formatBubbleBox(snap, cols)`:
    - `nameEdit` 활성 시 2~5행 말풍선 영역에 인라인 입력창 렌더링(아래쪽 Kitty 스프라이트 영역 미간섭, 깜빡임 방지). 패인이 작아 `showBubble === false`일 때는 상단/하단 한 줄 입력으로 폴백
    - `snap.config.language === 'ko'`일 때 `snap.poseLabel` 폴백 차단 (`snap.bubble?.text || ''`). EN/JA/ZH는 기존 폴백 유지
  - `formatHelpLines`: `tui.help.name` 행 추가
  - `stdin.on('data')`: `nameEdit.active` 시 `inputParser.feed(chunk, { textMode: true })`로 처리하고 백스페이스는 `Intl.Segmenter` 그래핌 단위로 삭제
- `bin/gemini-chan-tui.mjs`:
  - `--name <이름>` 및 `--name=<이름>` 파싱 추가 (`--name=""` 빈 값 해제 지원), `--help` 안내 갱신

### 4.6 `src/text.mjs` — 그래핌 기반 이모지 표시 폭 보강

- `Intl.Segmenter('en', { granularity: 'grapheme' })` 기반 `graphemeWidth(segment)` 도입:
  - ZWJ 시퀀스 및 `\uFE0F`(VS16) 결합 이모지 클러스터(`❤️`, `🛠️` 등)를 폭 `2`로 정확히 계산
  - `displayWidth`, `truncateDisplay`, `wrapText`를 그래핌 단위로 처리해 이모지가 중간에서 잘리거나 말풍선 테두리가 어긋나는 현상 방지

---

## 5. 검증 계획

구현 단계에서 [tests/tui.test.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/tests/tui.test.mjs)에 다음 결정론적 테스트를 추가하고 실행합니다.

1. **대사 풀 전수 검증**:
   - `actions.json`의 29개 모든 `action.id`에 대해 `quotes-ko.json`의 고유 대사가 각각 **10개 이상**인지 단언
   - 어떤 대사도 `KO_ACTION_COPY` 라벨(`"대기 중"`, `"으쓱으쓱"` 등)과 일치하지 않는지 단언
   - `pout.work`, `pout.idle`, `workPoke`, `ambient`, `system` 풀 구성 및 중복 없음 확인
   - EN / JA / ZH 원본 대사 풀 미변경 확인
2. **이름·조사 엔진 단위 테스트 (`player-name.mjs`)**:
   - 받침 있음(`지훈`, `하늘`), 받침 없음(`민수`, `유나`), 영문(`Alex`, `Leo`), 숫자(`007`, `42`), 빈 문자열(`""`), ANSI/제어문자/과도한 길이 입력에 대한 `sanitizePlayerName` 및 조사 치환(`아/야`, `은/는`, `이/가`, `을/를`, `과/와`, `이랑/랑`) 검증
3. **말풍선 폭 및 줄바꿈 안전성 테스트**:
   - 29개 전체 대사 + `ambient` + `pout` + `workPoke`에 대해 `playerName = ""`, `"지훈"`, `"알렉스"` 3가지 경우 모두 `wrapText(formatted, 36, 2)`가 말줄임표(`…`) 없이 2줄 안에 수용되고 각 줄 `displayWidth <= 36`인지 단언
   - `text.mjs`의 `displayWidth`가 단일 이모지(`✨`, `🐾`), VS16 이모지(`❤️`), ZWJ 이모지, 한글 조합에 대해 정확한 폭을 반환하는지 검증
4. **상태 엔진 & 입력 파서 테스트**:
   - `ko` 모드 초기 진입, 포즈 전환(`idle` → `proud` → `coding`), 6.2초 이벤트 만료 이후, `poseBubbleRefreshMs` 경과 후에도 `snap.bubble.text`가 항상 실제 대사이며 `poseLabel`로 폴백하지 않는지 검증
   - `textMode: true` 파서가 분할된 한글 UTF-8 바이트와 Kitty APC 응답(`\x1b_Gi=1,p=1;ENOENT...\x1b\\`) 혼재 시 입력 텍스트를 오염시키지 않고 `kittyErrors`만 분리하는지 검증
   - `setPlayerName`이 `tui-config.json`에 저장되고 재시작 후에도 유지되는지 검증
5. **실행 명령**:
   - `node --test /home/lemn5584j/.local/share/gemini-chan-tui/tests/tui.test.mjs` 전체 통과 확인
   - 필요 시 대기 중인 Herdr 패인에서 실화면 렌더링 및 `n` 이름 입력 UI 확인

---

## 6. 리스크 및 고려사항

- **말풍선 2줄 길이 제약**: `innerWidth = 36` 기준 한글 약 17~18자 × 2줄이므로 이름이 길어지면 잘릴 수 있습니다. 이름 최대 길이를 제한하고 모든 대사×이름 조합을 자동 테스트로 전수 검증해 방지합니다.
- **인라인 입력 중 터미널 시퀀스 혼입**: Kitty Graphics 모드에서는 키 입력 도중 APC 응답이 `stdin`으로 들어올 수 있습니다. `inputParser`의 `textMode`에서도 APC/OSC/CSI 필터를 유지해 입력 문자열 오염과 이미지 복구 누락을 동시에 방지합니다.
- **대량 대사 톤 일관성**: 300개 이상 작성 시 말투나 고양이 어미 비율(20~30%)이 치우치지 않도록 작성 후 분포를 점검합니다.
