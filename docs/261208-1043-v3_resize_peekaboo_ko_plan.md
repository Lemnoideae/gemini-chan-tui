# Gemini-chan TUI v3 개선 계획서 (리사이즈 복구 · Peekaboo 클리핑 · 한국어화)

- **Last updated**: 2026-12-08 10:43 +0900
- **대상 패키지**: `/home/lemn5584j/.local/share/gemini-chan-tui/`
- **읽기 전용 유지**: `/home/lemn5584j/.gemini/config/plugins/gemini-chan/` (원본 플러그인 파일은 수정하지 않고 TUI 패키지 내부에서 확장/래핑)

---

## 1. 목표 요약

1. **Herdr 패인 리사이즈 시 Idle/스프라이트 미표시 버그 해결**: 패인 크기를 줄이거나 늘려도 Kitty/Halfblock 스프라이트가 사라지지 않고 즉시 재배치·복구되도록 4중 보완을 적용한다.
2. **`edge_peek`("Peekaboo") 오른쪽 밀착 및 의도적 클리핑**: 오른쪽에서 빼꼼 고개를 내미는 연출에 맞게 패인 우측 경계에 밀착 배치하고 몸체 일부(우측 영역)가 의도적으로 잘려 보이도록 렌더링한다.
3. **한국어(`ko`) UI·대사 신규 생성 및 기본 언어 전환**: `ja` 톤을 기준으로 친근한 반말 + 가벼운 냥체 + BMP 귀여운 심볼(`♪`, `✦`, `✧`, `♡`, `✿`, `★`, `…`, `~`)을 적용한 한국어 UI와 29개 전 상태 대사를 만들고, 기본 언어를 `ko`(`KO → EN → JA → ZH` 순환)로 전환한다.

---

## 2. 목표 1: Herdr 패인 리사이즈 시 이미지 미표시 보완

### 2.1 원인 분석

| 구분 | 출처·근거 | 원인 설명 |
| --- | --- | --- |
| **원인 A (하한 클램핑 초과)** | [verified] `src/tui.mjs:241-242`, `289` | `Math.max(20, stdout.columns \|\| 40)`, `Math.max(14, stdout.rows \|\| 24)` 및 `spriteRows = Math.max(4, ...)`로 고정되어, 패인이 14행/20열 미만으로 줄어들면 실제 터미널 높이를 넘는 행(`bottomStart + metricLines.length`)에 쓰기를 시도하여 alternate screen 스크롤·줄바꿈이 발생하고 이미지 배치가 밀려 사라진다. |
| **원인 B (`resize`와 16ms 틱 경합)** | [verified] `src/tui.mjs:295`, `325`, `382-385` 및 `src/render-kitty.mjs:105` | `stdout.on('resize')`가 `clearSpriteTextRows = true`를 세팅한 뒤 `render()`를 호출한다. 만약 OS/Herdr가 `SIGWINCH`를 연속 발생시켜 `cols === lastCols && rows === lastRows`인 상태에서 `spriteDirty`가 실행되면 `\x1b[2K`로 스프라이트 행을 지우지만, `render-kitty.mjs:105`의 `if (activeId !== imageId \|\| lastBoxKey !== boxKey)` 조건이 거짓이 되어 `a=p` 배치 시퀀스를 아예 출력하지 않아 빈 화면이 된다. |
| **원인 C (리사이즈 중 터미널 이미지 스토리지 유실 가능성)** | [inferred] `src/tui.mjs:252-255` + `strings $(which herdr)` | 리사이즈 시 현재는 `kitty.clearPlacements()`(`d=a`)만 보내고 JS 측 `pathToId` 캐시는 유지한다. `herdr`가 패인 리사이즈/리플로우 중 `libghostty` 그래픽 슬롯을 초기화하면 JS는 이미 업로드된 것으로 간주하고 `a=p`(with `q=2`, 에러 응답 억제)만 재전송하므로, 무음 실패 상태가 다음 프레임/재시작 전까지 지속될 수 있다(특히 5초 정지 구간·동일 프레임 유지 시 영구 공백). |

### 2.2 4중 보완 설계

1. **실제 뷰포트 기준 적응형 컴팩트 레이아웃 (`src/tui.mjs`)**
   - `cols = Math.max(1, stdout.columns || 40)`, `rows = Math.max(1, stdout.rows || 24)`로 실제 패인 크기를 그대로 사용한다.
   - 세로 공간에 따라 UI 크롬을 단계적으로 축약하여 **어떤 크기에서도 `1 <= row <= rows` 범위 밖 출력이 발생하지 않게** 보장한다.

   | 패인 높이 (`rows`) | 헤더(1행) | 말풍선(4행) | 지표(CTX/Quota/모델, 3행) | 하단 힌트(1행) | 스프라이트 할당 행 |
   | --- | --- | --- | --- | --- | --- |
   | `rows >= 18` | 표시 | 표시 (4행) | 3행 전체 | 표시 | `rows - 9` |
   | `12 <= rows <= 17` | 표시 | 생략 | 3행 전체 | 표시 | `rows - 5` |
   | `8 <= rows <= 11` | 표시 | 생략 | 2행 (CTX, Quota만) | 생략 | `rows - 3` |
   | `4 <= rows <= 7` | 표시 | 생략 | 생략 | 생략 | `rows - 1` |
   | `rows < 4` | 표시 | 생략 | 생략 | 생략 | 텍스트 안내 또는 생략 |

2. **`forcePlace` 옵션 도입 및 `\x1b[2K`와의 원자적 결합 (`src/render-kitty.mjs`, `src/tui.mjs`)**
   - `renderFrame(framePath, box, options = {})`에 `forcePlace = false` 옵션을 추가해 `activeId !== imageId || lastBoxKey !== boxKey || forcePlace`일 때 반드시 커서 이동 + `a=p`를 재출력한다.
   - `src/tui.mjs`에서 `clearSpriteTextRows === true` 또는 리사이즈 발생 시 `forcePlace: true`를 전달하고, 스프라이트 텍스트 행 초기화(`\x1b[2K`)와 `a=p` 배치를 **동일한 `\x1b[?2026h ... \x1b[?2026l` 동기 업데이트 블록 안**에서 처리한다.

3. **리사이즈 안정화(Resize Settle) 시 전체 재동기화 (`src/tui.mjs`)**
   - 드래그/연속 리사이즈 중에는 `kitty.clearPlacements()` + 새 박스 좌표 계산으로 60Hz 즉시 추종한다.
   - 마지막 `resize` 이벤트/크기 변화 이후 **`120ms` 디바운스(`resizeSettleTimer`)**가 만료되면:
     1. `\x1b[2J`로 alternate screen 잔상을 깨끗이 지우고 `lastChromeSig = ''`, `lastSpriteSig = ''`를 무효화한다.
     2. Kitty 모드일 때 `kitty.resetCache()`(`d=A`)를 실행하고 `pinnedCursor = 0`으로 되돌린 뒤 즉시 `render()`를 호출한다.
     3. 현재 프레임이 즉시 새 `a=t` + `a=p`로 재업로드·배치되며, 이어지는 틱에서 29개 첫 프레임이 백그라운드로 재핀된다.

4. **`q=1` + `ENOENT` 런타임 자가 복구 (`src/render-kitty.mjs`, `src/input.mjs`, `src/tui.mjs`)**
   - Kitty 배치 시퀀스(`a=p`)의 응답 억제를 `q=2`(전체 무음)에서 **`q=1`(성공 `OK`는 억제, `ENOENT` 등 오류만 터미널 응답 수신)** 으로 변경한다. (`a=t` 업로드는 `q=2` 유지 가능하나 필요 시 `q=1` 검토)
   - `src/input.mjs`의 `parseKeyInput()`이 `\x1b_Gi=(\d+);([^\x1b\x07]*)` APC 에러 응답을 삼키지 않고 `{ type: 'kitty_error', imageId, message }` 메타 이벤트로 전달할 수 있도록 파서 확장을 도입한다(기존 키 입력 시그니처와 호환되도록 별도 헬퍼 `parseTerminalInput()` 또는 옵션 제공).
   - `tui.mjs`가 `ENOENT`를 수신하면 `kitty.invalidateImageId(imageId)`로 캐시 맵에서 해당 ID를 제거하고 `lastSpriteSig = ''`로 재렌더링을 트리거해 16ms 이내에 `a=t` 재업로드·복구를 수행한다.

---

## 3. 목표 2: `edge_peek`("Peekaboo") 오른쪽 밀착 및 의도적 클리핑

### 3.1 검증된 에셋 구조

`~/.cache/gemini-chan-tui/frames/edge_peek/`(`256×256` RGBA) 실측 결과([verified]):
- `001.png`: `(59, 51)..(196, 222)` — 중앙 정립 대기 자세
- `030.png ~ 075.png`: `(65, 49)..(250, 218)` — **왼쪽으로 몸을 기울여 고개를 빼꼼 내밀고 왼손을 흔들며, 다리와 꼬리가 오른쪽(`x=166..250`)으로 뻗은 구도**
- `105.png ~ 120.png`: `(57, 51)..(193, 224)` → `(59, 51)..(196, 222)` — 원위치 복귀

오른쪽 가장자리 밖으로 다리·꼬리 쪽(이미지 오른쪽 영역)이 잘려 나가고 머리와 상반신이 패인 오른쪽 끝에서 안쪽을 향해 빼꼼 내밀면 원래 의도와 자연스럽게 맞물린다.

### 3.2 배치 프로필 및 렌더러별 구현

1. **포즈 배치 프로필 (`getPoseLayout(pose)`)**
   - `edge_peek`일 때 기본값으로 아래 프로필을 반환한다(상수로 분리해 실기기 확인 후 `0.30 ~ 0.40` 범위에서 쉽게 조정 가능):
     ```js
     { align: 'right', clipRightRatio: 0.34, srcWidth: 256, srcHeight: 256 }
     ```
   - 그 외 포즈는 `{ align: 'center', clipRightRatio: 0 }` (기존과 동일).

2. **Kitty Graphics 렌더러 (`src/render-kitty.mjs`)**
   - [verified] `herdr` 내장 `libghostty`는 `placement_source_rect` (`x,y,w,h`)와 `placement_grid_size` (`c,r`)를 구현한다.
   - `renderFrame(framePath, { row, col, cols, rows }, options = {})`에서 `layout = options.layout`을 받아 다음을 계산한다:
     - 전체 정사각 기준 셀 크기: `imgRows = Math.max(1, Math.min(availRows, Math.floor(availCols / 2)))`, `fullImgCols = Math.max(2, imgRows * 2)`
     - 오른쪽 클리핑 적용 시 (`layout.clipRightRatio > 0`):
       - 소스 픽셀 크롭 폭: `srcW = Math.max(1, Math.round(srcWidth * (1 - clipRightRatio)))` (예: `256 * 0.66 = 169px`)
       - 표시 열 너비: `visibleCols = Math.max(2, Math.min(availCols, Math.round(fullImgCols * (1 - clipRightRatio))))`
       - **오른쪽 경계 밀착 좌표**: `leftCol = col + availCols - visibleCols` (패인 맨 오른쪽 열에 정확히 닿음)
       - 시퀀스 출력:
         `\x1b_Ga=p,i=${imageId},p=1,x=0,y=0,w=${srcW},h=${srcHeight},c=${visibleCols},r=${imgRows},C=1,q=1\x1b\\`
     - `boxKey`에 `${topRow}:${leftCol}:${visibleCols}:${imgRows}:${srcW}:${srcHeight}`를 포함시켜 `edge_peek` 진입/해제 시 즉시 배치 변경이 반영되게 한다.
   - *(폴백 대비)* 만약 실기기 Herdr 버전에서 `x,y,w,h` 소스 크롭이 의도대로 비례 렌더링되지 않을 경우, `src/frames.mjs` 또는 `ffmpeg` 추출/후처리 단계 없이도 `decodePng`→크롭 PNG 버퍼 생성(또는 `visibleCols` 내 우측 절단)으로 대체할 수 있게 경계를 유지한다.

3. **Halfblock 렌더러 (`src/render-halfblock.mjs`)**
   - `renderHalfblock(png, cols, rows, layout)` 및 `renderFrame(framePath, cols, rows, layout)`에 `{ align: 'right', clipRightRatio: 0.34 }`를 지원한다.
   - `side` 픽셀 정사각 그리드에서 오른쪽 `clipRightRatio`만큼 잘라낸 `visibleCols = Math.max(1, Math.min(targetCols, Math.round(side * (1 - clipRightRatio))))` 폭만 샘플링해 `offsetX = targetCols - visibleCols`에 배치한다.
   - `frameCache` 키에 `:${align}:${clipRightRatio}`를 포함해 `Alt+A`로 `kitty`↔`halfblock`을 전환해도 동일한 오른쪽 빼꼼 구도가 유지된다.

---

## 4. 목표 3: 한국어(`ko`) UI 및 대사 생성 + 기본 언어 전환

### 4.1 확정된 톤 및 언어 정책

- **말투**: 일본어(`quotes-ja.json`) 원문 톤을 기준으로 자연스러운 한국어 **친근한 반말 + 가벼운 냥체** 적용.
- **폰트 심볼**: `src/text.mjs`의 `isWideCodePoint`·`charWidth` 판정이 터미널과 어긋나지 않는 BMP 심볼(`♪`, `✦`, `✧`, `♡`, `✿`, `★`, `…`, `~`)을 우선 활용해 귀여움을 강조한다.
- **기본 언어 및 순환**:
  - 기본 언어: **`ko`** (`auto` 감지/초기값 및 `--lang` 기본값)
  - `l` 키 순환 순서: **`ko → en → ja → zh → ko`**
- **기존 `tui-config.json` 마이그레이션**:
  - 현재 `~/.antigravity-gemini-chan/tui-config.json`에는 이전 버전이 저장한 `"language": "en"`이 들어 있다.
  - `configVersion: 2` 필드를 도입해, `configVersion`이 없는 구버전 설정 파일의 `language === 'en'`은 **1회성으로 `'ko'`로 자동 전환**해 새 기본값이 즉시 체감되도록 한다. 이후 사용자가 `l` 키나 `--lang`으로 `en`을 직접 선택하면 `configVersion: 2`가 함께 저장되어 선택이 보존된다.

### 4.2 신규 파일 및 번역 범위

1. **`src/i18n-ko.mjs` (신규)**
   - 플러그인 `i18n.mjs`, `interactions.mjs`, `quota-format.mjs`를 감싸 `ko`를 1급 언어로 통합 제공한다(플러그인 파일 미수정).
   - **UI 문자열 사전**:
     - 상태/헤더: `'Default model'` → `'기본 모델'`, `'Auto · Follow Agent'` → `'자동 · 에이전트 연동'`
     - TUI 전용 문구(`src/tui.mjs`의 하드코딩 영어 문자열들도 `snap.t(...)` 경유로 다국어화):
       - 말풍선 음소거 안내: `'(말풍선 꺼짐 — b 키로 켜기)'`
       - 컨텍스트 대기: `'CTX   agy 턴 대기 중...'`
       - 할당량 대기: `'Quota statusLine 대기 중...'`
       - 하단 단축키 힌트(한글 폭 고려해 축약/전체 2단 제공):
         - 넓은 화면: `'Alt+A:렌더  p:쓰다듬기  f:간식  m:고정  a:자동  l:언어  ?:도움말  q:종료'`
         - 좁은 화면: `'Alt+A:렌더 p:쓰다듬기 l:언어 ?:도움말 q:종료'`
       - 도움말 오버레이 (`?`):
         - `'Gemini-chan TUI 단축키'`, `'Alt+A      Kitty / Halfblock 전환'`, `'p / Space  쓰다듬기 (머리 쓰담)'`, `'t          작업 중 콕 찌르기'`, `'f          토큰 간식 주기'`, `'m / ] / [  다음 / 이전 포즈 고정'`, `'a          자동 모드 복귀'`, `'l          언어 순환 (KO/EN/JA/ZH)'`, `'b          말풍선 켜기 / 끄기'`, `'?          이 도움말 닫기'`, `'q / Ctrl+C 종료'`
   - **29개 액션 한국어 라벨 (`actionCopyKo`)**:

     | ID | 한국어 라벨 | ID | 한국어 라벨 | ID | 한국어 라벨 |
     | --- | --- | --- | --- | --- | --- |
     | `idle` | 대기 중 | `searching` | 단서 찾는 중 | `wrench` | 렌치 수리 중 |
     | `thinking` | 고민 중 | `sweat` | 막판 스퍼트 | `notes` | 메모 중 |
     | `coding` | 코딩 중 | `sleeping` | 낮잠 자는 중 | `brainstorm` | 반짝 아이디어 |
     | `reading` | 자료 읽는 중 | `coffee` | 커피 타임 | `dangling` | 대롱대롱 |
     | `running` | 실행 중 | `proud` | 으쓱으쓱 | `eat_tokens` | 토큰 냠냠 |
     | `done` | 작업 완료! | `music` | 리듬 타는 중 | `edge_peek` | 빼꼼 인사 |
     | `error` | 에러 깜짝! | `waiting` | 기다리는 중 | `holo_desk` | 홀로그램 책상 |
     | `low_quota` | 할당량 간당간당 | `magic` | 별빛 마법 ✦ | `holo_panels` | 공중 패널 정리 |
     | `petting` | 쓰담쓰담 ♡ | `spin` | 빙그르르 한 바퀴 | `pout_turn` | 삐짐 모드 |
     | `reset_hype` | 할당량 풀충전! ✧ | `wave` | 손 흔들며 인사 ✿ | | |

   - **`formatCountdown` 한국어 포맷**:
     - 단위 `['일', '시간', '분']`, `1분 미만`, `'{time} 후 초기화'`, `'초기화 대기 중'`
   - **작업 중 찌르기(`localizedWorkKo`) & 장난감 대사**:
     - 예: `coding: '지금 코딩 중이야, 찌르지 마~'`, `thinking: '쉿, 지금 생각 중이라냥.'`, `wrench: '잠깐만, 나사 반 바퀴만 더 조이면 돼!'`

2. **`src/quotes-ko.json` (신규)**
   - 플러그인 `quotes-ja.json`의 구조(`states` 29개 키, `ambient`, `pout`)를 그대로 따르며, 각 상태당 2~4개의 자연스러운 한국어 대사(총 ~100줄 이상)를 수록한다.
   - 대표 톤 예시 (`ja` 기준 번역/각색 + BMP 심볼):
     - `idle`: `"냐? 여기 있다냥."`, `"꼬리 살랑살랑~"`, `"여기 따끈해서 좋다…♡"`, `"간식 시간 되면 불러줘♪"`
     - `thinking`: `"으음, 잠깐만 생각 좀 해볼게…!"`, `"조금만 더 하면 이어질 것 같아✦"`, `"머릿속 털실이 엉켜버렸어…"`
     - `coding`: `"말랑한 앞발로 타닥타닥♪"`, `"작은 패치니까 금방 끝난다냥."`, `"앗, 또 Tab을 밟아버렸네…"`
     - `done`: `"수고했어~ 다 끝났다냥! ✧"`, `"전부 통과! 하이파이브★"`, `"보상으로 참치 한 입만 주면 안 돼? ♡"`
     - `error`: `"하악! 버그 발견!"`, `"누가 여기 null 넣은 거야~?!"`, `"깜짝 놀라서 꼬리가 부풀었잖아…"`
     - `edge_peek`: `"똑똑, 거기 있어?"`, `"빼꼼~ 들켰다냥✿"`, `"가장자리에서 몰래 지켜보는 중~"`
     - `pout`: `{ "work": "흥, 어디까지 읽었는지 까먹었잖아!", "idle": "흥! 자꾸 찌르면 머리 다 헝클어진다냥!" }`
   - `paths.customQuotesPath`(`custom-quotes.json`)가 존재하면 `custom?.languages?.ko`를 병합 지원한다.

3. **언어 연동 수정 (`src/state.mjs`, `bin/gemini-chan-tui.mjs`, `src/tui.mjs`, `bin/statusline-bridge.mjs`)**
   - `SUPPORTED_LANGS = ['ko', 'en', 'ja', 'zh']`.
   - `cycle_language`는 `ko → en → ja → zh` 순환, 말풍선/헤더/지표/도움말/하단 힌트를 즉시 한국어/다국어로 재렌더링한다.
   - `bin/gemini-chan-tui.mjs`: `--lang <ko|en|ja|zh>` 안내 및 기본값 `ko`.
   - `bin/statusline-bridge.mjs`: 필요 시 `agy` 하단 상태바 라벨(`Gemini-chan`)은 간결함을 위해 영문 키워드(`CTX`, `Quota`)를 유지하되 포즈 상태명 매핑의 일관성을 검증한다.

---

## 5. 수정·생성 대상 파일 요약

| 파일 경로 | 구분 | 핵심 변경 내용 |
| --- | --- | --- |
| [src/i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs) | **신규** | 한국어 UI/액션/카운트다운/찌르기/장난감 번역 + 통합 i18n·언어 정규화 래퍼 |
| [src/quotes-ko.json](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/quotes-ko.json) | **신규** | 29개 상태 + `ambient` + `pout` 한국어 대사집 (`ja` 톤 기반, BMP 심볼 포함) |
| [src/render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs) | 수정 | `forcePlace`, `invalidateImageId`, `q=1` 에러 보고, `x,y,w,h` 우측 크롭 + 우측 밀착 좌표 |
| [src/render-halfblock.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-halfblock.mjs) | 수정 | `layout` (`align: 'right'`, `clipRightRatio`) 지원 및 `frameCache` 키 분리 |
| [src/input.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs) | 수정 | Kitty APC `ENOENT` 에러 응답 파싱 추가 (`parseTerminalInput` / 에러 콜백) |
| [src/state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs) | 수정 | `ko` 기본 언어·`configVersion: 2` 마이그레이션, `quotes-ko.json` 로드, `getPoseLayout(pose)` 제공 |
| [src/tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs) | 수정 | 적응형 레이아웃, `120ms` 리사이즈 안정화(재초기화), `ENOENT` 복구, UI 문구 `snap.t()` 다국어화, `edge_peek` 레이아웃 전달 |
| [bin/gemini-chan-tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-tui.mjs) | 수정 | `--lang <ko|en|ja|zh>` 도움말 및 CLI 옵션 반영 |
| [tests/tui.test.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/tests/tui.test.mjs) | 수정 | 아래 6절 회귀 테스트 일체 추가 |

---

## 6. 구현 순서 및 검증 계획

### 6.1 구현 순서

1. **Phase 1 (리사이즈 안정성)**: `src/input.mjs` APC 에러 파싱 → `src/render-kitty.mjs` `forcePlace`/`q=1`/`invalidateImageId` → `src/tui.mjs` 적응형 레이아웃·120ms 리사이즈 안정화·`ENOENT` 복구
2. **Phase 2 (Peekaboo 연출)**: `src/state.mjs` `getPoseLayout()` → `src/render-kitty.mjs` `x,y,w,h` 소스 크롭 & 우측 밀착 → `src/render-halfblock.mjs` 우측 크롭 & 밀착 → `src/tui.mjs` 연동
3. **Phase 3 (한국어화 & 기본 언어)**: `src/quotes-ko.json` 작성 → `src/i18n-ko.mjs` 작성 → `src/state.mjs`, `src/tui.mjs`, `bin/gemini-chan-tui.mjs` 통합 및 `configVersion: 2` 마이그레이션
4. **Phase 4 (테스트 및 실기기 검증)**: 단위·통합 테스트 보강 후 Herdr 임시 패인 실기기 검증

### 6.2 자동화 테스트 및 실기기 검증

- **단위/통합 테스트 (`tests/tui.test.mjs`)**:
  1. `createKittyRenderer`: `forcePlace: true` 시 동일 `boxKey`라도 `a=p` 재출력, `invalidateImageId()` 호출 시 캐시 제거 후 재업로드 검증.
  2. `createKittyRenderer` / `renderHalfblock`: `edge_peek` 레이아웃(`{ align: 'right', clipRightRatio: 0.34 }`) 시 `leftCol + visibleCols - 1 === col + availCols - 1` (패인 우측 경계 밀착), `w=${srcW}` 크롭 파라미터, Halfblock 정확한 행·열 폭(`displayWidth === cols`) 검증.
  3. `parseTerminalInput` / `parseKeyInput`: `\x1b_Gi=7;ENOENT:...\x1b\\` 응답에서 이미지 ID `7` 에러 추출 및 기존 `Alt+A`/단축키 동작 무손상 검증.
  4. `createCompanionEngine`: 기본 언어 `'ko'` 시작, 구버전 `tui-config.json`(`language: 'en'`, `configVersion` 없음) → `'ko'` 1회 마이그레이션, 명시적 `l` 전환(`ko → en → ja → zh`) 유지, 29개 전 액션 한국어 라벨 및 대사(`quotes-ko.json`) 누락 0건 검증.
  5. `src/text.mjs`: 한글·BMP 심볼이 포함된 말풍선 `wrapText`·`truncateDisplay`가 지정 `innerWidth`를 초과하지 않음 검증.
- **Herdr 임시 패인 라이브 검증 (`w7:p19` 미간섭)**:
  - 새 임시 패인을 오른쪽 분할로 열어 `gemini-chan-tui` 실행.
  - 초기 헤더가 `[AUTO] [KITTY] KO` 및 한국어 말풍선으로 표시되는지 확인.
  - `herdr pane resize`로 패인 폭/높이를 축소(`40→24열` 등)했다가 다시 확대하면서 크래시·레이아웃 넘침·오류 출력이 없는지 확인하고, `m`으로 `edge_peek`("빼꼼 인사") 및 `Alt+A` 전환(`[HALF]` 우측 배치) 동작을 확인한 뒤 종료 및 임시 패인 정리.

---

## 7. 리스크 및 대응 방안

| 리스크 | 영향도 | 대응 방안 |
| --- | --- | --- |
| Herdr(`libghostty`)가 `a=p`의 소스 사각형(`x=0,y=0,w,h`) 크롭 비율을 확대/왜곡 처리할 가능성 | 중 | 임시 패인에서 `edge_peek` 표시 확인 후, 비율 왜곡이 발생하면 PNG 로드 시 우측 크롭한 임시 버퍼를 업로드하거나 `clipRightRatio` 조정으로 즉시 우회한다. |
| Herdr가 `q=1`의 `ENOENT` APC 응답을 클라이언트에 역전달하지 않을 가능성 | 낮 | `resizeSettleTimer(120ms)`의 `resetCache()`(`d=A`) + 현재 프레임 재업로드가 `ENOENT` 수신 여부와 무관하게 리사이즈 후 100% 복구를 보장하므로 이중 안전장치로 작동한다. |
| 작은 패인(`rows < 8`)에서 잦은 리사이즈 시 깜빡임 | 낮 | 드래그 중에는 `clearPlacements()` + 동기 업데이트(`\x1b[?2026h..l`)만 사용하고, `\x1b[2J`와 전체 재업로드는 `120ms` 안정화 시점에 1회만 수행한다. |
| 한국어 대사 중 일부 문자의 터미널 폭 계산 오차 | 낮 | `quotes-ko.json`에는 `text.mjs`에서 폭이 고정(1 또는 2)으로 판정되는 한글·ASCII·BMP 심볼만 사용하고, 테스트에서 전 대사의 `wrapText` 폭 검증을 통과시킨다. |
