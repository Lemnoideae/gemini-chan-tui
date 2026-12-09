# Gemini-chan TUI 시스템 아키텍처 및 코드 구조 맵

Last updated: 2026-12-09 16:52 +0900

이 문서는 `gemini-chan-tui`의 전체 모듈 구조, 외부 플러그인과의 경계, 데이터 흐름, 그리고 핵심 상태 엔진([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L1-L1140))의 동작 원리를 설명합니다.

---

## 1. 전체 아키텍처 및 데이터 흐름

외부 에이전트(`agy`)의 훅 상태와 `statusLine` 텔레메트리, 그리고 원본 `gemini-chan` 플러그인의 모듈·에셋이 런타임 디렉터리 및 프레임 캐시를 거쳐 `createCompanionEngine`에서 통합되고, `runTui` 루프가 이를 터미널로 렌더링합니다.

```mermaid
flowchart LR
  Hook["agy Hooks -> state.json / active-conversation.json"] --> Engine["src/state.mjs (createCompanionEngine)"]
  UserHook["bin/tui-hook.mjs"] --> Classifier["src/tool-classifier.mjs"]
  Classifier --> Hint["tui-hook-hint.json"]
  Installer["src/hook-installer.mjs"] --> UserHook
  Hint --> Engine
  Tasks["src/background-tasks.mjs"] --> Engine
  Presence["src/antigravity-presence.mjs"] --> Engine
  StatusLine["agy statusLine (stdin JSON)"] --> Bridge["bin/statusline-bridge.mjs"]
  Bridge --> Telemetry["cli-telemetry.json"]
  Telemetry --> Engine
  CustomQuotes["custom-quotes.json"] --> Engine

  PluginAssets["Plugin assets/videos/*.webm"] --> Extractor["src/frames.mjs + ffmpeg"]
  Extractor --> FrameCache["~/.cache/gemini-chan-tui/frames"]
  PluginStatic["Plugin assets/states/*.png"] --> Engine
  FrameCache --> Engine
  PluginMods["Plugin scripts/* & sidecars/*"] --> Engine

  Engine --> TUI["src/tui.mjs (runTui)"]
  Engine --> OverlayBridge["src/overlay-bridge.mjs (NDJSON)"]
  Launcher["bin/gemini-chan-overlay.mjs"] --> OverlayBridge
  OverlayBridge <--> Overlay["overlay/wayland_overlay.py (GTK4 layer-shell)"]
  Stdin["Terminal stdin (Keys / Kitty APC)"] --> Input["src/input.mjs"]
  Input --> TUI
  TUI -->|"renderer = kitty"| Kitty["src/render-kitty.mjs"]
  TUI -->|"renderer = halfblock"| Half["src/render-halfblock.mjs"]
  Half --> PNG["src/png.mjs"]
  Kitty --> Stdout["Terminal stdout (ANSI / Kitty Graphics)"]
  Half --> Stdout
```

---

## 2. 디렉터리 및 파일별 코드 맵

### 2.1 실행 진입점 (`bin/`)

| 파일 | 행 수 | 주요 심볼 | 역할 |
| :--- | :---: | :--- | :--- |
| [gemini-chan-tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-tui.mjs#L1-L83) | 83 | `printHelp`, CLI 루프 | `--renderer`, `--lang`, `--name`, `--extract-frames`, `-h` 파싱 후 프레임 추출 또는 `runTui()` 실행 |
| [statusline-bridge.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/statusline-bridge.mjs#L1-L123) | 123 | `writeJsonAtomic`, `resolvePose`, `resolveLowestQuota`, `formatLine` | stdin JSON을 `cli-telemetry.json`에 원자적 저장하고 1행 ANSI 상태줄 출력(에러 시에도 항상 exit `0`) |
| [extract-frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/extract-frames.mjs#L1-L56) | 56 | `parsePositiveInt` | `--force`, `--fps`, `--size` 인자를 받아 `extractWebmFrames()` 실행 |

### 2.2 코어 엔진 · 인프라 (`src/`)

| 파일 | 행 수 | 주요 심볼 | 역할 |
| :--- | :---: | :--- | :--- |
| [paths.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/paths.mjs#L1-L52) | 52 | `getPaths`, `readJson`, `writeJsonAtomic` | 환경변수 기반 경로 해석(`pluginDir`, `runtimeDir`, `frameCacheDir`) 및 안전한 JSON 입출력 |
| [frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L1-L139) | 139 | `DEFAULT_FPS`, `DEFAULT_SIZE`, `loadActions`, `extractWebmFrames`, `resolveActionFrames` | `actions.json` 로드, `ffmpeg` VP9 WebM→24fps RGBA PNG 추출/매니페스트 캐싱, 정적 PNG 폴백 |
| [state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L1-L1140) | 1140 | `EDGE_PEEK_CLIP_RATIO_WIDE`, `EDGE_PEEK_CLIP_RATIO_SQUARE`, `getPoseLayout`, `createFastPoseScheduler`, `detectDefaultRenderer`, `createCompanionEngine` | 훅·텔레메트리·컨텍스트·할당량 통합, `transitionMode`(`'loop-end'` 기본/`'immediate'`) 포즈·프레임·말풍선 스케줄링, `pendingPose`/`pendingFramePaths` 추적, 사용자 상호작용 처리, `tui-config.json` 영속화 |
| [types.d.ts](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/types.d.ts#L1-L571) | 571 | `TransitionMode`, `CompanionSnapshot`, `CompanionEngineOptions`, `ContextSelection` | 엔진·스냅샷·옵션·플러그인 경계 TypeScript 타입 계약(`pendingPose`, `pendingFramePaths`, `transitionMode`) |

### 2.3 훅 · 대기 · Wayland 오버레이

| 파일 | 역할 |
| :--- | :--- |
| `src/tool-classifier.mjs` | 도구·확장자·명령 분류와 작업 포즈 풀 |
| `bin/tui-hook.mjs` | 사용자 훅 페이로드를 분류해 힌트 기록 |
| `src/hook-installer.mjs` | 다른 훅을 유지하며 사용자 훅 등록·제거 |
| `src/background-tasks.mjs` | `/tasks` 백그라운드 작업 유지 판단 |
| `src/antigravity-presence.mjs` | 프로세스·최근 신호 기반 실행 감지 |
| `src/overlay-bridge.mjs` | 공유 엔진과 오버레이 사이 NDJSON 및 설정 영속화 |
| `bin/gemini-chan-overlay.mjs` | Wayland 의존성 확인, 프로세스 관리 및 원격 시그널 |
| `overlay/wayland_overlay.py` | GTK4 layer-shell 투명 창, Cairo/Pango 렌더링과 입력 영역 |

### 2.4 TUI · 렌더링 · 입력 (`src/`)

| 파일 | 행 수 | 주요 심볼 | 역할 |
| :--- | :---: | :--- | :--- |
| [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L1-L790) | 790 | `computeLayout`, `formatBubbleBox`, `preloadPoseLookahead`, `runTui` | 적응형 레이아웃, 동기화 프레임 출력(`\x1b[?2026h/l`), `fs.watch`+16ms 루프, 리사이즈 복구, 루프 경계 근접 시 대기 포즈 프리로드 및 Kitty 에러 대응 |
| [render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L1-L200) | 200 | `DEFAULT_MAX_IMAGES`, `createKittyRenderer` | Kitty Graphics Base64 청크 업로드, 배치(`a=p`), LRU 캐시 및 핀 보호, `d=i`/`d=a`/`d=I`/`d=A`, `shrinkBudget` |
| [render-halfblock.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-halfblock.mjs#L1-L164) | 164 | `renderHalfblock`, `createHalfblockRenderer` | 프리멀티플라이드 알파 박스 샘플링, 24비트 Truecolor `▀`/`▄` 변환, PNG/프레임 LRU 캐시 |
| [png.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/png.mjs#L1-L153) | 153 | `decodePng` | 외부 의존성 없는 8비트 비인터레이스 PNG 디코더(필터 0~4, 컬러 타입 `0, 2, 3, 4, 6` → RGBA) |
| [input.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs#L1-L271) | 271 | `createTerminalInputParser`, `parseTerminalInput`, `parseKeyInput` | 분할된 UTF-8·ESC/CSI/OSC/APC 스트림 버퍼링 파싱, 일반 단축키(`feed`) 및 이름 입력(`feedText`), Kitty APC 에러 추출 |
| [text.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/text.mjs#L1-L198) | 198 | `stripAnsi`, `splitGraphemes`, `charWidth`, `graphemeWidth`, `displayWidth`, `truncateDisplay`, `padRight`, `wrapText` | ANSI 제거, `Intl.Segmenter` 그래핌 분리, CJK/이모지(VS16/ZWJ) 표시 폭 계산, 말줄임·패딩·다중 행 개행 |

### 2.5 로컬라이제이션 · 페르소나 · 테스트 (`src/`, `tests/`, `docs/`)

| 파일 | 행 수 / 규모 | 주요 심볼 / 내용 | 역할 |
| :--- | :---: | :--- | :--- |
| [i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L1-L324) | 324 | `SUPPORTED_LANGS`, `DEFAULT_LANG`, `normalizeLanguage`, `KO_ACTION_COPY`, `KO_WORK_POKE`, `t`, `actionLabel`, `quotaName`, `formatCountdown`, `mergeQuotesWithKo`, `wrapPetPokes` | 한국어 UI/라벨/카운트다운 포맷, `KO_WORK_POKE` 및 `wrapPetPokes` 래퍼, 다국어(KO/EN/JA/ZH) 통합 인터페이스 |
| [player-name.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/player-name.mjs#L1-L149) | 149 | `MAX_PLAYER_NAME_WIDTH`, `sanitizePlayerName`, `hasBatchim`, `resolveKoreanJosa`, `formatPlayerDialogue` | 이름 제어문자·길이(`16` 컬럼) 정제, 한글/숫자/영문 받침 판별, 조사 및 `{?name:...\|...}` 조건부 템플릿 치환 |
| [quotes-ko.json](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/quotes-ko.json#L1-L484) | 484 | `states` (29동작, 309), `ambient` (24), `pout` (12), `workPoke` (26), `system` (11) | 한국어 전용 대사 풀 총 382문장 (상세 규칙 및 개수는 [PERSONA.md](file:///home/lemn5584j/.local/share/gemini-chan-tui/docs/PERSONA.md#L116-L125) 참고) |
| [tui.test.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/tests/tui.test.mjs#L1-L1223) | 1223 | 37개 `test(...)` 케이스 | 1루프 경계 전환·최신 병합·짧은 에러 래치·Kitty 대기 프레임 프리로드, `immediate` 모드, PNG, 렌더러, 24fps 타이밍, 입력 파서, 브리지, 레이아웃, 한국어 대사/조사/표시 폭 회귀 검증 |

---

## 3. 원본 플러그인 의존 경계 (Plugin Boundary)

`gemini-chan-tui`는 원본 플러그인(`~/.gemini/config/plugins/gemini-chan/`)을 읽기 전용으로 참조합니다.

### 3.1 동적 로드 및 에셋 참조 (`getPaths().pluginDir` 기준)

`createCompanionEngine()`은 `paths.pluginDir`로부터 다음 플러그인 모듈을 `import()`합니다([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L221-L237)):

| 플러그인 상대 경로 | 가져오는 심볼 / 데이터 | TUI 내 역할 |
| :--- | :--- | :--- |
| `scripts/pose-scheduler.mjs` | `leasedWork` | 훅 상태(`state.json`)에서 현재 유효 작업 포즈 리스 추출 |
| `scripts/runtime-paths.mjs` | `readHookState` | `state.json` + `active-conversation.json` 파싱 및 세션 선택 |
| `sidecars/gemini_chan/idle.mjs` | `createClipPlayback`, `createHookOneShots`, `createIdleCycle`, `oneShotMs` | 1회성 클립 재생, 훅 원샷 완료 추적, 비작업 시 idle 포즈 순환 |
| `sidecars/gemini_chan/interactions.mjs` | `bubbleDurationMs`, `createEventBubbles`, `createPetPokes`, `createSleepTaps`, `isWorking` | 이벤트 버블 스케줄링, 쓰다듬기/찌르기/수면 깨우기 상태 머신 |
| `sidecars/gemini_chan/quotes.mjs` | `createQuotePicker`, `mergeLocalizedQuotes`, `mergeQuotes` | 직전 대사 중복 회피 셔플 백 대사 선택기 및 커스텀 대사 병합 |
| `sidecars/gemini_chan/context.mjs` | `createContextSource` | `cli-telemetry.json`에 컨텍스트 정보가 없을 때 트랜스크립트 직접 폴링(`pollMs: 1200`) |
| `sidecars/gemini_chan/actions.json` | 29개 동작 메타데이터 배열 | 포즈 ID, 아이콘, `oneShot`, `bubbleStyle`, `playbackRate`, 정적 PNG 목록 |
| `sidecars/gemini_chan/quotes{,-zh,-ja}.json` | EN / JA / ZH 기본 대사 풀 | `ko` 이외 언어 선택 시 사용 |
| `assets/videos/*.webm`, `assets/states/*.png` | 애니메이션/정적 스프라이트 원본 | 프레임 추출 입력 및 캐시 미존재 시 2프레임 폴백 |

### 3.2 정적 경로 주의사항 (Verified Caveat)

- [i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L1-L6)는 `sidecars/gemini_chan/i18n.mjs`와 `quota-format.mjs`를 `getPaths().pluginDir`이 아닌 **하드코딩된 절대 경로**(`/home/lemn5584j/.gemini/config/plugins/gemini-chan/...`)로 정적 `import`합니다. 따라서 `GEMINI_CHAN_PLUGIN_DIR` 환경변수를 바꿔도 해당 두 모듈은 기본 플러그인 경로에서 로드됩니다.
- [tui.test.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/tests/tui.test.mjs#L20) 역시 테스트 내 `PLUGIN_DIR` 상수에 동일 경로를 사용합니다.

---

## 4. 상태 엔진 상세 ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L1-L1140))

### 4.1 전환 모드 및 포즈 결정 우선순위 (`advanceLoopPose` [state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L653-L787), `computeEffectivePose` [state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L598-L645))

`createCompanionEngine`은 `options.transitionMode`(`'loop-end' | 'immediate'`, 기본 `'loop-end'`)에 따라 동작하며, `transitionMode`와 전환 대기 필드(`pendingPose`, `pendingFramePaths`)는 `tui-config.json`에 영속 저장하지 않습니다.

- **기본 `'loop-end'` 모드 (`advanceLoopPose`)**:
  - **초기 틱 & 수동 즉시 선점**: 첫 틱(`!hasTicked`)은 활성 작업 또는 고정 포즈를 즉시 채택합니다. 수동 조작(`selectPose`, `feed`, `pet`, `poke`, `pin_next`/`pin_prev`, `auto`)은 루프 완료를 기다리지 않고 즉시 선점합니다(단, `pet` 연타 시 5회차 `pout_turn`으로 새 토큰이 발급되기 전까지는 현재 `petting` 프레임 인덱스를 유지).
  - **자동 전환 대기 및 최신 병합(Latest-wins)**: 자동 상태 변화(`hook-work`, `hook-error`, `hook-oneshot`, `telemetry`, `quota-reset`, `idle`)는 현재 클립이 1루프를 마칠 때(`loopCompleted`)까지 전환을 보류하고 스냅샷에 `pendingPose`·메모이즈된 `pendingFramePaths`를 노출하며, 대기 중 새 대상이 오면 가장 최신 대상으로 병합합니다.
  - **짧은 이벤트 래치 & 무플래시 종료**: `hook-error`, `hook-oneshot`, `quota-reset`은 `LATCH_TTL_MS`(`15_000ms`) 동안 래치해 남은 루프 대기로 유실되지 않게 보호합니다. `loopCompleted` 시 다음 포즈를 계산하기 전에 `manualOneShot`, `petPokes`, `hookOneShots`, `clips`, `idleCycle.finish` 정리를 선행해 1프레임 `idle` 잔상 플래시 없이 1루프 완주 후 전환합니다.
- **명시적 `'immediate'` 모드 (`computeEffectivePose`)**: `transitionMode: 'immediate'` 지정 시 매 `tick(now)`마다 아래 9단계 우선순위로 즉시 전환합니다.

| 순위 | 소스 (`source`) | 발동 조건 및 동작 |
| :---: | :--- | :--- |
| 1 | `pinned` | `!config.autoMode && config.pinned`가 유효할 때 고정 포즈 즉시 반환 |
| 2 | `manual-oneshot` | `feed`(`eat_tokens`) 또는 수면 중 3회 탭 깨우기(`wave`) 만료 전까지 유지 |
| 3 | `poke` | `petPokes.resolve(activeWork \|\| currentPose, now)` 반응(`petting`, `sweat`, `pout_turn`) |
| 4 | `hook-error` | `hookState.errorUntil > now`이면 활성 클립을 취소하고 `error` 반환 |
| 5 | `hook-work` | `leasedWork(hookState, now)`가 있으면 이전 턴 원샷 클립을 즉시 선점(`clips.cancel(now)`)하고 `schedulePose` 실행 |
| 6 | `hook-oneshot` | `hookOneShots.resolve()` 결과를 `clips.resolve()`로 재생(마지막 프레임 도달 시 완료 처리) |
| 7 | `telemetry` | `cli-telemetry.json` 갱신 15초 이내일 때 `tool_use`/`working`→`thinking`, `error`→`error`, `reviewing`→`reading` 매핑 |
| 8 | `quota-reset` | `lowQuota`(`< 25%`) 직후 최대 풀 잔여 비율이 `>= 0.9`로 회복되면 8초간 `reset_hype` 표시 |
| 9 | `idle` | `idleCycle(now, lastActivity, true, quotaInfo.lowQuota)` 결과(`idle`, `sleeping`, `coffee`, `edge_peek`, `low_quota` 등) |

### 4.2 저지연 작업 포즈 스케줄러 (`createFastPoseScheduler`, [state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L61-L149))

- `IMMEDIATE_POSES`: `error`, `done`, `proud`, `spin`, `wave`, `reset_hype`는 스케줄러 내부 지연 없이 즉시 통과합니다(`loop-end` 모드에서는 자동 전환 시 루프 경계에서 커밋).
- `WORK_POOLS`: `src/tool-classifier.mjs`에서 `thinking`, `coding`, `notes`, `running`, `wrench`, `reading`, `searching`, `holo_desk`, `holo_panels` 작업 풀을 정의합니다.
- TUI 기본값은 `minPoseDwellMs = 0`, `workToIdleHoldMs = 0`이며, 동일 작업 단계가 지속되면 **5초(65%) 또는 10초(35%)** 주기로 풀 내 다른 포즈로 순환합니다.
- `schedule.peek(...)`: 내부 `activePose`/`rotateAt` 상태를 변경하지 않고 다음 예상 포즈를 조회하며(`now + 50 >= rotateAt` 허용 오차 적용), 로테이션 시점이 도래했을 때만 `plannedRotationPose`를 지연 고정해 대기 중에도 일관된 `pendingPose`를 제공합니다.

### 4.3 말풍선 우선순위 및 갱신 정책 ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L551-L597))

1. **`manualBubble`** (쓰다듬기, 찌르기, 간식, 핀 전환, 자동 복귀, 이름 설정 시 생성; `bubbleDurationMs` 또는 지정 기간 유지)
2. **`eventBubble`** (`eventBubbles`가 생성하는 훅 이벤트·할당량 경고·idle 앰비언트 버블)
3. **`poseBubble` (`ko` 모드 전용)**: `config.language === 'ko'`이고 `showBubble`이 켜져 있을 때 포즈 전환 즉시 또는 **12~18초**(`nextPoseRefreshDelay`)마다 해당 동작의 대사 풀에서 갱신됩니다. 비한국어 모드에서는 `manualBubble`·`eventBubble`이 없을 때 `tui.mjs`가 `poseLabel`을 표시합니다([tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L125)).

### 4.4 컨텍스트 · 할당량 · 파일 변경 감지

- **파일 변경 감지**: `statFingerprint()`([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L152-L155))가 `ino:mtimeMs:size`를 비교해 변경 시에만 `state.json`, `cli-telemetry.json`, `custom-quotes.json`을 다시 읽습니다.
- **컨텍스트 계산**: `parseTelemetryContext()`([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L228-L272))가 `current_usage` → `total_input_tokens + total_output_tokens` → `used_percentage * limit` 순으로 사용량을 계산하고 프롬프트 캐시 적중률(`cacheHitPct`)을 산출합니다. 텔레메트리가 없으면 `resolveFallbackContext()`([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L561-L582))가 플러그인 `contextSource`로 폴백합니다.
- **할당량 계산**: `parseTelemetryQuota()`([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L185-L221))가 비활성(`disabled`)이 아닌 풀 중 잔여 비율이 가장 낮은 풀을 `selected`로 선택하며, `fraction < 0.25`이면 `lowQuota = true`로 표시합니다.
