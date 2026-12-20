# Gemini-chan Wayland 오버레이 구조

Last updated: 2026-12-20 23:21 +0900

`gemini-chan overlay`는 `gc-overlay` crate가 구현합니다. 옵션과 사용법은 [Wayland Overlay](../wiki/Wayland-Overlay.md)에 있습니다.

---

## 1. 전체 구조

하나의 `calloop` 루프([app.rs](../crates/gc-overlay/src/app.rs))가 Wayland 이벤트, 시그널, 런타임 파일 감시, 할당량 worker, 트레이를 처리합니다. 상태 엔진 `gc-engine`은 같은 프로세스에서 돌고 [controller.rs](../crates/gc-overlay/src/controller.rs)가 검증한 명령만 엔진에 전달합니다.

```mermaid
flowchart LR
  Wayland["Wayland events"] --> App["app.rs (calloop)"]
  Signals["signals"] --> App
  Watcher["runtime watcher"] --> App
  Tray["ksni tray"] --> App
  App --> Controller["controller.rs"] --> Engine["gc-engine"]
  Engine --> Render["sprite / hud / rings / menu_ui"]
  Render --> Buffers["wl_shm buffers"] --> Compositor["compositor"]
```

## 2. 시작 순서

[overlay.rs](../crates/gemini-chan/src/overlay.rs)가 다음을 차례로 확인합니다. 원격 제어 명령은 시그널을 보내고 바로 끝납니다.

1. `WAYLAND_DISPLAY`가 있는지
2. `overlay.pid`의 프로세스가 살아 있지 않은지
3. 컴포지터가 layer shell을 지원하는지
4. 레거시 훅 이전 뒤 앱 실행

PID 파일은 임시 파일을 hard link해 원자적으로 만듭니다([pid.rs](../crates/gc-overlay/src/pid.rs)).

## 3. 서피스

[wayland.rs](../crates/gc-overlay/src/wayland.rs)는 `smithay-client-toolkit`으로 `wlr-layer-shell` 서피스를 만들고 `wl_shm`(ABGR8888 또는 ARGB8888) 버퍼에 그립니다. 컴포지터에는 `zwlr_layer_shell_v1`과 `wp_viewporter`가 있어야 합니다. [surfaces.rs](../crates/gc-overlay/src/surfaces.rs)는 캐릭터와 두 링의 위치, 크기, 입력 영역을 컴포지터와 무관하게 계산합니다. 입력 영역 밖의 클릭은 아래 창으로 통과합니다.

## 4. 렌더링

| 모듈 | 역할 |
| :--- | :--- |
| [sprite.rs](../crates/gc-overlay/src/sprite.rs) | 프리멀티플라이드 스프라이트, 바이트 예산 캐시, `DiskSpriteCache` |
| [hud.rs](../crates/gc-overlay/src/hud.rs) | 말풍선, 하트, 장난감 배지 |
| [rings.rs](../crates/gc-overlay/src/rings.rs) | `CTX`·`Quota` 링과 상세 카드 |
| [render.rs](../crates/gc-overlay/src/render.rs) | `tiny-skia` 공용 벡터 렌더링 |

글자는 `cosmic-text`로 배치합니다. 글꼴 파일은 `fc-match`로 찾습니다.

`DiskSpriteCache`는 디코딩한 프레임을 `~/.cache/gemini-chan-tui/overlay-sprites-v1/`에 저장합니다. 원본 PNG의 크기나 수정 시각이 바뀌면 다시 디코딩하고 읽기나 쓰기에 실패하면 PNG를 직접 씁니다. 이때 메모리 캐시 예산은 4 MiB이고 디스크 캐시가 없으면 11 MiB입니다. 디스크 캐시의 기본 상한은 512 MiB(`DISK_CACHE_BUDGET`)입니다. 오버레이 시작 시와 누적 쓰기량이 32 MiB(`budget / 16`)에 이를 때마다 `prune()`이 이 상한을 확인합니다. `prune()`은 먼저 원본 PNG가 사라진 `.gcspr` 항목을 지웁니다. 이 단계는 `source_root`가 있을 때만 실행됩니다. 그다음 `(mtime, path)` 순으로 가장 오래된 `.gcspr` 파일부터 지워 예산 안으로 줄이고 빈 하위 디렉터리를 치웁니다. `.tmp.*` 임시 파일과 캐시 루트는 건드리지 않습니다.

## 5. 메뉴

[menu.rs](../crates/gc-overlay/src/menu.rs)가 메뉴 모델을 만들고 [menu_ui.rs](../crates/gc-overlay/src/menu_ui.rs)가 배치와 그리기를 맡습니다. [wayland/popup.rs](../crates/gc-overlay/src/wayland/popup.rs)는 단계마다 `xdg_popup`을 만듭니다.

| `--menu-mode` | 닫는 방식 |
| :--- | :--- |
| `catcher` (기본) | 화면 전체를 덮는 투명 layer 서피스가 바깥 클릭을 받음 |
| `focus-grab` | `xdg_popup` grab과 포커스 추적 |

`캐릭터` 하위 메뉴(`set_character` 명령)는 트레이에서도 한 단계로 남습니다. 포즈 메뉴는 엔진의 `character_actions()`를 씁니다.

## 6. 트레이

[tray.rs](../crates/gc-overlay/src/tray.rs)는 `ksni`로 StatusNotifierItem을 게시합니다. 아이콘은 [tray_icon.rs](../crates/gc-overlay/src/tray_icon.rs)가 만듭니다. 세션 버스가 없으면 `tray unavailable` 메시지만 남기고 계속 실행합니다.

## 7. 원격 제어

[signals.rs](../crates/gc-overlay/src/signals.rs)는 `overlay.pid`의 프로세스에 POSIX 시그널을 보냅니다.

| 옵션 | 시그널 |
| :--- | :--- |
| `--toggle` | `SIGUSR1` |
| `--show` / `--hide` | `overlay-signal.json`에 `mode`를 쓴 뒤 `SIGUSR2` |
| `--quit` | `SIGTERM` |

`SIGINT`와 `SIGTERM`은 정상 종료로 처리합니다.
