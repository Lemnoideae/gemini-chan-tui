# Gemini-chan TUI 렌더링 · 입력 파이프라인 · 로컬라이제이션 상세

Last updated: 2026-12-08 18:04 +0900

이 문서는 `gemini-chan-tui`의 프레임 추출, Kitty/Halfblock 듀얼 렌더러, TUI 레이아웃과 리사이즈 복구, 터미널 입력·표시 폭 처리, 한국어 i18n 및 호칭/조사 엔진의 내부 구현을 정리합니다.

---

## 1. 프레임 추출 및 캐시 파이프라인 ([frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L1-L139))

### 1.1 WebM → 투명 PNG 추출 (`extractWebmFrames`, [frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L26-L106))

- **VP9 알파 보존 규칙**: `ffmpeg` 호출 시 `-c:v libvpx-vp9`를 반드시 입력 파일(`-i <webmPath>`) **앞에** 배치해야 VP9 스트림의 `alpha_mode=1` 투명 채널이 유지됩니다([frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L24), [L72-L84](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L72-L84)).
- **비디오 필터 파이프라인**: `fps=24,crop=400:360:120:0,pad=400:400:0:20:color=0x00000000,scale=256:256:flags=lanczos` 필터와 `-pix_fmt rgba`를 적용해 정사각 투명 RGBA PNG 시퀀스(`001.png`, …)를 생성합니다([frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L70), [L80](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L80)).
- **캐시 검증**: `<frameCacheDir>/<actionId>/.manifest.json`에 `{ version: 1, fps, size, frames }`를 원자적 기록하며, `--force`가 아니고 버전·`fps`·`size` 및 모든 프레임 파일이 존재하면 재추출을 건너뜁니다([frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L48-L62), [L94-L99](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L94-L99)).

### 1.2 런타임 프레임 해석 (`resolveActionFrames`, [frames.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/frames.mjs#L112-L139))

1. 캐시 디렉터리에 유효한 `.manifest.json`이 있으면 `webm-cache` 모드로 동작하며, 프레임 간격은 `Math.max(16, 1000 / ((manifest.fps || 24) * playbackRate))`로 계산됩니다(24fps 기준 약 `41.67ms`, 60ms 상한 제한 없음).
2. 캐시가 없으면 플러그인 `assets/states/`의 정적 PNG(`action.frames` 또는 `['idle_01.png', 'idle_02.png']`)로 `static-png` 폴백(`frameMs = action.frameMs || 450`)을 반환합니다.

---

## 2. 듀얼 스프라이트 렌더러

| 비교 항목 | Kitty Graphics 렌더러 ([render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L1-L200)) | Halfblock 렌더러 ([render-halfblock.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-halfblock.mjs#L1-L164) + [png.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/png.mjs#L1-L153)) |
| :--- | :--- | :--- |
| **렌더링 방식** | Kitty APC 시퀀스(`\x1b_G...`)로 PNG 바이너리 직접 전송 및 배치 | 순수 JS `decodePng` → 24비트 Truecolor(`38;2;...;48;2;...`) + `▀`/`▄` 유니코드 문자 |
| **지원 터미널** | Kitty, Ghostty, Herdr, WezTerm 등 Kitty Graphics 프로토콜 지원 터미널 | Truecolor를 지원하는 거의 모든 터미널 |
| **셀 종횡비 처리** | 셀 가로:세로 비율 약 `1:2` 가정 (`imgRows = min(availRows, floor(availCols/2))`, `fullImgCols = imgRows * 2`) | 문자 셀 1개에 상하 2픽셀(`targetPxH = rows * 2`, `side = min(targetPxW, targetPxH)`) |
| **캐싱 전략** | 터미널 메모리 내 이미지 ID 매핑(`DEFAULT_MAX_IMAGES = 192`, ~48 MiB) + 핀 보호 LRU | JS 메모리 내 디코딩 PNG(`MAX_PNG_CACHE = 160`) + 렌더링 문자열(`MAX_FRAME_CACHE = 640`) LRU |
| **`edge_peek` 클리핑** | 소스 크롭 파라미터 `,x=0,y=0,w=...,h=...` + 우측 정렬 | `sampleWidth = png.width * (1 - clipRightRatio)` + 우측 오프셋 정렬 |
| **에러 복구** | `ENOENT` 시 `invalidateImageId`, `ENOMEM` 시 `shrinkBudget()`(`×0.75`, 하한 `48`) | 터미널 그래픽 메모리 비의존(무상태 문자열 출력) |

### 2.1 Kitty Graphics 프로토콜 & 메모리 관리 ([render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L3-L200))

- **청크 업로드**: PNG 파일을 Base64 인코딩해 `4096`바이트 단위로 분할하고, 첫 청크에 `a=t,f=100,i=<id>,q=1,m=1|0`을 전송합니다(`q=1`은 `OK` 응답을 억제하고 `ENOENT`/`ENOMEM` 오류만 `stdin`으로 보고받기 위함)([render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L8-L21)).
- **배치 및 삭제 구분**:
  - `a=p,i=<id>,p=1[,crop],c=<cols>,r=<rows>,C=1,q=1`: 커서 위치에 배치(`C=1`로 커서 이동 방지) ([render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L133)).
  - `d=i` (소문자): 이전 프레임의 **화면 배치만** 제거하고 터미널 RAM의 업로드 데이터는 루프 재사용을 위해 보존 ([render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L134-L137)).
  - `d=a` (소문자): 모든 배치를 숨기되 캐시 유지 (`clearPlacements`, [render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L65-L70)).
  - `d=I` (대문자): LRU 축출 시 배치와 터미널 RAM 이미지를 **함께 해제** ([render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L35-L44)).
  - `d=A` (대문자): 종료·리사이즈 정착 시 전체 캐시 및 배치 완전 해제 (`resetCache`, [render-kitty.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-kitty.mjs#L158-L164)).
- **점진적 프리로딩 (`nextPreloadSequence`, [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L407-L422) / `preloadPoseLookahead`, [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L305-L318))**: 틱당 최대 2개의 포즈 첫 프레임(`pin: true`)을 우선 업로드합니다. 유휴 슬롯(`uploaded === 0`)에서는 먼저 현재 활성 액션의 다음 최대 6프레임 중 미캐시 프레임 1개를 업로드하고, 그 필요가 없을 때 `snap.pendingPose`가 존재하며 루프 종료 10프레임 미만(`len <= 1 || len - 1 - snap.frameIndex < 10`)이면 `snap.pendingFramePaths.slice(0, 6)` 중 첫 미캐시 프레임을 선행 업로드해 경계 전환 직후 프레임 드랍을 방지합니다.

### 2.2 순수 JS PNG 디코더 & Halfblock 샘플링 ([png.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/png.mjs#L19-L153), [render-halfblock.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-halfblock.mjs#L8-L114))

- **`decodePng` ([png.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/png.mjs#L19-L153))**: PNG 시그니처 검증, `IHDR`/`PLTE`/`tRNS`/`IDAT`/`IEND` 청크 파싱, `node:zlib` `inflateSync` 압축 해제, 스캔라인 필터 `0~4`(None, Sub, Up, Average, Paeth) 복원, 8비트 비인터레이스 컬러 타입 `0`(Gray), `2`(RGB), `3`(Indexed), `4`(Gray+Alpha), `6`(RGBA)를 `Uint8Array` RGBA 버퍼로 변환합니다.
- **`renderHalfblock` ([render-halfblock.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/render-halfblock.mjs#L8-L114))**: 박스 영역의 알파 가중 평균(`sampleBoxPremul`)을 계산한 뒤, 상단·하단 두 픽셀의 알파가 `ALPHA_THRESHOLD = 40` 이상인지 조합에 따라 공백, 상반 블록(`▀`), 하반 블록(`▄`), 전경+배경 동시 색칠(`▀`) ANSI 문자열을 생성합니다.

### 2.3 `edge_peek` 특수 레이아웃 ([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L18-L30))

`getPoseLayout('edge_peek')`는 `{ align: 'right', clipRightRatio: 0.34, srcWidth: 256, srcHeight: 256 }`를 반환해 화면 우측 경계에서 몸체 오른쪽 34%를 의도적으로 자르고 왼쪽 부분만 빼꼼 내미는 연출을 Kitty·Halfblock 양쪽에서 일관되게 구현합니다.

---

## 3. TUI 렌더 루프 · 적응형 레이아웃 · 리사이즈 복구 ([tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L13-L620))

### 3.1 뷰포트 높이에 따른 적응형 레이아웃 (`computeLayout`, [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L13-L47))

어떤 작은 패인에서도 `topUsed + spriteRows + bottomUsed === rows`를 보장해 터미널 스크롤 및 이미지 밀림을 방지합니다.

| 터미널 높이 (`rows`) | 헤더 | 말풍선 (`4`행) | 지표 (`CTX` / `Quota` / `Model·Pet`) | 하단 힌트 (`1`행) | 스프라이트 행 (`spriteRows`) |
| :--- | :---: | :---: | :---: | :---: | :--- |
| `rows >= 18` | 1행 | 표시 | 3행 전체 | 표시 | `rows - 9` |
| `12 <= rows < 18` | 1행 | 생략 | 3행 전체 | 표시 | `rows - 5` |
| `8 <= rows < 12` | 1행 | 생략 | 2행 (`CTX`, `Quota`) | 생략 | `rows - 3` |
| `rows < 8` | 1행 | 생략 | 생략 | 생략 | `rows - 1` |

`spriteRows < 2 || cols < 4`이면 스프라이트 대신 `"패인이 너무 작아요"`(`tui.tooSmall`) 중앙 안내를 표시합니다([tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L433-L439)).

### 3.2 동기화 출력 · 감시 루프 · 리사이즈 복구

- **동기화 프레임 업데이트**: 변경이 있을 때만 `\x1b[?2026h ... \x1b[?2026l`로 감싸 일괄 기록하며, `chromeSig`와 `spriteSig` 더티 체크로 불필요한 ANSI 재출력을 억제합니다([tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L404-L486)).
- **이중 트리거 갱신**: `fs.watch`로 `runtimeDir` 내 `state.json`, `cli-telemetry.json`, `active-conversation.json`, `custom-quotes.json` 변경을 5ms 디바운스로 즉시 감지하고, 16ms(`setInterval(render, 16)`) 루프로 약 60Hz 애니메이션과 폴링을 구동합니다([tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L597-L619)).
- **리사이즈 복구 메커니즘 (`scheduleResizeSettle`, [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L331-L369), [L579-L585](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L579-L585))**:
  1. `resize` 이벤트 또는 크기 변화 감지 즉시 `kitty.clearPlacements()`와 `forceKittyPlace = true`를 적용합니다.
  2. 연속 `SIGWINCH`가 멈춘 뒤 120ms 후 `scheduleResizeSettle`이 실행되어 전체 화면 지우기(`\x1b[2J`), Kitty 캐시 완전 초기화(`kitty.resetCache()`), 핀 프리로드 커서 리셋(`pinnedCursor = 0`) 후 강제 재렌더링을 수행해 Herdr/libghostty 리플로우 중 이미지 슬롯 유실 상태를 복구합니다.
- **Kitty 에러 응답 처리 (`handleKittyErrors`, [tui.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/tui.mjs#L497-L517))**: 입력 파서가 수집한 Kitty APC 에러(`ENOENT`, `ENOMEM`)를 받아 해당 `imageId` 캐시 무효화 또는 예산 축소(`shrinkBudget`) 후 즉시 재업로드·재배치를 트리거합니다.

---

## 4. 터미널 입력 파서 & 텍스트 폭 엔진

### 4.1 스트림 안전 입력 파서 ([input.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs#L47-L271))

- **`createTerminalInputParser`**: `StringDecoder('utf8')`로 청크 경계에 걸친 멀티바이트 UTF-8(한글 IME 입력 등)을 조합하고, 미완성 ESC/CSI/OSC/APC/SS3 시퀀스를 `pendingBuffer`(최대 `MAX_PENDING_BYTES = 4096`)에 보류했다가 다음 청크와 이어 파싱합니다([input.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs#L41), [L226-L253](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs#L226-L253)).
- **구조화 이스케이프 소비 (`consumeStructuredEscape`, [input.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/input.mjs#L47-L104))**: 터미널이 `stdin`으로 되돌려 보내는 Kitty APC 응답(`\x1b_G...`)을 일반 키와 분리해 `kittyErrors` 배열로 추출하며(`OK`는 무시), CSI/OSC/SS3 노이즈가 단축키나 이름 입력으로 오인되지 않도록 소비합니다.
- **이중 파싱 모드**:
  - `feed(chunk)`: 일반 TUI 단축키 및 `Alt+A` 변형(`\x1ba`, `\x1bA`, `\x1b[97;3u`, `\x1b[65;3u`, `\x1b[97;3;97u`, `\x1b[65;11u` 등) 파싱.
  - `feedText(chunk)`: 이름 편집 중 `insert`, `backspace`, `clear`(`Ctrl+U`), `confirm`(`Enter`), `cancel`(단독 `Esc`), `quit`(`Ctrl+C`) 이벤트 방출.

### 4.2 유니코드 그래핌 & 표시 폭 계산 ([text.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/text.mjs#L1-L198))

- `stripAnsi`로 ANSI·APC·OSC 시퀀스를 제거한 뒤 `Intl.Segmenter('en', { granularity: 'grapheme' })`로 사용자 지각 단위 그래핌을 분리합니다([text.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/text.mjs#L1-L17)).
- `graphemeWidth`([text.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/text.mjs#L58-L75))는 한글·CJK·전각 문자(`isWideCodePoint`), 이모지(`Emoji_Presentation`), VS16(`\uFE0F`)·ZWJ(`\u200D`) 조합 이모지, 국기 쌍, 키캡 이모지를 **2컬럼**으로, `✦`, `♪`, `♡` 같은 텍스트 심볼을 **1컬럼**으로 정확히 계산합니다.
- `wrapText`([text.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/text.mjs#L121-L198))는 공백 토큰 우선 줄바꿈과 CJK/장문 그래핌 단위 분할을 조합하고, `maxLines` 초과 시 마지막 줄 끝에 말줄임표(`…`)를 붙입니다.

---

## 5. 한국어 로컬라이제이션 & 호칭 엔진

> 캐릭터 성격, 말투 규칙, 대사 풀 수량 및 작성 체크리스트는 [PERSONA.md](file:///home/lemn5584j/.local/share/gemini-chan-tui/docs/PERSONA.md#L1-L143)를 참고하세요.

### 5.1 다국어 통합 및 페팅 래퍼 ([i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L1-L324))

- **언어 기본값 및 마이그레이션**: `SUPPORTED_LANGS = ['ko', 'en', 'ja', 'zh']`, `DEFAULT_LANG = 'ko'`입니다. `tui-config.json`에 `configVersion`이 없고 `language === 'en'`인 레거시 설정은 최초 실행 시 `ko`로 1회 승격되며 이후 `configVersion: 2`로 사용자가 선택한 언어를 유지합니다([state.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/state.mjs#L256-L287)).
- **UI & 상태 라벨 분리**: `KO_ACTION_COPY`([i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L17-L47))는 상단 헤더 전용 짧은 상태명이며, 말풍선 본문은 `quotes-ko.json`의 대사 풀만 사용하도록 분리되어 있습니다.
- **대사 병합 (`mergeQuotesWithKo`, [i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L256-L267))**: 플러그인의 `EN/JA/ZH` 풀은 그대로 두고 `ko`만 `quotes-ko.json` + `custom-quotes.json`의 `languages.ko`를 병합합니다.
- **찌르기/삐짐 래퍼 (`wrapPetPokes`, [i18n-ko.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/i18n-ko.mjs#L269-L324))**: 플러그인 `createPetPokes()`를 감싸 `ko` 모드에서 `pout_turn` 및 작업 중 `sweat` 찌르기 반응을 직전 문장 비반복 + 플레이어 호칭 치환된 한국어 대사로 변환합니다.

### 5.2 플레이어 이름 정제 · 받침 조사 엔진 ([player-name.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/player-name.mjs#L1-L149))

- **`sanitizePlayerName` ([player-name.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/player-name.mjs#L22-L38))**: ANSI 이스케이프와 제어문자 제거, 공백 정규화 후 `MAX_PLAYER_NAME_WIDTH = 16` 표시 컬럼(한글 기준 최대 8자)으로 제한합니다.
- **`hasBatchim` ([player-name.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/player-name.mjs#L43-L60))**: 문자열 끝 유효 문자의 발음 받침 유무를 판별합니다.
  - 한글 완성형(`0xAC00..0xD7A3`): `(cp - 0xAC00) % 28 !== 0`
  - 숫자(`0-9`): `0, 1, 3, 6, 7, 8` → 받침 있음 / `2, 4, 5, 9` → 받침 없음
  - 영문(`A-Z`, `a-z`): 끝 글자 `l, m, n` → 받침 있음 / 그 외 → 받침 없음
- **`formatPlayerDialogue` ([player-name.mjs](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/player-name.mjs#L76-L149))**:
  1. `resolveConditionalNameBlocks`: 중첩을 고려해 최대 5패스 동안 `{?name:이름있을때|이름없을때}`(또는 `{?name:이름있을때}`) 블록을 분기 처리합니다.
  2. `{name}` 또는 `{name:받침O/받침X}` 플레이스홀더에 `resolveKoreanJosa`를 적용해 `아/야`, `은/는`, `이/가`, `을/를`, `과/와`, `이랑/랑` 등 조사를 자동 결합하고 다중 공백을 정리합니다.
