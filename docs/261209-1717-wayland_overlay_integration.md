# Gemini-chan Wayland 오버레이 연결 및 동작 구조

Last updated: 2026-12-09 22:36 +0900

이 문서는 [`bin/gemini-chan-overlay.mjs`](../bin/gemini-chan-overlay.mjs), [`src/overlay-bridge.mjs`](../src/overlay-bridge.mjs), [`overlay/wayland_overlay.py`](../overlay/wayland_overlay.py)가 어떻게 **Node.js 상태 엔진 ↔ GTK4 + `gtk4-layer-shell` ↔ Wayland 컴포지터** 사이를 연결해 워크스페이스 전환 유지, 투명 클릭 통과, 드래그 이동, 원격 단축키 제어를 구현하는지 설명합니다.

---

## 1. 전체 프로세스 및 Wayland 연결 구조

Node.js는 에이전트 상태 계산·프레임 스케줄링·설정 저장·원격 시그널 수신을 담당하고, Python subprocess는 `libgtk4-layer-shell.so.0`와 Cairo/Pango를 통해 실제 Wayland layer-shell 서피스 렌더링과 포인터 입력만 담당합니다.

```mermaid
flowchart LR
  Engine["Node src/state.mjs (createCompanionEngine)"] --> Bridge["Node src/overlay-bridge.mjs (42ms NDJSON)"]
  Launcher["Node bin/gemini-chan-overlay.mjs (PID + Signal Owner)"] --> Bridge
  Launcher -->|"spawn stdio pipe"| PyProc["Python overlay/wayland_overlay.py"]
  Bridge -->|"stdout: snapshot NDJSON"| PyProc
  PyProc -->|"stdout: action / set_config / set_visibility / quit"| Bridge
  PyProc -->|"CDLL interpose + GI"| LayerShell["libgtk4-layer-shell.so.0 (Gtk4LayerShell)"]
  LayerShell -->|"zwlr_layer_surface_v1 + wl_surface input_region"| Compositor["Wayland Compositor (COSMIC / Hyprland / Sway)"]
  RemoteCLI["gemini-chan-overlay --toggle / --show / --hide / --quit"] -->|"SIGUSR1 / SIGUSR2 + overlay-signal.json / SIGTERM"| Launcher
```

### 기동 및 런타임 상호작용 순서

```mermaid
sequenceDiagram
  participant CLI as gemini-chan-overlay.mjs
  participant Bridge as overlay-bridge.mjs
  participant Py as wayland_overlay.py
  participant Comp as Wayland Compositor

  CLI->>CLI: WAYLAND_DISPLAY 및 python3 Gtk4LayerShell 프로브
  CLI->>CLI: overlay.pid 원자적 생성 (flag wx + linkSync)
  CLI->>Py: python3 overlay/wayland_overlay.py (pipe)
  Py->>Py: CDLL libgtk4-layer-shell 선행 로드 후 Gtk.init()
  Py->>Comp: init_for_window + namespace + Layer.TOP + KeyboardMode.NONE
  CLI->>Bridge: createOverlayBridge() -> start()
  loop 매 42ms (변경 시에만 전송)
    Bridge-->>Py: snapshot NDJSON (framePath, bubble, context, quota, characterVisible)
    Py->>Comp: set_layer / set_anchor / set_margin / set_visible(bool)
    Py->>Comp: Cairo draw + surface.set_input_region(cairo.Region)
  end
  Py-->>Bridge: action / set_config / set_visibility / quit NDJSON
```

---

## 2. 사전 점검(Preflight)과 PID·프로세스 생명주기

진입점 [`bin/gemini-chan-overlay.mjs`](../bin/gemini-chan-overlay.mjs)는 실제 창을 띄우기 전에 환경 검증과 단일 인스턴스 잠금을 수행합니다.

1. **환경 점검 (`WAYLAND_DISPLAY` & 바인딩 프로브)**
   - 런처는 `process.env.WAYLAND_DISPLAY` 존재 여부를 검사하고 `python3 -c` 프로브로 `libgtk4-layer-shell.so.0` 로드·`Gtk.init()`·`Gtk4LayerShell.is_supported()`를 확인합니다. 컴포지터가 `wlr-layer-shell`을 지원하지 않거나 시스템 패키지가 없으면 실행 전에 오류를 출력하고 종료합니다.
2. **원자적 PID 잠금 (`overlay.pid`)**
   - 실행 중인 인스턴스가 있으면 `isPidAlive(pid)`로 중복 기동을 거부하고, 죽은 stale PID는 정리합니다.
   - 새 PID는 임시 파일(`flag: 'wx'`, 권한 `0o600`)을 `linkSync`로 `overlay.pid`에 연결해 경쟁 조건을 피합니다.
   - PID 파일에는 Python 자식이 아니라 Node 런처의 `process.pid`가 기록됩니다. 런처는 브리지 초기화 후 시그널 핸들러를 등록하고 종료 시 `removeOwnedPid`로 파일을 정리합니다.

### 2.1 의상과 링 CLI

`--skin <auto|default|id>`는 이번 세션의 의상을 선택합니다. `--ctx-ring <always|click|hidden>`과 `--quota-ring <always|click|hidden>`은 각각 링 표시 방식을 지정합니다. 기본은 `always`이며 기존 `--no-ctx`·`--no-quota`는 해당 링의 `hidden`에 대응합니다. CLI 옵션은 세션에만 적용되고 메뉴 변경은 저장됩니다.

---

## 3. GTK4 + `Gtk4LayerShell` Wayland 서피스 연결

실제 Wayland 프로토콜 바인딩은 [`overlay/wayland_overlay.py`](../overlay/wayland_overlay.py)가 담당합니다.

### 3.1 `libgtk4-layer-shell.so.0` 선행 로드 규칙

[`wayland_overlay.py`](../overlay/wayland_overlay.py)는 `CDLL('libgtk4-layer-shell.so.0')`를 호출한 뒤 `gi.require_version`과 `gi.repository` 동적 import로 GTK4와 `Gtk4LayerShell`을 로드합니다.
`gtk4-layer-shell`은 `libwayland-client` 심볼을 인터포즈(symbol interposition)해 일반 XDG toplevel 대신 `zwlr_layer_surface_v1`을 바인딩하는 방식이므로, GTK/GI 초기화보다 늦게 로드되면 `Gtk4LayerShell.is_supported()`가 `False`를 반환하거나 레이어 셸 서피스 연결에 실패합니다.

### 3.2 세 개의 독립 서피스와 위치

하나의 `GLib.MainLoop`에서 캐릭터용 `gemini-chan-overlay`와 `RingWindow` 두 개(`gemini-chan-overlay-ctx`, `gemini-chan-overlay-quota`)를 관리합니다. 세 `Gtk.Window`는 layer-shell 초기화 후 투명 CSS, `KeyboardMode.NONE`, 배타 영역 `0`, 설정된 `top`/`overlay` 레이어와 모서리 앵커를 사용합니다. 실제 워크스페이스 표시 동작은 컴포지터에 달려 있습니다.

`ctxPos`·`quotaPos`가 `null`이면 `default_ring_margins`가 캐릭터 옆의 안쪽 CTX, 바깥쪽 Quota 순서로 배치하고 캐릭터 이동·크기 변경을 따라갑니다. 링을 각각 드래그하면 `overlay-config.json`에 해당 위치가 저장되어 독립적으로 이동합니다. 메뉴의 위치 초기화(`reset_positions`)는 캐릭터 여백을 기본값으로, 두 링 위치를 `null`로 돌립니다. 캐릭터와 링은 저장 확인 전의 오래된 스냅샷으로 드래그 위치가 되돌아가지 않도록 처리합니다.

`characterVisible`이 거짓이면 세 창 모두 숨기지만 트레이는 유지합니다. 참이면 `showCharacter`가 캐릭터를, `ctxRingDisplay`와 `quotaRingDisplay`의 `always`·`click`·`hidden`이 각 링을 제어합니다. `click` 링은 캐릭터 좌클릭으로 쓰다듬기와 함께 표시를 전환하며, 캐릭터가 숨겨지거나 클릭 모드 링이 없어지면 표시 상태를 초기화합니다. 레거시 `showCtx`·`showQuota`는 모드와 동기화되어 구 설정과 호환됩니다. 각 서피스는 그려진 캐릭터·말풍선·장난감 또는 링·카드 사각형만 `cairo.Region` 입력 영역에 넣어 나머지 투명 영역을 클릭 통과시킵니다.

### 3.2.1 대사 창 기준 화면 경계와 오른쪽 끝 도킹

창 레이아웃은 고정 상수입니다: `BUBBLE_TOP_PAD=10`, `BUBBLE_H=66`, `SPRITE_TOP=86`, `BOTTOM_PAD=24`, 폭 `W = max(284, sprite_w + 24)`, 높이 `H = size + 110`. `bubble_rect(width)`가 대사 창 박스(`bw = min(width-16, 268)`, 가운데 정렬)를 계산하며, 말풍선이 꺼져 있거나 비어 있어도 같은 가상 박스를 씁니다.

`clamp_overlay_margins`는 좌·우·상단을 캐릭터 창이 아니라 **대사 창 박스** 기준으로 데스크탑 경계에 맞춥니다. 대사 창 바깥의 투명 여백만큼 음수 마진(`Gtk4LayerShell.set_margin`이 음수를 수용함)을 허용합니다. 하단은 창 하단 기준으로 캐릭터가 화면 아래로 빠지지 않게 합니다. 모니터 크기는 `monitor_geometry`(`Gdk.Display.get_monitor_at_surface`)로 얻으며 실현 전·헤드리스에서는 상한 없이 하한만 적용합니다. `set_margins`·`_apply_drag_delta`뿐 아니라 `apply_config`가 크기·앵커 변경 시 현재 마진을 재클램프하므로 크기를 줄여도 대사 창이 화면 밖으로 밀리지 않습니다. 링 창(`RingWindow`)도 `ring_visible_rect`와 `clamp_ring_margins`로 배지·열린 카드의 실제 가시 영역만 화면 안에 두고 투명 그림자 여백만큼 음수 마진을 허용하며, `realized`와 카드 열기·닫기 시 재클램프합니다. 두 창의 `_apply_drag_delta`는 `apply_clamped_drag_delta`를 공유해 경계·패널에 막힌 동안 `(dx, dy)` 초과분이 마진에 누적되거나 되돌릴 때 데드존으로 남지 않게 합니다. 브리지는 `marginX`/`marginY`와 `ctxPos`/`quotaPos`의 좌표를 `-600..10000`으로, CLI는 `--margin-x`/`--margin-y`의 부호 있는 정수를 받습니다.

`right_edge_metrics`는 대사 창 오른쪽 끝이 데스크탑 오른쪽 끝에서 `4px` 이내인지(도킹)와 창 로컬 좌표의 데스크탑 오른쪽 끝선을 구합니다. 도킹 상태가 바뀔 때만 `{"type":"set_edge_docked","docked":bool}`을 한 번 보냅니다. 도킹 중 `edge_peek`(`align: right`)은 잘린 오른쪽 끝선(`sx + visible_width`)을 데스크탑 오른쪽 끝선에 맞춰 그립니다. 도킹이 아닌 수동 선택은 기존 배치를 유지합니다.

브리지는 엔진을 `edgePeekMode: 'docked-only'`로 만듭니다: 자동 대기(ambient idle)는 도킹이 아닐 때 `edge_peek`을 후보에서 빼고, 도킹이면 약 55% 가중치(연속 중복 없음)로 고릅니다. 도킹이 풀리면 재생 중인 자동 `edge_peek`을 즉시 정리합니다. 메뉴의 수동 포즈 선택은 위치와 무관하게 재생됩니다. TUI는 `edgePeekMode` 기본값 `'always'`로 동작이 바뀌지 않습니다.

### 3.2.2 그림자

오버레이 전용 그림자는 `overlay-config.json`의 `shadow`(`off`·`soft`·`medium`(기본)·`strong`), `--shadow` 옵션, 우클릭·트레이 메뉴의 `그림자` 1단계 라디오로 바꿉니다(TUI에는 없음). `SHADOW_PRESETS`는 순수 Cairo로 구현됩니다: `make_sprite_shadow`는 스프라이트 알파를 축소·블러·확대한 실루엣에 네이비-블랙을 입혀 `Overlay.image` LRU 캐시(`MAX_CACHE` 유지)에 프레임당 한 번만 저장하고 `edge_peek` 오른쪽 경계 클리핑을 스프라이트와 맞춥니다. 말풍선·장난감 배지는 `draw_rounded_shadow`로 HUD 캐시에 구워지고(`hud_key`에 `shadow` 포함), 링 배지는 `draw_circle_shadow`, 상세 카드는 `draw_rounded_shadow`를 씁니다. 링 창은 `RING_SHADOW_PAD=10`을 반영해 배지 단독 `92×92`, 카드 펼침 폭 `252`이며 입력 영역은 그림자 여백을 제외한 배지·카드 본체만 등록합니다.

### 3.3 배지·상세 카드와 HiDPI

링은 64px 지름의 둥근 배지와 둥근 끝의 진행 호, 12시 방향 강조점을 그립니다. 클릭하면 상세 카드가 열리고 다시 클릭하면 닫힙니다. CTX 카드에는 모델, 사용량/한도, 진행 막대, 가능한 경우 캐시 적중률이 표시됩니다. Quota 카드는 모든 풀의 진행 막대와 초기화 카운트다운을 표시합니다. 데이터가 없으면 안내 문구를 표시합니다. 말풍선은 어두운 그라데이션과 5색 테두리를 사용하며 `love`는 하트, `thought`는 점 꼬리로 구분합니다.

`resolve_scale_factor`는 Cairo `RecordingSurface`가 `(1.0, 1.0)`을 반환할 때 `widget.get_native().get_surface().get_scale()`과 `widget.get_scale_factor()`로 배율을 확인합니다. HUD, 링·카드, 스프라이트는 물리 픽셀 크기의 오프스크린 `ImageSurface`에 그린 뒤 `set_device_scale`을 적용합니다. PangoCairo 텍스트는 `ANTIALIAS_GRAY`, `HINT_STYLE_SLIGHT`, `HINT_METRICS_ON`을 사용합니다.

### 3.4 마우스와 팝오버

| 대상 | 좌클릭 / 드래그 | 중클릭 | 휠 |
| :--- | :--- | :--- | :--- |
| 캐릭터 | 쓰다듬기 / 캐릭터 이동 | 간식 주기 | 캐릭터 크기 조절 |
| 말풍선 | 말풍선 터뜨리기 / 캐릭터 이동 | 말풍선 표시 전환 | — |
| CTX 링 | 상세 카드 전환 / 링 이동 | 백분율·토큰 표시 전환 | — |
| Quota 링 | 상세 카드 전환 / 링 이동 | 할당량 새로고침 | 할당량 풀 순환 |

**링 드래그.** `RingWindow`는 캐릭터와 같이 증분 방식으로 이동합니다. `drag_update`의 `(dx, dy)`를 `current_margin`에 누적(`_apply_drag_delta`)하며, 처음 마진 + 총 이동량으로 계산하지 않습니다. layer-shell에서는 마진을 바꾸면 서피스가 커서 아래에서 움직여 이후 `(dx, dy)`가 0 근처로 되돌아가므로, 총 이동량 방식은 제자리로 튀는 진동을 일으켰습니다. 입력은 `Gdk.FrameClock` 틱(`add_tick_callback`)으로 프레임당 한 번만 적용하고, `drag_end`·`drag_cancel`은 대기 중인 이동을 반영한 뒤 `set_config`를 보냅니다. `RingWindow.sync`는 보이는 데이터(`draw_key`: 카드 열림·앵커·CTX/Quota 값과 라벨)가 바뀌었거나 크기 레이아웃이 바뀐 경우에만 `queue_draw()`를 호출하므로, 동일 스냅샷에서 42ms마다 다시 그리지 않습니다.

**우클릭 메뉴.** 캐릭터나 링의 우클릭은 공통 설정 메뉴(`PopoverHost.open_popover`)를 엽니다. `skin` 하위 메뉴는 자동·기본·발견된 의상을 선택하고, `widgets` 아래 `ctx`와 `quota`는 각각 `always`·`click`·`hidden` 세 가지 라디오 항목을 제공합니다. 대상 창을 `KeyboardMode.ON_DEMAND`로 전환한 뒤 `popup()`을 호출하고, `closed`에서 `KeyboardMode.NONE`으로 복원합니다. COSMIC 대응은 다음과 같습니다.

- `Gtk.PopoverMenu.new_from_model_full(menu, Gtk.PopoverMenuFlags.NESTED)`로 하위 메뉴가 호버로 열립니다.
- `Gtk.Popover` 기본값 `autohide=True`는 `xdg_popup.grab`을 보내는데, 키보드 모드가 `NONE`인 layer-shell 창에서는 COSMIC이 즉시 `popup_done()`으로 거부해 메뉴가 매핑 전에 닫혔습니다(GTK 4.24.2, gtk4-layer-shell 1.3.0, `WAYLAND_DEBUG=1`로 확인). `_disable_popover_autohide`가 루트와 모든 하위 `Gtk.Popover`에 재귀적으로 `set_autohide(False)`를 적용합니다(`Gtk.Widget`이 아닌 객체는 순회하지 않음).
- autohide가 꺼졌으므로 닫기를 직접 처리합니다: 항목 선택은 `popdown()` 후 명령 전송, `Escape` 키는 `popdown()`, 창이 활성화된 적이 있다가(`is-active` `True → False`) 비활성화되면 `popdown()`합니다. 한 번도 활성화되지 않은 상태의 `False`는 무시해 COSMIC이 포커스를 주기 전에 닫히는 일을 막습니다.
- 세 창 중 하나에서 메뉴를 열면 다른 창의 메뉴는 닫혀 한 번에 하나만 보입니다. 메뉴가 열린 상태에서 클릭·드래그·중클릭하면 메뉴를 닫고, 좌클릭이 메뉴를 닫기만 한 경우에는 쓰다듬기·말풍선·장난감·카드 전환을 억제합니다.

### 3.5 시스템 트레이

[`overlay/tray.py`](../overlay/tray.py)는 GTK3 없이 Gio.DBus로 `org.kde.StatusNotifierItem`(`/StatusNotifierItem`)과 `com.canonical.dbusmenu`(`/MenuBar`)를 제공합니다. `logoPath`에서 24×24·48×48 이미지를 읽어 네트워크 바이트 순서 ARGB32 `IconPixmap`으로 변환합니다. `StatusNotifierWatcher`를 감시해 패널이 다시 나타나면 재등록하며, 세션 D-Bus를 사용할 수 없으면 트레이 없이 계속 실행합니다.

트레이 클릭은 전체 표시를 전환하고 트레이의 컨텍스트 메뉴는 설정을 제공합니다. 표시와 메뉴 사용 가능 여부는 패널의 StatusNotifierItem 지원에 달려 있습니다. 오버레이 우클릭은 계층형 `build_menu_spec`을 사용하고, 트레이는 `build_tray_menu_spec`으로 평탄화한 메뉴를 사용합니다. COSMIC `cosmic-applet-status-area`(`status_menu.rs`)는 우클릭을 패널 안에서 처리하며 클릭으로 펼치는 아코디언(`expanded: Option<i32>`)만 지원해 2단계 이상 하위 메뉴를 펼치지 못합니다. 그래서 트레이 메뉴는 하위 메뉴 깊이를 1 이하로 제한하고, `poses` 아래의 `poseGroup.work`·`reaction`·`vibe`를 최상위 1단계 하위 메뉴로 올리며 `pose.auto`를 그 앞에 둡니다. `widgets`에는 캐릭터·말풍선 체크 항목만 남기고 `ctx`·`quota` 3지선다를 각각 최상위 1단계 하위 메뉴로 올립니다. `skin`도 1단계 하위 메뉴로 유지하며 명령 페이로드와 라벨은 동일합니다.

COSMIC은 `IconName`이 빈 문자열일 때만 `IconPixmap`을 사용합니다. 따라서 `tray.py`는 픽스맵이 있으면 `IconName`과 `ToolTip`의 아이콘 이름을 `''`로, 없을 때만 `applications-other`로 응답합니다.

---

## 4. Node ↔ Python NDJSON IPC 프로토콜

두 프로세스는 표준 입출력 파이프 위에서 줄바꿈 구분 JSON(NDJSON)을 교환합니다.

### 4.1 Node → Python (`snapshot`)

[`src/overlay-bridge.mjs`](../src/overlay-bridge.mjs)는 `42ms` 주기로 `engine.tick()`을 호출해 직렬화 문자열이 이전과 다를 때만(`line !== last`) `snapshot` 한 줄을 전송합니다.

- 포함 필드: `framePath`, `pose`, `poseLabel`, `poseLayout`, `isAgentWorking`, `antigravityRunning`, `visibilityOverride`, `characterVisible`, `backgroundTasksActive`, `activeWorkCategory`, `bubble`, `context`, `quota`, `toy`, `modelName`, `tool`, `config`, `overlayConfig`, 번역된 메뉴 문자열 `labels`, 포즈 목록 `actions`, 트레이 아이콘 경로 `logoPath`.
- Python 측은 표준입력 FD를 non-blocking으로 열고 `GLib.IOChannel` + `GLib.io_add_watch`로 이벤트 루프를 막지 않고 읽습니다. 여러 스냅샷이 한 번에 들어오면 위치 확인 응답을 관찰한 후 마지막 스냅샷을 그립니다. `stdin` EOF 시 트레이를 정리하고 루프를 종료합니다.

### 4.2 Python → Node (`command`)

[`handleCommand`](../src/overlay-bridge.mjs)가 처리하는 인바운드 명령은 다음과 같습니다.

| `type` | 페이로드 예시 | 동작 |
| :--- | :--- | :--- |
| `action` | `{"type":"action","name":"pet"}` | 허용된 액션을 실행하고 스냅샷 전송 |
| `grab_start` / `grab_end` | `{"type":"grab_start"}` | 캐릭터 잡기 시작 / 종료 |
| `set_edge_docked` | `{"type":"set_edge_docked","docked":true}` | 대사 창이 데스크탑 오른쪽 끝에 밀착했는지 알려 자동 `edge_peek` 스케줄에 반영 |
| `set_visibility` | `{"type":"set_visibility","mode":"toggle"}` | `toggle`, `show`, `hide`로 전체 표시 제어 |
| `select_pose` | `{"type":"select_pose","poseId":null}` | 포즈 선택; `null`은 자동 |
| `set_skin` | `{"type":"set_skin","skinId":"pajamas"}` | 자동·기본·발견된 의상 선택 및 저장 |
| `set_language` | `{"type":"set_language","language":"ko"}` | 언어 선택 (`ko`, `en`, `ja`, `zh`, `zh-TW`) |
| `set_quota_pool` | `{"type":"set_quota_pool","poolId":null}` | 할당량 풀 선택; `null`은 자동 |
| `cycle_quota_pool` | `{"type":"cycle_quota_pool","delta":-1}` | 할당량 풀 역방향 순환; 그 외 값은 정방향 |
| `set_toy` | `{"type":"set_toy","kind":"feather"}` | `feather`, `yarn`, `null` 중 장난감 선택 |
| `pop_bubble` | `{"type":"pop_bubble"}` | 현재 말풍선 터뜨리기 |
| `reset_positions` | `{"type":"reset_positions"}` | 캐릭터 여백과 두 링 위치 초기화 후 저장 |
| `set_always_show` | `{"type":"set_always_show","enabled":true}` | 상시 표시 설정 및 저장 |
| `set_config` | `{"type":"set_config","patch":{"marginX":54,"marginY":64}}` | 패치 검증 후 `overlay-config.json` 원자적 저장(미지 필드 보존) |
| `quit` | `{"type":"quit"}` | 브리지 중지, 엔진 상태 flush/dispose 후 종료 |
| `ping` | `{"type":"ping"}` | 스냅샷을 생성하되 직전과 같으면 중복 전송하지 않음 |

---

## 5. 원격 제어 시그널 프로토콜 (`--toggle`, `--show`, `--hide`, `--quit`)

전역 단축키나 다른 터미널에서 실행 중인 오버레이를 제어할 때는 [`bin/gemini-chan-overlay.mjs`](../bin/gemini-chan-overlay.mjs)가 `overlay.pid`를 읽어 POSIX 시그널을 보냅니다.

| CLI 플래그 | 전송 시그널 | 보조 파일 (`~/.antigravity-gemini-chan/`) | 런처 수신 처리 |
| :--- | :--- | :--- | :--- |
| `--toggle` | `SIGUSR1` | 없음 | `bridge.setVisibility('toggle')` |
| `--show` | `SIGUSR2` | `overlay-signal.json` (`{"mode":"show"}`) | 파일 소비 후 `'show'` 적용 |
| `--hide` | `SIGUSR2` | `overlay-signal.json` (`{"mode":"hide"}`) | 파일 소비 후 `'hide'` 적용 |
| `--quit` | `SIGTERM` | 종료 후 `overlay.pid` 제거 | `shutdown()`으로 Python 자식 종료 및 정리 |

`overlay-signal.json`을 함께 쓰면서도 원시 `kill -USR1 <pid>`(토글)와 `kill -USR2 <pid>`(파일 없을 때 기본 `'show'`) 역시 단독으로 동작하도록 설계했습니다. 따라서 COSMIC 데스크톱 단축키 등에 `gemini-chan-overlay --toggle`을 바로 연결할 수 있습니다.

---

## 6. 컴포지터 호환성 · 의존성 · 트러블슈팅

| 환경 | 지원 여부 | 비고 |
| :--- | :---: | :--- |
| **COSMIC / Sway / Hyprland / Niri 등 `wlr-layer-shell` 컴포지터** | 대상 | `Layer.TOP`과 `set_input_region` 사용; 실제 표시와 클릭 통과는 환경별 확인 필요 |
| **GNOME Wayland (Mutter)** | 미지원 | `zwlr_layer_shell_v1` 프로토콜 미구현으로 프리플라이트 프로브 단계에서 실패 |
| **X11 / `WAYLAND_DISPLAY` 미설정** | 미지원 | 프리플라이트 검사에서 즉시 오류 반환 (`--help` 및 원격 시그널만 예외) |

- **필수 시스템 패키지**: `gtk4`, `gtk4-layer-shell`, `python3-gobject`, `python3-cairo`
- **헤드리스/자동 회귀 검증**: [`tests/overlay-headless.py`](../tests/overlay-headless.py)의 37개 테스트는 렌더링·HiDPI, 대사 창·링 창 기준 클램핑과 경계 드래그 되돌림·도킹 판정·`set_edge_docked` 중복 방지, 도킹 `edge_peek` 정렬, 그림자 프리셋 픽셀 알파, 링 증분 드래그·프레임 클럭 병합·재그리기 중복 제거, 팝오버 생명주기(`NESTED`, autohide 해제, Escape, `is-active`, 창 간 닫기, 탭 억제), 평탄화된 트레이 메뉴와 `IconName`, 상세 카드·입력 영역 및 마우스 조작을 검증합니다(재귀 autohide 테스트는 GTK 디스플레이가 없으면 건너뜁니다). 실제 컴포지터와 COSMIC 패널에서의 동작은 별도 확인이 필요합니다.
- **자주 겪는 문제**:
  - `GTK4 layer shell unavailable`: `WAYLAND_DISPLAY` 설정 여부, 컴포지터의 `zwlr_layer_shell_v1` 지원 여부, `libgtk4-layer-shell.so.0` 설치 경로를 확인하세요.
  - `Overlay already running`: 이전 비정상 종료로 PID가 살아있는지 `ps -p $(cat ~/.antigravity-gemini-chan/overlay.pid)`로 확인하고 `gemini-chan-overlay --quit`으로 정상 종료하세요.
