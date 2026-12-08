# Gemini-chan TUI 프로젝트 개요 · 실행 및 연동 가이드

Last updated: 2026-12-08 18:04 +0900

`gemini-chan-tui`는 Antigravity의 `gemini-chan-antigravity-pet` 플러그인을 터미널에서 단독으로 실행할 수 있도록 구현한 **Zero-dependency Node.js(ESM) TUI 컴패니언**입니다([package.json](file:///home/lemn5584j/.local/share/gemini-chan-tui/package.json#L1-L14)).  
원본 플러그인 디렉터리(`~/.gemini/config/plugins/gemini-chan/`)를 수정하지 않고 읽기 전용으로 유지한 채 에셋과 코어 스케줄링·컨텍스트 모듈을 재사용하며, Kitty Graphics / Unicode Truecolor 하프블록 듀얼 렌더러, 실시간 상태줄 브리지, 한국어 페르소나 및 호칭/조사 시스템을 제공합니다([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L219-L250), [PERSONA.md](file:///home/lemn5584j/.local/share/gemini-chan-tui/docs/PERSONA.md#L7-L8)).

---

## 1. 문서 목차 (Documentation Map)

| 문서 | 용도 및 주요 내용 |
| :--- | :--- |
| [261208-1215-project_overview.md](file:///home/lemn5584j/.local/share/gemini-chan-tui/docs/261208-1215-project_overview.md) | 프로젝트 목적, 실행 환경, CLI 옵션, TUI 단축키, 환경변수·런타임 파일 계약, 테스트 현황 |
| [261208-1215-architecture_and_code_map.md](file:///home/lemn5584j/.local/share/gemini-chan-tui/docs/261208-1215-architecture_and_code_map.md) | 시스템 아키텍처 다이어그램, `bin/`·`src/`·`tests/` 모듈별 코드 맵, 원본 플러그인 의존 경계, 상태 엔진 우선순위 |
| [261208-1215-rendering_and_i18n_internals.md](file:///home/lemn5584j/.local/share/gemini-chan-tui/docs/261208-1215-rendering_and_i18n_internals.md) | `ffmpeg` 프레임 추출 파이프라인, Kitty/Halfblock 렌더러 내부, TUI 레이아웃·리사이즈 복구, 입력 파서·폭 계산, 한국어 i18n/호칭 엔진 |
| [PERSONA.md](file:///home/lemn5584j/.local/share/gemini-chan-tui/docs/PERSONA.md) | 한국어(`ko`) 캐릭터 페르소나, 말투 규칙, 조사 템플릿 문법, 29개 동작 톤 및 대사 검증 기준서 |
| [261208-1043-v3_resize_peekaboo_ko_plan.md](file:///home/lemn5584j/.local/share/gemini-chan-tui/docs/261208-1043-v3_resize_peekaboo_ko_plan.md) | v3 리사이즈 복구 · `edge_peek` 우측 클리핑 · 한국어 UI 도입 계획서 |
| [261208-1131-ko_dialogue_persona_plan.md](file:///home/lemn5584j/.local/share/gemini-chan-tui/docs/261208-1131-ko_dialogue_persona_plan.md) | 한국어 페르소나 대사 전면 개편 및 플레이어 호칭 기능 계획서 |

---

## 2. 핵심 특징 (Verified)

- **Zero npm runtime dependency**: [package.json](file:///home/lemn5584j/.local/share/gemini-chan-tui/package.json#L1-L14)에 외부 `dependencies`가 없으며, Node.js 내장 모듈(`node:fs`, `node:os`, `node:path`, `node:url`, `node:zlib`, `node:child_process`, `node:string_decoder`, `node:test`)만 사용합니다.
- **듀얼 스프라이트 렌더러**: Kitty Graphics 프로토콜([render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L27-L200))과 순수 JS PNG 디코더 기반 Unicode Truecolor 하프블록(`▀`/`▄`) 렌더러([render-halfblock.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-halfblock.mjs#L50-L164), [png.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/png.mjs#L19-L153))를 모두 지원하며 실행 중 `Alt+A`로 즉시 전환할 수 있습니다.
- **24fps 애니메이션 + 정적 폴백**: 원본 플러그인의 VP9 WebM 클립(`alpha_mode=1`)을 `ffmpeg`로 24fps 256×256 투명 PNG 시퀀스로 추출·캐싱하며, 캐시가 없으면 플러그인의 2프레임 정적 PNG(`assets/states/`)로 자동 폴백합니다([frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L26-L139)).
- **실시간 에이전트 연동**: 훅 상태 파일(`state.json`), `agy` `statusLine` 브리지(`cli-telemetry.json`), 트랜스크립트 컨텍스트 폴백을 결합해 29개 포즈·컨텍스트 사용량·모델 할당량(Quota)을 실시간으로 반영합니다([statusline-bridge.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs#L1-L123), [state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L390-L626)).
- **한국어 기본 페르소나 및 호칭**: 기본 언어가 `ko`(`KO → EN → JA → ZH`)이며, 플레이어 이름 설정(`--name` 또는 `n` 키)과 받침 판별 한국어 조사 자동 치환(`{name:아/야}` 등)을 지원합니다([i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L9-L10), [player-name.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/player-name.mjs#L43-L149)).

---

## 3. 실행 환경 및 외부 의존성 (Verified)

| 항목 | 용도 | 비고 |
| :--- | :--- | :--- |
| **Node.js (ESM)** | 런타임 및 테스트 실행 | `"type": "module"`, 내장 `node:test` 사용 ([package.json](file:///home/lemn5584j/.local/share/gemini-chan-tui/package.json#L5-L13)) |
| **원본 `gemini-chan` 플러그인** | `actions.json`, 다국어 대사, 코어 `.mjs` 모듈, WebM/PNG 에셋 제공 | 기본 경로 `~/.gemini/config/plugins/gemini-chan` ([paths.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/paths.mjs#L10)) |
| **`ffmpeg` (`libvpx-vp9`)** | VP9 알파 채널 포함 WebM → 24fps RGBA PNG 추출 | `--extract-frames` / `npm run extract-frames` 실행 시에만 필요 ([frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L72-L84)) |

---

## 4. CLI 명령어 및 옵션

### 4.1 `gemini-chan-tui` ([bin/gemini-chan-tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-tui.mjs#L1-L83))

`package.json`의 `bin`으로 등록된 메인 실행 파일입니다([package.json](file:///home/lemn5584j/.local/share/gemini-chan-tui/package.json#L7-L9)).

| 옵션 | 설명 | 기본값 / 동작 |
| :--- | :--- | :--- |
| `--renderer <auto\|kitty\|halfblock>` | 스프라이트 렌더러 지정 (`--renderer=...` 형식 지원) | `auto` 지정 시 저장 설정 또는 환경 자동 감지 ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L118-L123), [L253-L255](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L253-L255)) |
| `--lang <ko\|en\|ja\|zh>` | UI 및 대사 언어 지정 (`--lang=...` 형식 지원) | 기본 `ko` (레거시 `en` 설정은 1회 자동 마이그레이션) ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L256-L260)) |
| `--name <name>` | 플레이어 이름 설정 (`""` 전달 시 해제) | `tui-config.json`에 영구 저장 ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L261-L287)) |
| `--extract-frames` | 24fps WebM 프레임을 강제 추출(`force: true`) 후 종료 | 캐시 디렉터리에 PNG 시퀀스 생성 ([gemini-chan-tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-tui.mjs#L69-L81)) |
| `-h`, `--help` | CLI 도움말 및 TUI 단축키 안내 출력 | 종료 코드 `0` ([gemini-chan-tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-tui.mjs#L44-L46)) |

### 4.2 `extract-frames` ([bin/extract-frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/extract-frames.mjs#L1-L56))

`npm run extract-frames`로 실행할 수 있으며, 프레임 추출 파라미터를 세밀하게 제어합니다.

| 옵션 | 설명 | 기본값 |
| :--- | :--- | :--- |
| `--force` | 기존 `.manifest.json` 캐시를 무시하고 전체 재추출 | `false` |
| `--fps <int>` | 추출 초당 프레임 수(양의 정수) | `24` (`DEFAULT_FPS`) |
| `--size <int>` | 정사각 출력 해상도 px(양의 정수) | `256` (`DEFAULT_SIZE`) |

### 4.3 `statusline-bridge` ([bin/statusline-bridge.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs#L1-L123))

`agy` 등의 CLI `statusLine` 훅에서 표준 입력(`stdin`)으로 전달하는 JSON 텔레메트리를 수신합니다.

1. 유효한 JSON 객체를 받으면 `updatedAt` 타임스탬프를 추가해 `cli-telemetry.json`에 `0o600` 권한으로 원자적 기록합니다([statusline-bridge.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs#L18-L29), [L110-L115](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs#L110-L115)).
2. `GEMINI_CHAN_STATUSLINE_SILENT !== '1'`이면 현재 포즈(`state.json` 우선, 30분 만료 후 `agent_state` 폴백), 컨텍스트 사용률(`CTX`), 최저 잔여 할당량(`Quota`)을 한 줄 ANSI 문자열로 `stdout`에 출력합니다(`terminal_width`가 좁으면 축약형 출력)([statusline-bridge.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs#L42-L108), [L116-L118](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs#L116-L118)).
3. 빈 입력이나 잘못된 JSON이 들어와도 예외를 삼키고 항상 종료 코드 `0`으로 종료해 호스트 CLI가 `statusLine`을 비활성화하지 않도록 설계되어 있습니다([statusline-bridge.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs#L121-L123)).

---

## 5. TUI 단축키 일람 ([input.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs#L3-L27), [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L519-L577))

### 5.1 일반 모드 단축키

| 키 | 동작 | 내부 액션 | 비고 |
| :--- | :--- | :--- | :--- |
| `Alt+A` | Kitty / Halfblock 렌더러 전환 | `toggle_renderer` | `\x1ba`, `\x1bA` 및 Kitty CSI-u 변형 매칭; 맨 `r`/`R`은 의도적으로 미할당([input.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs#L29-L31), [L257-L258](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs#L257-L258)) |
| `p` / `P` / `Space` | 쓰다듬기 (수면 중 깨우기 포함) | `pet` | `petCount` 증가 및 설정 저장([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L637-L655)) |
| `t` / `T` | 작업 중 콕 찌르기 | `poke` | 작업 중 찌르기 대사 및 반복 시 `pout_turn` 유발([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L656-L662)) |
| `f` / `F` | 토큰 간식 주기 | `feed` | `eat_tokens` 원샷 포즈 및 말풍선 표시([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L663-L667)) |
| `m` / `M` / `]` / `[` | 다음 / 이전 포즈 고정 | `pin_next` / `pin_prev` | `autoMode = false` 전환 후 `oneShot !== true` 동작 순환([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L241), [L668-L679](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L668-L679)) |
| `a` / `A` | 자동 모드 복귀 | `auto` | `autoMode = true`, `pinned = null` 복원([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L680-L690)) |
| `n` / `N` | 플레이어 이름 인라인 편집 | `edit_name` | 도움말이 열려 있으면 닫고 이름 입력 모드 진입([tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L564-L571)) |
| `l` / `L` | 언어 순환 (`KO → EN → JA → ZH`) | `cycle_language` | 설정 저장 및 활성 말풍선 즉시 갱신([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L691-L707)) |
| `b` / `B` | 말풍선 켜기 / 끄기 | `toggle_bubbles` | `showBubble` 토글 및 저장([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L708-L712)) |
| `?` | 단축키 도움말 오버레이 토글 | `toggle_help` | 스프라이트 영역에 중앙 박스 오버레이 렌더링([tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L426-L430)) |
| `q` / `Q` / `Ctrl+C` | 종료 | `quit` | Kitty 이미지 메모리 해제·커서 복구·Alternate Screen 이탈([tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L268-L298)) |

### 5.2 이름 편집 모드(`nameEdit.active`) 단축키 ([input.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs#L158-L221), [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L520-L555))

- `Enter`(`\r`/`\n`): 이름 확정 저장 (빈 문자열이면 이름 해제)
- `Esc`(`\x1b`): 편집 취소 및 복귀 (구조화된 CSI/OSC/APC 시퀀스는 무시하며 Kitty APC 에러는 정상 수집)
- `Backspace`(`\x7f`/`\x08`): 그래핌 클러스터 단위로 마지막 글자 삭제 (`splitGraphemes`)
- `Ctrl+U`(`\x15`): 입력 초안 전체 지우기
- `Ctrl+C`(`\x03`): 즉시 TUI 종료

---

## 6. 환경변수 및 런타임 파일 계약 ([paths.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/paths.mjs#L8-L23))

### 6.1 환경변수

| 환경변수 | 용도 | 기본값 / 판별 규칙 |
| :--- | :--- | :--- |
| `GEMINI_CHAN_PLUGIN_DIR` | 원본 플러그인 루트 경로 재정의 | `~/.gemini/config/plugins/gemini-chan` (단, `src/i18n-ko.mjs:1-6`의 정적 import는 예외 — 아키텍처 문서 참고) |
| `GEMINI_CHAN_DATA_DIR` | 런타임 상태·설정 공유 디렉터리 재정의 | `~/.antigravity-gemini-chan` |
| `GEMINI_CHAN_CACHE_DIR` | WebM 추출 PNG 프레임 캐시 디렉터리 재정의 | `~/.cache/gemini-chan-tui/frames` |
| `GEMINI_CHAN_STATUSLINE_SILENT` | `1` 설정 시 `statusline-bridge.mjs` 표준출력 억제 | 미설정(출력 활성) ([statusline-bridge.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs#L116)) |
| `HERDR_ENV`, `KITTY_WINDOW_ID`, `TERM_PROGRAM` | 기본 렌더러 자동 감지 (`--renderer` 및 저장 설정 없을 때) | `HERDR_ENV=1`, `KITTY_WINDOW_ID` 존재, 또는 `TERM_PROGRAM`이 `/ghostty\|herdr\|kitty\|wezterm/i`와 일치하면 `'kitty'`, 그 외 `'halfblock'` ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L118-L123)) |

### 6.2 런타임 데이터 및 캐시 파일

| 파일 경로 | 소유자 / 생성 주체 | 역할 및 계약 |
| :--- | :--- | :--- |
| `<runtimeDir>/state.json` | 외부 에이전트 훅 (읽기 전용 감시) | 세션별 에이전트 훅 상태·툴·에러·버블 이벤트 ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L391-L400)) |
| `<runtimeDir>/active-conversation.json` | 외부 에이전트 훅 (읽기 전용 감시) | 현재 활성 대화 ID 힌트 ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L395), [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L600)) |
| `<runtimeDir>/cli-telemetry.json` | `bin/statusline-bridge.mjs` | `model`, `context_window`, `quota`, `agent_state`, `updatedAt` 저장 (`0o600` 원자적 쓰기) |
| `<runtimeDir>/tui-config.json` | `src/state.mjs` (`persistConfig`) | `configVersion: 2`, `renderer`, `language`, `playerName`, `petCount`, `showBubble`, `quietBubbles`, `autoMode`, `pinned` 저장 ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L265-L283)) |
| `<runtimeDir>/custom-quotes.json` | 사용자 (핫 리로드 감시) | 사용자 정의 대사 오버라이드(`statFingerprint` 변경 시 자동 재병합) ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L289-L312)) |
| `<frameCacheDir>/<actionId>/.manifest.json` | `src/frames.mjs` | `version: 1`, `fps`, `size`, 정렬된 `frames` PNG 목록 (`001.png`, …) ([frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L94-L99)) |

---

## 7. 테스트 현황 (Verified)

`npm test` (`node --test tests/*.test.mjs`)는 외부 실행기 없이 Node 내장 테스트 러너로 동작하며, [tests/tui.test.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/tests/tui.test.mjs#L1-L1223)의 **37개 테스트**가 모두 통과함을 확인했습니다.

| 검증 영역 | 테스트 범위 |
| :--- | :--- |
| **PNG 디코더 & Halfblock** | 번들 `512×512` RGBA 디코딩, 24비트 Truecolor 시퀀스·정확한 행/열 출력, `edge_peek` 우측 정렬·클리핑 |
| **Kitty 렌더러** | 청크 업로드·배치(`a=p`)·캐시 재사용·`d=i`/`d=a`/`d=A` 삭제, 핀 보호 및 `d=I` LRU 축출, `invalidateImageId`·`shrinkBudget` 복구, `edge_peek` 크롭 |
| **프레임 타이밍** | 24fps WebM 캐시 매니페스트 및 `playbackRate` 반영(`60ms` 상한 미적용) |
| **입력 파서 & 폭 계산** | `Alt+A` ESC/CSI-u 변형 및 맨 `r`/`R` 미할당, 분할된 Kitty APC 에러·한글 UTF-8 재조합, `n` 키 및 `feedText`, VS16/ZWJ 이모지·좁은 힌트 폭(`<= 40` cols) |
| **브리지 & 레이아웃** | `statusline-bridge.mjs` 원자적 파일 쓰기·단일 행 출력·잘못된 입력 시 `0` 종료, `computeLayout`의 모든 터미널 높이 경계 준수 |
| **상태 엔진 & 한국어 페르소나** | 기본 1루프 경계 전환(최신 상태 병합, 짧은 `hook-error` 래치, 수동 즉시 선점, `pet` 연타 토큰 보존, Kitty 대기 포즈 프리로드), 명시적 `immediate`(`0ms` dwell)·원샷 선점, 29개 동작 × 10개+ 고유 대사·`innerW = 36` 2줄 이내 개행·레거시 `en → ko` 마이그레이션, `player-name.mjs` 받침 조사·조건부 템플릿·`wrapPetPokes` |
