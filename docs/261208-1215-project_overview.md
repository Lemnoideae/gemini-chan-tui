# Gemini-chan 프로젝트 개요

Last updated: 2026-12-20 23:21 +0900

`gemini-chan`은 `gemini-chan-antigravity-pet` 플러그인의 캐릭터를 터미널과 Wayland 데스크톱에 띄우는 단일 Rust 바이너리입니다. 원본 플러그인 디렉터리는 읽기만 합니다.

---

## 1. 문서

| 문서 | 내용 |
| :--- | :--- |
| [architecture_and_code_map](261208-1215-architecture_and_code_map.md) | crate 구성, 코드 맵, 상태 엔진 |
| [rendering_and_i18n_internals](261208-1215-rendering_and_i18n_internals.md) | 프레임, 렌더러, 입력, 로컬라이제이션 |
| [wayland_overlay_integration](261209-1717-wayland_overlay_integration.md) | Wayland 오버레이 |
| [PERSONA](PERSONA.md) | 한국어 페르소나와 대사 기준 |

## 2. 하위 명령

| 명령 | 역할 |
| :--- | :--- |
| `gemini-chan tui` | 터미널 UI ([TUI Guide](../wiki/TUI-Guide.md)) |
| `gemini-chan overlay` | Wayland 오버레이 ([Wayland Overlay](../wiki/Wayland-Overlay.md)) |
| `gemini-chan hook` | 훅 이벤트를 받아 응답을 쓰고 힌트 파일 갱신. 종료 코드는 항상 `0` |
| `gemini-chan statusline` | 텔레메트리를 저장하고 상태줄 출력. 종료 코드는 항상 `0` |
| `gemini-chan install-hook` / `uninstall-hook` | 사용자 훅 등록 / 제거 |
| `gemini-chan extract-frames` | WebM 프레임 추출 (`--force`, `--fps`, `--size`, `--character`) |

`-h`/`--help`는 하위 명령 목록을, `--version`은 버전을 출력합니다. 실행 이름이 `gemini-chan-tui`나 `gemini-chan-overlay`이면 각각 `tui`, `overlay`로 동작합니다([main.rs](../crates/gemini-chan/src/main.rs)).

## 3. 실행 환경

| 항목 | 용도 |
| :--- | :--- |
| Linux | 지원 플랫폼. 릴리스 tarball은 `x86_64` |
| 원본 플러그인 | `actions.json`, 대사, WebM/PNG 에셋 |
| `ffmpeg` (`libvpx-vp9`) | 프레임을 추출할 때만 |
| `wlr-layer-shell` 컴포지터, `fc-match` | 오버레이 |
| Rust 1.100 이상 | 소스에서 빌드할 때만 |

## 4. 환경변수

| 환경변수 | 용도 | 기본값 |
| :--- | :--- | :--- |
| `GEMINI_CHAN_PLUGIN_DIR` | 원본 플러그인 경로 | `~/.gemini/config/plugins/gemini-chan` |
| `GEMINI_CHAN_DATA_DIR` | 런타임 디렉터리 | `~/.antigravity-gemini-chan` |
| `GEMINI_CHAN_CACHE_DIR` | 프레임 캐시 | `~/.cache/gemini-chan-tui/frames` |
| `GEMINI_CHAN_STATUSLINE_SILENT` | `1`이면 상태줄 출력 끄기 | 미설정 |
| `GEMINI_CHAN_DEBUG_INPUT` / `GEMINI_CHAN_DEBUG_BUBBLE` | `1`이면 디버그 로그 기록 | 미설정 |
| `HERDR_ENV`, `KITTY_WINDOW_ID`, `TERM_PROGRAM` | 렌더러 자동 감지 | - |

빈 값은 설정하지 않은 것과 같습니다([paths.rs](../crates/gc-core/src/paths.rs)).

## 5. 런타임 파일 계약

파일 종류와 쓰기 형식은 [runtime.rs](../crates/gc-core/src/runtime.rs)가 정의합니다.

| 파일 (`~/.antigravity-gemini-chan/`) | 쓰는 쪽 | 내용 |
| :--- | :--- | :--- |
| `state.json` | 원본 플러그인 | 세션별 에이전트 상태 |
| `active-conversation.json` | 원본 플러그인 | 활성 대화 |
| `tui-hook-hint.json` | `gemini-chan hook` | 이벤트, 도구 이름, 분류, `tasks` 경로 |
| `cli-telemetry.json` | `gemini-chan statusline` | 모델, 컨텍스트, 할당량 |
| `tui-config.json` | TUI, 오버레이 | 언어, 이름, 렌더러, 말풍선, 자동 모드, `characterMode`·`defaultCharacter`·`claudeSkin` |
| `overlay-config.json` | 오버레이 | 크기, 위치, 레이어, 그림자, 링 |
| `overlay.pid` | 오버레이 | 실행 중인 PID |
| `quota-snapshot.json` | 원본 플러그인과 공유 | 할당량 캐시 |
| `routine-greetings.json` | 원본 플러그인과 공유 | 일일 인사 기록 |
| `custom-quotes.json` | 사용자 | 사용자 대사 |
| `packs/skins/` | 사용자 | 스킨 팩 |

## 6. 훅 등록과 이전

`install-hook`은 `~/.gemini/config/hooks.json`의 `gemini-chan-tui` 키에 `'<exe>' 'hook'`을 6개 이벤트로 등록합니다. JSON 객체가 아닌 파일은 바꾸지 않습니다.

`tui`와 `overlay`는 시작할 때 그 키의 명령이 예전 Node 훅 스크립트를 가리키는지 확인하고 가리키면 현재 바이너리로 바꿉니다. 파일이나 키가 없으면 아무것도 만들지 않습니다([installer.rs](../crates/gc-core/src/installer.rs)).

## 7. 측정값

개발 환경에서 잰 값이며 조건에 따라 달라집니다. 측정 도구는 [bench](../bench/README.md)에 있습니다.

| 대상 | 조건 | 최대 RSS | CPU | 이전 Node/Python 구현 |
| :--- | :--- | :--- | :--- | :--- |
| `hook` | release, 200회 | 2.97 MiB | 0.69 ms (중앙값) | 약 53 MiB, 23–25 ms |
| `statusline` | release, 200회 | 3.01 MiB | 0.70 ms (중앙값) | 약 53 MiB, 23–25 ms |
| `tui` Kitty | tmux 200×60, 4x | 8.0 MiB | 0.95% | 89.5 MiB, 3.42% |
| `tui` Halfblock | tmux 200×60, 4x | 14.3 MiB | 1.85% | 565.2 MiB, 9.47% |
| `overlay` | COSMIC, 600초 | 29.0 MiB | 1.37–1.77% | PSS 330.6 MiB, 4.93% |

`overlay`의 60분 연속 실행 최대 RSS는 36.44 MiB, RSS+Swap은 38.28 MiB였습니다.

## 8. 테스트

```bash
cargo test --workspace --locked
cargo test --workspace --all-features --locked   # 원본 플러그인과 Node.js 필요
```

골든 벡터 테스트는 Node 없이 돕니다. [repo_checks.rs](../crates/gemini-chan/tests/repo_checks.rs)는 문서 링크와 명령행 문서화를 검사합니다.
