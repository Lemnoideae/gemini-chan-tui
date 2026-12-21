# Gemini-chan 렌더링·입력·로컬라이제이션

Last updated: 2026-12-21 13:41 +0900

프레임 파이프라인, TUI의 두 렌더러, 입력과 텍스트 폭, 한국어 로컬라이제이션을 설명합니다. 오버레이 렌더링은 [Wayland 오버레이 문서](261209-1717-wayland_overlay_integration.md)에 있습니다.

---

## 1. 프레임 파이프라인 (`gc-frames`)

### 1.1 추출 ([extract.rs](../crates/gc-frames/src/extract.rs))

- `ffmpeg`에 `-c:v libvpx-vp9`를 입력(`-i`) 앞에 둡니다. 그래야 VP9의 알파 채널이 유지됩니다.
- 표준 영상은 `crop=560:360:40:0` 뒤에 크기를 조정합니다. 기본 출력은 392×252, 24fps, `rgba`입니다.
- 스킨 영상은 `ffprobe`로 크기를 확인하고 비율을 유지한 채 투명 여백을 채웁니다.
- 동작마다 `.manifest.json`(버전 2)에 `fps`, 크기, 원본 정보, 프레임 목록을 기록하고 일치하면 다시 추출하지 않습니다([manifest.rs](../crates/gc-frames/src/manifest.rs)). 원본 정보가 없는 옛 매니페스트는 WebM보다 오래됐으면 다시 추출합니다.
- `actions.json`에 없는 작업 바리에이션 4종(`thinking_chin`, `coding_laptop`, `running_console`, `reading_scroll`)도 플러그인에 WebM이 있으면 함께 추출합니다. 포즈 선택기에는 나타나지 않습니다.
- Claude-chan의 영상 22개는 `_characters/claude/<동작>/`, 듀엣은 `_duets/<장면>/`에 추출합니다. 듀엣 영상의 알파 영역은 x 102–529 안에 있어 표준 크롭에 잘리지 않습니다(2026-12-20 `libvpx-vp9` 디코딩으로 측정). 640×360이 아닌 듀엣 영상은 스킨처럼 여백을 채웁니다.
- 듀엣 재생 중에는 엔진이 snapshot의 프레임 목록을 듀엣 프레임으로 바꿔 내보냅니다. 렌더러와 캐시(M1·M2)는 따로 구분하지 않습니다.

### 1.2 해석과 디코딩

- [resolve.rs](../crates/gc-frames/src/resolve.rs)는 스킨 오버라이드, 기본 캐시, 플러그인의 정적 PNG 순으로 고릅니다. 캐시의 프레임 간격은 `1000 / (fps × playbackRate)`이고 하한은 16ms입니다.
- [skins.rs](../crates/gc-frames/src/skins.rs)는 번들과 사용자 스킨 팩을 검증해 읽습니다.
- [decode.rs](../crates/gc-frames/src/decode.rs)는 8비트 비인터레이스 PNG를 RGBA로 풉니다.
- [cache.rs](../crates/gc-frames/src/cache.rs)는 바이트 예산을 넘지 않는 LRU이고 [prefetch.rs](../crates/gc-frames/src/prefetch.rs)는 디코딩 대상을 앞으로 재생할 창으로 제한합니다.

## 2. TUI 렌더러 (`gc-tui`)

| | [Kitty](../crates/gc-tui/src/render/kitty.rs) | [Half-block](../crates/gc-tui/src/render/halfblock.rs) |
| :--- | :--- | :--- |
| 방식 | Kitty Graphics 프로토콜로 PNG 전송 | 디코딩한 픽셀을 truecolor `▀`/`▄`로 변환 |
| 캐시 | 터미널에 올린 이미지 ID, 개수 예산 | 디코딩 결과와 셀 격자, 기본 8 MiB |
| 투명 처리 | 터미널이 처리 | 알파 40 미만은 투명 |

### 2.1 Kitty

이미지는 4096바이트 청크로 올리고(`a=t`), 배치는 `a=p`로 합니다. `d=i`는 배치만 지워 업로드 데이터를 재사용하고 `d=I`는 캐시에서 내보낼 때 데이터까지 해제합니다. 터미널이 `ENOENT`를 돌려주면 해당 이미지를 다시 올리고 `ENOMEM`이면 예산을 3/4로 줄입니다. 예산 하한은 48입니다.

### 2.2 출력과 레이아웃

- [cell_diff.rs](../crates/gc-tui/src/render/cell_diff.rs)는 이중 버퍼를 비교해 바뀐 셀만 씁니다. 출력은 동기화 업데이트(`?2026`)로 감쌉니다.
- [runner.rs](../crates/gc-tui/src/runner.rs)는 다음 마감 시각까지 잠듭니다. 리사이즈는 120ms 동안 조용해진 뒤 전체를 다시 그립니다.
- `PoseLayout::from_value()`는 `srcWidth`·`srcHeight`를 JSON 정수뿐 아니라 실수(`392.0`)로도 읽어 256×256 기본 배치로 떨어지지 않습니다. 셀 종횡비(`height / width`)는 `crossterm::terminal::window_size()`(`TIOCGWINSZ`), 응답을 기다리지 않는 `CSI 16 t`, 기본값 2.0 순으로 정합니다. `CSI 16 t`는 크기마다 한 번 보내고 리사이즈가 가라앉으면 다시 보냅니다. 이 값은 [sprite_geometry.rs](../crates/gc-tui/src/sprite_geometry.rs)를 거쳐 Kitty와 Half-block 배치에 똑같이 쓰이고 `HalfblockCacheKey`에도 비트 값으로 들어갑니다.
- [chrome.rs](../crates/gc-tui/src/render/chrome.rs)의 `compute_layout`이 높이에 따라 UI를 줄입니다.

| 터미널 높이 | 말풍선 | 지표 행 | 하단 힌트 |
| :--- | :---: | :---: | :---: |
| 18 이상 | 표시 | 3 | 표시 |
| 12–17 | 생략 | 3 | 표시 |
| 8–11 | 생략 | 2 | 생략 |
| 7 이하 | 생략 | 0 | 생략 |

## 3. 입력과 텍스트

- [input.rs](../crates/gc-tui/src/input.rs): 청크 경계에 걸친 UTF-8과 ESC 시퀀스를 모아 키, 마우스, Kitty 응답, `CSI 16 t`의 셀 크기 응답(`ESC [ 6 ; <h> ; <w> t`)으로 나눕니다. 이름 편집 중에는 텍스트 입력 모드로 해석합니다.
- [pose_picker.rs](../crates/gc-tui/src/pose_picker.rs): 검색할 수 있는 포즈 선택기입니다.
- [selection.rs](../crates/gc-tui/src/selection.rs): 드래그한 화면 텍스트를 OSC 52와 `wl-copy`로 복사합니다.
- [text.rs](../crates/gc-tui/src/text.rs): 그래핌 단위의 표시 폭 계산, 말줄임, 줄바꿈입니다. CJK와 이모지는 2컬럼입니다.

## 4. 로컬라이제이션 (`gc-engine`)

- [l10n.rs](../crates/gc-engine/src/l10n.rs): 언어는 `ko`, `en`, `ja`, `zh`, `zh-TW`입니다. UI 문구, 동작 라벨, 남은 시간 표시, 대사 병합을 담당합니다.
- [quotes-ko.json](../crates/gc-engine/data/quotes-ko.json): 한국어 대사입니다. 빌드할 때 바이너리에 포함하므로 고치면 다시 빌드해야 합니다. 다른 언어의 대사는 원본 플러그인에서 읽고 `custom-quotes.json`을 병합합니다.
- [quotes-claude-ko.json](../crates/gc-engine/data/quotes-claude-ko.json): Claude-chan의 한국어 대사입니다. 대사가 없는 동작은 대신 보여 주는 영상의 대사를 씁니다.
- [player_name.rs](../crates/gc-engine/src/l10n/player_name.rs): 이름을 16컬럼으로 정리하고 받침을 판별해 조사를 붙입니다. 템플릿 문법은 [PERSONA](PERSONA.md)에 있습니다.
