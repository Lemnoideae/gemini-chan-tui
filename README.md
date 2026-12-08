# gemini-chan-tui

[OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) 플러그인을 터미널에서 실행할 수 있도록 구현한 **Zero-dependency Node.js(ESM) TUI 컴패니언**입니다.  
원본 플러그인(`~/.gemini/config/plugins/gemini-chan/`)을 읽기 전용으로 유지한 채 에셋과 코어 스케줄링·컨텍스트 모듈을 재사용하며, Kitty Graphics / Unicode Truecolor 하프블록 듀얼 렌더러, 실시간 에이전트 상태줄 연동, 한국어(`ko`) 기본 페르소나 및 호칭/조사 시스템을 제공합니다.

> [!IMPORTANT]
> 이 프로그램은 원본 플러그인 없이 단독 실행할 수 없습니다. 실행을 위해서는 반드시 [OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) 플러그인이 `~/.gemini/config/plugins/gemini-chan/`에 설치되어 있어야 합니다(WebM/PNG 에셋, `actions.json`, 코어 스케줄링·컨텍스트 모듈 의존).

---

## 주요 기능

- **듀얼 스프라이트 렌더러**: Kitty Graphics 프로토콜과 순수 JS PNG 디코더 기반 Unicode Truecolor 하프블록(`▀`/`▄`) 렌더러를 지원하며 실행 중 `Alt+A`로 즉시 전환
- **24fps WebM 애니메이션 & 정적 폴백**: `ffmpeg`(`libvpx-vp9`, 알파 채널 보존)으로 24fps `256×256` 투명 PNG 시퀀스를 추출·캐싱하며, 캐시 부재 시 플러그인 2프레임 정적 PNG로 자동 폴백
- **실시간 에이전트 연동**: 훅 상태(`state.json`)와 `statusLine` 브리지(`cli-telemetry.json`)를 결합해 29개 포즈, 컨텍스트 사용량(`CTX`), 모델 할당량(`Quota`) 표시
- **한국어 기본 페르소나 & 호칭 엔진**: 기본 언어 `ko`(`KO → EN → JA → ZH`), 29개 동작별 한국어 대사 풀, 플레이어 이름 설정(`--name` / `n`) 및 받침 유무에 따른 조사(`아/야`, `은/는` 등) 자동 치환
- **적응형 레이아웃 & 리사이즈 복구**: 터미널 높이에 따른 UI 크롬 단계적 축약, Herdr/Kitty 리사이즈 시 캐시 초기화·재배치 복구, `edge_peek` 우측 밀착 클리핑 지원

---

## 요구 사항

- **[OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) (필수)**: 실행 전 미리 설치되어 있어야 합니다(`agy plugin install https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet`, 기본 경로 `~/.gemini/config/plugins/gemini-chan`).
- **Node.js (필수)**: ESM 지원, 외부 npm 런타임 의존성 없음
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
node ./bin/gemini-chan-tui.mjs [--renderer <auto|kitty|halfblock>] [--lang <ko|en|ja|zh>] [--name <name>]
```

| 옵션 | 설명 |
| :--- | :--- |
| `--renderer <auto\|kitty\|halfblock>` | 스프라이트 렌더러 지정 (기본 `auto`: 환경 자동 감지) |
| `--lang <ko\|en\|ja\|zh>` | UI 및 대사 언어 지정 (기본 `ko`) |
| `--name <name>` | 플레이어 이름 설정 (`""` 전달 시 해제) |
| `--extract-frames` | 24fps WebM 프레임 강제 추출 후 종료 |
| `-h`, `--help` | CLI 도움말 및 TUI 단축키 안내 출력 |

### 3) `statusline-bridge` 연동

[bin/statusline-bridge.mjs](bin/statusline-bridge.mjs)는 `agy` 등의 `statusLine` 훅이 `stdin`으로 전달하는 JSON 텔레메트리를 `cli-telemetry.json`에 원자적으로 기록하고 한 줄 ANSI 상태줄을 출력합니다(`GEMINI_CHAN_STATUSLINE_SILENT=1`로 출력 억제 가능).

---

## 주요 TUI 단축키

| 키 | 동작 |
| :--- | :--- |
| `Alt+A` | Kitty Graphics / Halfblock 렌더러 전환 |
| `p` / `Space` | 쓰다듬기 (수면 중 깨우기 포함) |
| `t` | 작업 중 콕 찌르기 |
| `f` | 토큰 간식 주기 |
| `m` / `]` / `[` | 다음 / 이전 포즈 고정 |
| `a` | 자동 모드 복귀 (에이전트 연동) |
| `n` | 플레이어 이름 인라인 편집 (`Enter`: 저장, `Esc`: 취소, `Ctrl+U`: 비우기) |
| `l` | 언어 순환 (`KO → EN → JA → ZH`) |
| `b` | 말풍선 켜기 / 끄기 |
| `?` | 단축키 도움말 오버레이 토글 |
| `q` / `Ctrl+C` | 종료 |

---

## 프로젝트 구조

| 경로 | 역할 |
| :--- | :--- |
| [package.json](package.json) | Zero-dependency ESM 패키지 정의 및 `test`·`extract-frames` 스크립트 |
| [bin/](bin) | CLI 진입점([gemini-chan-tui.mjs](bin/gemini-chan-tui.mjs)), 프레임 추출기([extract-frames.mjs](bin/extract-frames.mjs)), 상태줄 브리지([statusline-bridge.mjs](bin/statusline-bridge.mjs)) |
| [src/](src) | 경로·프레임·상태 엔진·Kitty/Halfblock 렌더러·PNG 디코더·스트림 입력 파서·유니코드 폭·한국어 i18n/호칭 엔진·대사 풀 |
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

```bash
npm test
# node --test tests/*.test.mjs (20개 테스트)
```

---

## 상세 문서

| 문서 | 설명 |
| :--- | :--- |
| [docs/261208-1215-project_overview.md](docs/261208-1215-project_overview.md) | 프로젝트 개요, CLI/환경변수, 런타임 파일 계약, 테스트 현황 |
| [docs/261208-1215-architecture_and_code_map.md](docs/261208-1215-architecture_and_code_map.md) | 아키텍처 다이어그램, 전체 모듈 코드 맵, 플러그인 경계, 상태 엔진 우선순위 |
| [docs/261208-1215-rendering_and_i18n_internals.md](docs/261208-1215-rendering_and_i18n_internals.md) | 프레임 추출, Kitty/Halfblock 렌더러, 리사이즈 복구, 입력·텍스트 폭·조사 엔진 |
| [docs/PERSONA.md](docs/PERSONA.md) | 한국어(`ko`) 페르소나 정체성, 말투 규칙, 조사 문법 및 대사 작성 체크리스트 |
