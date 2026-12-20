# Gemini-chan 아키텍처와 코드 맵

Last updated: 2026-12-20 23:21 +0900

`gemini-chan`의 crate 구성, 데이터 흐름, 원본 플러그인과의 경계, 상태 엔진 우선순위를 설명합니다.

---

## 1. 데이터 흐름

```mermaid
flowchart LR
  Agent["agy hooks"] --> State["state.json / active-conversation.json"]
  Agent --> Hook["gemini-chan hook"] --> Hint["tui-hook-hint.json"]
  Agent --> Status["gemini-chan statusline"] --> Telemetry["cli-telemetry.json"]
  State --> Engine["gc-engine (Engine)"]
  Hint --> Engine
  Telemetry --> Engine
  Quotes["custom-quotes.json"] --> Engine
  Plugin["원본 플러그인 (읽기 전용)"] --> Frames["gc-frames"]
  Plugin --> Engine
  Frames --> Cache["frame cache"]
  Frames --> Engine
  Engine --> TUI["gc-tui"] --> Terminal["터미널 (Kitty / half-block)"]
  Engine --> Overlay["gc-overlay"] --> Wayland["Wayland 컴포지터"]
```

`gc-tui`와 `gc-overlay`는 각자의 프로세스 안에 `gc-engine`을 하나씩 만듭니다. 두 화면은 런타임 디렉터리의 파일로 상태를 공유합니다.

## 2. crate 구성

| crate | 내부 의존 | 역할 |
| :--- | :--- | :--- |
| `gc-core` | - | 경로, JSON 입출력, 훅·상태줄 로직, 설치기, 파일 감시 |
| `gc-frames` | `gc-core` | 동작 목록, 스킨 팩, 프레임 추출·해석·디코딩·캐시 |
| `gc-engine` | `gc-core`, `gc-frames` | 포즈·말풍선 스케줄링, 로컬라이제이션, 호스트 정보 소스 |
| `gc-tui` | `gc-core`, `gc-engine`, `gc-frames` | 터미널 프런트엔드 |
| `gc-overlay` | `gc-core`, `gc-engine`, `gc-frames` | Wayland 오버레이 |
| `gemini-chan` | 위 다섯 crate | 실행 파일과 하위 명령 |

## 3. 코드 맵

### 3.1 `gemini-chan`

| 파일 | 역할 |
| :--- | :--- |
| [main.rs](../crates/gemini-chan/src/main.rs) | 하위 명령과 `argv[0]` 분기, `extract-frames` |
| [tui.rs](../crates/gemini-chan/src/tui.rs) / [overlay.rs](../crates/gemini-chan/src/overlay.rs) | TUI와 오버레이의 명령행, 사전 점검 |
| [hook.rs](../crates/gemini-chan/src/hook.rs) / [statusline.rs](../crates/gemini-chan/src/statusline.rs) | 훅과 상태줄의 입출력 |
| [install.rs](../crates/gemini-chan/src/install.rs) | 훅 등록·제거와 레거시 훅 이전 |

### 3.2 `gc-core`

| 파일 | 역할 |
| :--- | :--- |
| [paths.rs](../crates/gc-core/src/paths.rs) | 환경변수를 반영한 모든 파일 경로 |
| [json.rs](../crates/gc-core/src/json.rs) / [runtime.rs](../crates/gc-core/src/runtime.rs) | 원자적 JSON 입출력, 런타임 파일 종류 |
| [classify.rs](../crates/gc-core/src/classify.rs) / [hook.rs](../crates/gc-core/src/hook.rs) | 도구 분류, 훅 힌트 생성 |
| [statusline.rs](../crates/gc-core/src/statusline.rs) | 상태줄 한 줄 포맷 |
| [installer.rs](../crates/gc-core/src/installer.rs) | `hooks.json` 편집 |
| [watch.rs](../crates/gc-core/src/watch.rs) | 런타임 디렉터리 감시와 polling 폴백 |

### 3.3 `gc-frames`

| 파일 | 역할 |
| :--- | :--- |
| [actions.rs](../crates/gc-frames/src/actions.rs) / [skins.rs](../crates/gc-frames/src/skins.rs) | `actions.json`, 스킨 팩 |
| [characters.rs](../crates/gc-frames/src/characters.rs) | Claude-chan의 동작·대체 표, 캐릭터별 에셋과 캐시 경로, 듀엣 |
| [extract.rs](../crates/gc-frames/src/extract.rs) / [manifest.rs](../crates/gc-frames/src/manifest.rs) | `ffmpeg` 추출과 캐시 매니페스트 |
| [resolve.rs](../crates/gc-frames/src/resolve.rs) | 동작의 프레임 목록 결정 |
| [decode.rs](../crates/gc-frames/src/decode.rs) | PNG → RGBA |
| [cache.rs](../crates/gc-frames/src/cache.rs) / [prefetch.rs](../crates/gc-frames/src/prefetch.rs) | 바이트 예산 LRU, 선행 디코딩 창 |

### 3.4 `gc-engine`

| 파일 | 역할 |
| :--- | :--- |
| [engine/companion.rs](../crates/gc-engine/src/engine/companion.rs) | 엔진 본체: tick, 상호작용, 말풍선 |
| [engine/fast_scheduler.rs](../crates/gc-engine/src/engine/fast_scheduler.rs) | 작업 포즈 순환 |
| [engine/character.rs](../crates/gc-engine/src/engine/character.rs) | 모델 연동 캐릭터 전환, Claude-chan 프레임, 듀엣 재생 |
| [engine/files.rs](../crates/gc-engine/src/engine/files.rs) / [engine/persist.rs](../crates/gc-engine/src/engine/persist.rs) | 런타임 파일 갱신, 설정 저장 |
| [sources.rs](../crates/gc-engine/src/sources.rs) | 컨텍스트, 할당량, 실행 감지, 백그라운드 작업 |
| [l10n.rs](../crates/gc-engine/src/l10n.rs) | UI 문구, 대사 병합 |
| [upstream/](../crates/gc-engine/src/upstream) | 원본 플러그인 로직을 옮긴 모듈 |

### 3.5 `gc-tui`와 `gc-overlay`

| 파일 | 역할 |
| :--- | :--- |
| [gc-tui runner.rs](../crates/gc-tui/src/runner.rs) | TUI 이벤트 루프 |
| [gc-tui render/](../crates/gc-tui/src/render) | Kitty, half-block, 셀 diff, 주변 UI |
| [gc-tui input.rs](../crates/gc-tui/src/input.rs) | 키·마우스 입력 해석 |
| [gc-overlay app.rs](../crates/gc-overlay/src/app.rs) | 오버레이 이벤트 루프 |

오버레이 모듈은 [Wayland 오버레이 문서](261209-1717-wayland_overlay_integration.md)에 정리했습니다.

## 4. 원본 플러그인 경계

바이너리는 `~/.gemini/config/plugins/gemini-chan/`(`GEMINI_CHAN_PLUGIN_DIR`)에서 `actions.json`, 대사 파일, 스킨, WebM/PNG 에셋을 읽습니다. 플러그인의 JavaScript는 실행하지 않습니다.

필요한 로직은 [`gc-engine/src/upstream/`](../crates/gc-engine/src/upstream)에 Rust로 옮겼습니다. 설치된 플러그인과의 차분 검사는 [`tests/oracle/upstream/`](../tests/oracle/upstream)의 Node 스크립트가 맡고 `--features oracle`로 실행합니다.

## 5. 상태 엔진 우선순위

기본 전환 모드는 `loop-end`입니다. 자동 전환은 현재 클립이 한 번 끝날 때 반영하고 수동 조작은 바로 반영합니다. 대기 중인 대상은 `pending_pose`로 노출합니다.

`loop-end`에서 자동 대상은 다음 순서로 고릅니다. 수동 동작(고정 포즈, 쓰다듬기 반응, 장난감 등)은 이보다 앞섭니다.

| 순위 | source | 조건 |
| :---: | :--- | :--- |
| 1 | `hook-error` | 래치한 훅 에러 |
| 2 | `sleep-startle` | 수면 중에 생긴 에러로 깨어남 |
| 3 | `hook-work` | 유효한 훅 작업 |
| 4 | `hook-oneshot` | 래치한 훅 1회 동작 |
| 5 | `token-reward` | 작업 완료 뒤 토큰 간식 |
| 6 | `quota-reset` | 할당량 회복 (텔레메트리 작업이 없을 때) |
| 7 | `telemetry` / `idle` | 텔레메트리 작업, 없으면 시간대 루틴과 idle 순환 |

짧은 이벤트는 15초 동안 래치해 루프를 기다리는 사이에 사라지지 않게 합니다. 작업 포즈는 최소 5초 머물며 같은 작업이 이어지면 5초마다 작업 풀 안에서 직전과 다른 영상으로 순환합니다. `sleeping`과 `dangling`에서 벗어날 때는 루프 끝을 기다리지 않습니다. 정확한 분기는 [companion.rs](../crates/gc-engine/src/engine/companion.rs)를 보세요.

## 6. 지켜야 할 불변식

| 이름 | 내용 | 위치 |
| :--- | :--- | :--- |
| M1 | 디코딩 결과 캐시는 항목 수가 아니라 바이트 예산으로 제한 | [cache.rs](../crates/gc-frames/src/cache.rs) |
| M2 | 디코딩은 선행 창 안의 프레임만 | [prefetch.rs](../crates/gc-frames/src/prefetch.rs) |
| M3 | 오버레이가 디코딩한 프레임은 디스크에서 다시 읽음 | [sprite.rs](../crates/gc-overlay/src/sprite.rs) |
| C1 | 다음 마감 시각까지 잠드는 동적 스케줄링 | [runner.rs](../crates/gc-tui/src/runner.rs), [app.rs](../crates/gc-overlay/src/app.rs) |
| C2 | 파일 감시 알림으로 깨어나고 실패하면 polling | [watch.rs](../crates/gc-core/src/watch.rs) |
| C3 | 화면이 같으면 터미널에 아무것도 쓰지 않음 | [cell_diff.rs](../crates/gc-tui/src/render/cell_diff.rs) |
| P1 | 상위 플러그인과 공유하는 런타임 파일의 형식 유지 | [runtime.rs](../crates/gc-core/src/runtime.rs) |
