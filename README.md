# gemini-chan-tui

[OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) 플러그인을 터미널에서 실행할 수 있도록 구현한 **Zero-dependency Node.js(ESM) TUI 컴패니언**입니다.  
원본 플러그인(`~/.gemini/config/plugins/gemini-chan/`)을 읽기 전용으로 유지한 채 에셋과 코어 스케줄링·컨텍스트 모듈을 재사용하며, Kitty Graphics / Unicode Truecolor 하프블록 듀얼 렌더러, 실시간 에이전트 상태줄 연동, 한국어(`ko`) 기본 페르소나 및 호칭/조사 시스템을 제공합니다.

> [!IMPORTANT]
> 이 프로그램은 원본 플러그인 없이 단독 실행할 수 없습니다. 실행을 위해서는 반드시 [OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) 플러그인이 `~/.gemini/config/plugins/gemini-chan/`에 설치되어 있어야 합니다(WebM/PNG 에셋, `actions.json`, 코어 스케줄링·컨텍스트 모듈 의존).

---

## 원본(`gemini-chan-antigravity-pet`)과의 차이점

`gemini-chan-tui`는 원본 플러그인의 에셋·훅·설정 파일을 그대로 공유하면서, **Antigravity IDE나 Electron 창 없이 터미널 또는 Wayland 데스크톱에서 함께 띄울 수 있는 컴패니언**입니다.

| 구분 | `gemini-chan-antigravity-pet` (원본) | `gemini-chan-tui` (이 프로젝트) |
| :--- | :--- | :--- |
| **실행 환경** | Antigravity IDE 사이드바 + 선택적 Electron 데스크톱 창 | 터미널 TUI 또는 GTK4 layer-shell Wayland 오버레이 |
| **기본 언어 & 호칭** | 영어(`EN`) · 중국어(`ZH`) · 일본어(`JA`) | **한국어(`KO`) 기본 지원**(`KO/EN/JA/ZH` 전환) + 플레이어 이름과 받침에 맞춘 한국어 조사 자동 적용 |
| **조작 방식** | 마우스 클릭·드래그, 우클릭 메뉴, 사이드바 설정 중심 | 키보드 단축키(포즈 검색, 크기·배율, 장난감, 할당량 전환 등)와 터미널 마우스 조작 모두 지원 |
| **화면 표시 & 크기** | 브라우저/Electron 투명 영상 + 원형 Quota/CTX 링 UI | 터미널 그래픽(Kitty) / Truecolor 텍스트 렌더러 전환, 좁은 창 자동 축약, 정수 배율 고정 크롭 모드 지원 |
| **시간대·수면 연출** | 기본 수면(`sleeping`) 및 대기(`idle`) 대사 | 시각별 수면(`낮잠 자는 중` / `꾸벅꾸벅`), 졸릴 때 깨우기·대롱대롱·`화들짝 기상` 반응, 시간대별 대기·간식 대사 추가 |
| **데스크톱 전용 기능** | 풍경/마림바 효과음(SFX), 링 전용 미니 위젯, 화면 자유 이동 | Wayland 플로팅 캐릭터·말풍선·CTX/Quota 링 및 드래그 이동 (효과음 미지원) |

> [!TIP]
> 원본 플러그인 디렉터리(`~/.gemini/config/plugins/gemini-chan/`)는 수정하지 않고 읽기 전용으로만 참조하며, 런타임 상태·설정은 원본과 같은 경로(`~/.antigravity-gemini-chan/`)를 공유하므로 IDE와 터미널을 함께 사용해도 자연스럽게 연동됩니다.

---

## 주요 기능

- **Wayland 오버레이**: layer-shell을 지원하는 컴포지터에서 워크스페이스 전환 시에도 유지되는 캐릭터·말풍선·CTX/Quota 원형 링을 제공하며, 투명 영역은 클릭을 통과시킵니다.
- **작업 분류 및 대기**: 사용자 훅으로 문서 쓰기 `notes`, 코드 쓰기 `coding`, 설정·도구 조작 `wrench`, 읽기 `reading`, 검색 `searching`을 구분합니다. `/tasks` 백그라운드 작업이 계속되면 작업 포즈를 유지합니다. Antigravity가 없으면 기본 숨김이고 TUI에서 `h`로 호출할 수 있습니다.
- **듀얼 스프라이트 렌더러**: Kitty Graphics 프로토콜과 순수 JS PNG 디코더 기반 Unicode Truecolor 하프블록(`▀`/`▄`) 렌더러를 지원하며 실행 중 `Alt+A`로 즉시 전환
- **24fps WebM 애니메이션 & 정적 폴백**: `ffmpeg`(`libvpx-vp9`, 알파 채널 보존)으로 24fps `256×256` 투명 PNG 시퀀스를 추출·캐싱하며, 캐시 부재 시 플러그인 2프레임 정적 PNG로 자동 폴백
- **실시간 에이전트·Quota·장난감 연동**: 훅(`state.json`), `statusLine` 브리지(`cli-telemetry.json`), `agy usage` 폴러를 결합해 29개 포즈·`CTX`·`Quota`(표시 풀 기준 저잔량·실제 회복 시 `reset_hype`)를 표시하고, 장난감 모드(`w`/`e`) 및 포즈별 말풍선 색상·작업 중 회전 테두리를 제공
- **한국어 기본 페르소나 & 시각별 연출**: 기본 언어 `ko`(`KO → EN → JA → ZH`), 플레이어 이름/받침 조사 자동 치환, 시각별 수면(`낮잠 자는 중`/`꾸벅꾸벅`)·기상(`화들짝 기상` 포함)·시간대별 대기 및 식사 시간 간식 대사 지원
- **적응형 레이아웃 & 고정 배율 크롭**: 터미널 높이에 따른 UI 축약, 리사이즈 캐시 복구, `edge_peek` 우측 클리핑, 창이 작아져도 정수 배율을 유지한 채 크롭

---

## 요구 사항

- **[OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) (필수)**: 실행 전 미리 설치되어 있어야 합니다(`agy plugin install https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet`, 기본 경로 `~/.gemini/config/plugins/gemini-chan`).
- **Node.js (필수)**: ESM 지원, 외부 npm 런타임 의존성 없음
- **Wayland 오버레이 전용**: layer-shell 지원 Wayland 컴포지터와 `gtk4`, `gtk4-layer-shell`, `python3-gobject`, `python3-cairo` (배포판에 따라 PyGObject Cairo 바인딩도 필요)
- **`ffmpeg` (선택)**: `libvpx-vp9` 지원 — 24fps WebM 프레임 추출 시에만 필요

---

## 빠른 시작 및 CLI 옵션

### 1) 24fps 애니메이션 프레임 추출 (선택)

```bash
npm run extract-frames
# 또는
node ./bin/gemini-chan-tui.mjs --extract-frames
```

### 2) TUI 실행

```bash
node ./bin/gemini-chan-tui.mjs \
  [--renderer <auto|kitty|halfblock>] \
  [--scale <auto|1x|2x|3x|4x|5x|6x>] \
  [--lang <ko|en|ja|zh>] [--name <name>] \
  [--mouse | --no-mouse]
```

| 옵션 | 설명 |
| :--- | :--- |
| `--renderer <auto\|kitty\|halfblock>` | 스프라이트 렌더러 지정 (기본 `auto`: 환경 자동 감지) |
| `--scale <auto\|1x\|2x\|3x\|4x\|5x\|6x>` | 세션 배율 (`1`–`6` 허용); 정수 배율은 크롭, `auto`는 창에 맞춤 |
| `--lang <ko\|en\|ja\|zh>` | UI 및 대사 언어 지정 (기본 `ko`) |
| `--name <name>` | 플레이어 이름 설정 (`""` 전달 시 해제) |
| `--mouse` / `--no-mouse` | 이번 세션의 터미널 마우스 입력 보고 켜기 / 끄기 |
| `--always-show` | Antigravity가 없어도 캐릭터 표시 |
| `--install-hook` / `--uninstall-hook` | 사용자 훅 등록 / 제거 후 종료 (기존 다른 훅 유지) |
| `--extract-frames` | 24fps WebM 프레임 강제 추출 후 종료 |
| `-h`, `--help` | CLI 도움말 및 TUI 단축키 안내 출력 |

### 3) Wayland 오버레이

```bash
node bin/gemini-chan-tui.mjs --install-hook   # 선택: 도구 분류와 /tasks 감지
node bin/gemini-chan-overlay.mjs --always-show --size 220
# 다른 터미널 또는 전역 단축키에서:
node bin/gemini-chan-overlay.mjs --toggle  # 표시 전환
node bin/gemini-chan-overlay.mjs --show    # 표시
node bin/gemini-chan-overlay.mjs --hide    # 숨김
node bin/gemini-chan-overlay.mjs --quit    # 종료
```

`--anchor`, `--margin-x`, `--margin-y`(음수 허용: 대사 창을 화면 가장자리에 밀착), `--layer top|overlay`, `--shadow off|soft|medium|strong`(기본 `medium`), `--no-bubble`, `--no-ctx`, `--no-quota`, `--lang`, `--name`도 지원합니다. 시스템 트레이 클릭으로 표시를 전환하고 우클릭 메뉴에서 설정을 바꿀 수 있습니다. CTX·Quota 링은 캐릭터와 별도로 드래그하며, 클릭하면 상세 카드가 열립니다. 휠은 캐릭터 크기 또는 Quota 풀을 바꾸고 중클릭은 간식·새로고침·표시 전환에 사용합니다. 대사 창이 데스크탑 오른쪽 끝에 밀착했을 때만 자동 대기 중 `edge_peek`(빼꼼 인사)이 나옵니다. COSMIC 등에서 `gemini-chan-overlay --toggle`을 전역 단축키로 지정할 수 있습니다. `node bin/gemini-chan-tui.mjs --uninstall-hook`으로 사용자 훅을 제거합니다.

### 4) `statusline-bridge` 연동

[bin/statusline-bridge.mjs](bin/statusline-bridge.mjs)는 `agy` 등의 `statusLine` 훅이 `stdin`으로 전달하는 JSON 텔레메트리를 `cli-telemetry.json`에 원자적으로 기록하고 한 줄 ANSI 상태줄을 출력합니다(`GEMINI_CHAN_STATUSLINE_SILENT=1`로 출력 억제 가능).

---

## 주요 TUI 단축키

| 키 | 동작 |
| :--- | :--- |
| `Alt+A` | Kitty Graphics / Halfblock 렌더러 전환 |
| `h` | 캐릭터 표시 / 숨김 (포즈 피커에서는 왼쪽 이동) |
| `s` / `0`–`6` | 배율 순환 / `auto`(창 맞춤) 또는 `1x`–`6x` 직접 선택 |
| `p` / `Space` | 쓰다듬기 (수면 중 깨우기 포함) |
| `t` | 작업 중 콕 찌르기 |
| `f` | 토큰 간식 주기 |
| `w` / `e` | 장난감 전환(깃털 낚시대·실뭉치) / 장난감으로 놀아주기 |
| `u` / `g` | 표시할 할당량(`Quota`) 풀 순환 / 할당량 수동 새로고침 |
| `m` | 포즈 선택 피커 열기 (아래 조작 참고) |
| `]` / `[` | 다음 / 이전 포즈 고정 |
| `a` | 자동 모드 복귀 (에이전트 연동) |
| `n` | 플레이어 이름 인라인 편집 (`Enter`: 저장, `Esc`: 취소, `Ctrl+U`: 비우기) |
| `l` | 언어 순환 (`KO → EN → JA → ZH`) |
| `b` | 말풍선 켜기 / 끄기 |
| `x` | 터미널 마우스 입력 토글 (끄면 일반 드래그 텍스트 선택 가능) |
| `?` | 단축키 도움말 오버레이 토글 |
| `q` / `Ctrl+C` | 종료 |

**포즈 선택 피커(`m`) 조작**:
- **이동**: `h`/`j`/`k`/`l` 또는 화살표, `PageUp`/`PageDown`, `g`/`G`(처음/끝)
- **검색**: `i`/`a`/`I`/`A`/`/`로 검색 입력 모드 진입 (`Esc`로 일반 모드 복귀, `Ctrl+U`로 검색어 지우기)
- **적용**: `Space`/`Tab`으로 1회 재생·고정 모드 전환, `Enter`로 선택 확정, `Esc`/`q`/`m`으로 닫기

---

## 마우스 조작

기본적으로 터미널 마우스 입력이 활성화되어 있으며, `x` 키 또는 `--no-mouse`로 끌 수 있습니다.

| 영역 | 조작 | 동작 |
| :--- | :--- | :--- |
| **스프라이트** | 좌클릭 | 쓰다듬기 (수면 중에는 깨우기) |
| **스프라이트** | 좌클릭 드래그 | 들어 올리기(`대롱대롱`) → 놓으면 내려놓기/삐짐 반응 |
| **스프라이트** | 우클릭 / 중클릭 | 장난감 놀아주기 / 토큰 간식 주기 |
| **스프라이트** | 휠 위 / 아래 | 배율 확대 / 축소 |
| **상단 헤더 배지** | 좌클릭 | 배지별 전환 (장난감 · 자동/피커 · 렌더러 · 배율 · 언어) |
| **할당량(`Quota`) 줄** | 좌클릭·휠 / 우클릭 | 표시 할당량 풀 순환 / 할당량 즉시 새로고침 |
| **말풍선** | 좌클릭 | 말풍선 켜기 / 끄기 |
| **텍스트 영역(스프라이트 외)** | 좌클릭 드래그 | 드래그한 텍스트 자동 클립보드 복사 (`x`로 끄거나 `Shift`+드래그로 터미널 기본 선택도 가능) |
| **포즈 피커 / 도움말** | 좌클릭·우클릭·휠 | 피커 항목 좌클릭 확정 · 우클릭 1회/고정 전환 · 휠 스크롤 · 바깥 클릭 닫기 (도움말은 좌클릭으로 닫기) |

---

## 프로젝트 구조

| 경로 | 역할 |
| :--- | :--- |
| [package.json](package.json) | Zero-dependency ESM 패키지 정의 및 `test`·`typecheck`·`extract-frames` 스크립트 |
| [bin/](bin) | CLI 진입점([gemini-chan-tui.mjs](bin/gemini-chan-tui.mjs)), 프레임 추출기([extract-frames.mjs](bin/extract-frames.mjs)), 상태줄 브리지([statusline-bridge.mjs](bin/statusline-bridge.mjs)) |
| [src/](src) | 경로·프레임·상태 엔진·Kitty/Halfblock 렌더러·PNG 디코더·스트림 입력 파서·유니코드 폭·한국어 i18n/호칭 엔진·대사 풀 |
| [overlay/](overlay) | Wayland 캐릭터·독립 CTX/Quota 링과 상세 카드, 시스템 트레이 |
| [tests/](tests) | `node --test` 기반 회귀 테스트 스위트([tui.test.mjs](tests/tui.test.mjs)) |
| [docs/](docs) | 프로젝트 상세 문서, 아키텍처 맵, 내부 구현 해설, 한국어 페르소나 기준서 |

---

## 환경변수 및 테스트

| 환경변수 | 용도 | 기본값 |
| :--- | :--- | :--- |
| `GEMINI_CHAN_PLUGIN_DIR` | 원본 플러그인 경로 재정의 | `~/.gemini/config/plugins/gemini-chan` |
| `GEMINI_CHAN_DATA_DIR` | 런타임 상태·설정 디렉터리 재정의 | `~/.antigravity-gemini-chan` |
| `GEMINI_CHAN_CACHE_DIR` | 추출된 PNG 프레임 캐시 경로 재정의 | `~/.cache/gemini-chan-tui/frames` |
| `GEMINI_CHAN_STATUSLINE_SILENT` | `1` 설정 시 상태줄 브리지 표준출력 억제 | 미설정 |
| `GEMINI_CHAN_DEBUG_INPUT` | `1` 설정 시 원시 입력·마우스 로그 기록 (`input-debug.log`) | 미설정 |
| `GEMINI_CHAN_DEBUG_BUBBLE` | `1` 설정 시 말풍선 전환 로그 기록 (`bubble-debug.log`) | 미설정 |

```bash
npm run typecheck
npm test
# node --test tests/*.test.mjs
```

---

## 상세 문서

| 문서 | 설명 |
| :--- | :--- |
| [docs/261208-1215-project_overview.md](docs/261208-1215-project_overview.md) | 프로젝트 개요, CLI/환경변수, 런타임 파일 계약, 테스트 현황 |
| [docs/261208-1215-architecture_and_code_map.md](docs/261208-1215-architecture_and_code_map.md) | 아키텍처 다이어그램, 전체 모듈 코드 맵, 플러그인 경계, 상태 엔진 우선순위 |
| [docs/261209-1717-wayland_overlay_integration.md](docs/261209-1717-wayland_overlay_integration.md) | Wayland 오버레이·독립 링과 상세 카드·트레이·마우스 조작·NDJSON IPC·원격 시그널 |
| [docs/261208-1215-rendering_and_i18n_internals.md](docs/261208-1215-rendering_and_i18n_internals.md) | 프레임 추출, Kitty/Halfblock 렌더러, 리사이즈 복구, 입력·텍스트 폭·조사 엔진 |
| [docs/PERSONA.md](docs/PERSONA.md) | 한국어(`ko`) 페르소나 정체성, 말투 규칙, 조사 문법 및 대사 작성 체크리스트 |
