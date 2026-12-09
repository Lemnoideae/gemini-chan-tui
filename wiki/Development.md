# Development

## 검사 실행

```bash
npm install         # 개발 의존성(TypeScript, @types/node)만 설치
npm run typecheck   # tsc --noEmit (JSDoc 타입 검사)
npm test            # node --test tests/*.test.mjs
```

- 런타임 npm 의존성은 없습니다. Node.js 내장 모듈만 씁니다.
- 일부 테스트는 원본 플러그인의 에셋과 `actions.json`을 읽습니다. 원본 플러그인이 설치되어 있어야 합니다.
- 오버레이 헤드리스 테스트([`tests/overlay-headless.py`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/tests/overlay-headless.py))는 `npm test` 안에서 실행됩니다. GTK4 layer-shell과 PyGObject Cairo 바인딩이 없으면 건너뜁니다.
- [`tests/docs-links.test.mjs`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/tests/docs-links.test.mjs)는 README, `docs/`, `wiki/`의 링크와, `--help`에 있는 옵션·단축키가 이 Wiki에 빠짐없이 있는지 검사합니다.

## 저장소 구조

| 경로 | 역할 |
| :--- | :--- |
| `bin/gemini-chan-tui.mjs` | TUI 진입점 |
| `bin/gemini-chan-overlay.mjs` | Wayland 오버레이 런처, 원격 제어 |
| `bin/tui-hook.mjs` | 사용자 훅 (도구 분류, `/tasks` 감지) |
| `bin/statusline-bridge.mjs` | `statusLine` 텔레메트리 브리지 |
| `bin/extract-frames.mjs` | WebM → PNG 프레임 추출 |
| `src/state.mjs` | 상태 엔진: 포즈·말풍선 스케줄링, 설정 저장 |
| `src/tui.mjs`, `src/input.mjs`, `src/pose-picker.mjs`, `src/selection.mjs` | TUI 렌더 루프, 키·마우스 입력, 포즈 피커, 텍스트 선택 |
| `src/render-kitty.mjs`, `src/render-halfblock.mjs`, `src/png.mjs`, `src/frames.mjs`, `src/sprite-geometry.mjs` | 렌더러, PNG 디코더, 프레임 캐시, 배율·크롭 계산 |
| `src/overlay-bridge.mjs` | 오버레이와 상태 엔진 사이의 NDJSON 브리지 |
| `src/tool-classifier.mjs`, `src/background-tasks.mjs`, `src/hook-installer.mjs`, `src/antigravity-presence.mjs`, `src/quota-poller.mjs` | 에이전트 연동 |
| `src/i18n-ko.mjs`, `src/player-name.mjs`, `src/quotes-ko.json`, `src/text.mjs` | 한국어 UI·대사, 호칭·조사, 표시 폭 |
| `overlay/wayland_overlay.py`, `overlay/tray.py` | GTK4 layer-shell 오버레이, 시스템 트레이 |
| `tests/` | `node --test` 테스트와 오버레이 헤드리스 테스트 |
| `docs/` | 내부 구조 문서 |
| `wiki/` | 이 Wiki의 원본 |

## 내부 구조 문서

| 문서 | 내용 |
| :--- | :--- |
| [project_overview](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261208-1215-project_overview.md) | 개요, CLI, 런타임 파일 계약 |
| [architecture_and_code_map](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261208-1215-architecture_and_code_map.md) | 아키텍처, 모듈 코드 맵, 상태 엔진 우선순위 |
| [rendering_and_i18n_internals](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261208-1215-rendering_and_i18n_internals.md) | 프레임 추출, 렌더러, 입력 파서, 조사 엔진 |
| [wayland_overlay_integration](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261209-1717-wayland_overlay_integration.md) | 오버레이 IPC, 시그널, 트레이 |
| [PERSONA](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/PERSONA.md) | 한국어 페르소나·대사 기준 |

## Wiki 수정

Wiki는 저장소의 `wiki/` 폴더가 원본입니다.

1. `wiki/*.md`를 고쳐 PR을 보냅니다. 파일명이 페이지 제목이 되고, `_Sidebar.md`는 사이드바입니다.
2. Wiki 페이지끼리, 그리고 저장소 파일로는 전체 URL(`https://github.com/Lemnoideae/gemini-chan-tui/wiki/...`, `.../blob/dev/...`)로 링크합니다. 상대 경로 링크는 Wiki에서 깨집니다.
3. `dev`에 병합되면 [`Sync wiki` 워크플로](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/.github/workflows/sync-wiki.yml)가 `scripts/sync-wiki.sh --push`로 자동 게시합니다. Actions 탭에서 수동으로 실행할 수도 있습니다.
4. 로컬에서 미리 보려면 `scripts/sync-wiki.sh`를 인자 없이 실행하세요. 게시하지 않고 바뀔 내용만 보여 줍니다.
