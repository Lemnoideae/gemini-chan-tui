# Gemini-chan Wayland 오버레이 연결 및 동작 구조

Last updated: 2026-12-09 17:17 +0900

이 문서는 [`bin/gemini-chan-overlay.mjs`](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs), [`src/overlay-bridge.mjs`](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/overlay-bridge.mjs), [`overlay/wayland_overlay.py`](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py)가 어떻게 **Node.js 상태 엔진 ↔ GTK4 + `gtk4-layer-shell` ↔ Wayland 컴포지터** 사이를 연결해 워크스페이스 전환 유지, 투명 클릭 통과, 드래그 이동, 원격 단축키 제어를 구현하는지 설명합니다.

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

진입점 [`bin/gemini-chan-overlay.mjs`](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs)는 실제 창을 띄우기 전에 환경 검증과 단일 인스턴스 잠금을 수행합니다.

1. **환경 점검 (`WAYLAND_DISPLAY` & 바인딩 프로브)**
   - [`main`](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L84-L86)은 `process.env.WAYLAND_DISPLAY` 존재 여부를 먼저 검사하고, 곧바로 `python3 -c` 프로브를 실행해 `libgtk4-layer-shell.so.0` 로드·`Gtk.init()`·`Gtk4LayerShell.is_supported()`를 확인합니다. 컴포지터가 `wlr-layer-shell`을 지원하지 않거나 시스템 패키지가 없으면 실행 전에 명확한 오류를 출력하고 종료합니다.
2. **원자적 PID 잠금 (`overlay.pid`)**
   - 실행 중인 인스턴스가 있으면 `isPidAlive(pid)`로 중복 기동을 거부하고, 죽은 stale PID는 정리합니다([L10-L19](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L10-L19), [L87-L88](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L87-L88)).
   - 새 PID는 임시 파일(`flag: 'wx'`, 권한 `0o600`)을 `linkSync`로 `overlay.pid`에 연결해 경쟁 조건을 피합니다([L89-L96](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L89-L96)).
   - PID 파일에는 Python 자식이 아니라 Node 런처의 `process.pid`가 기록되므로, Python 초기화 직전·직후 어느 시점에 시그널이 와도 런처가 안전하게 중계하고 종료 시 `removeOwnedPid`로 파일을 정리합니다([L102-L123](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L102-L123)).

---

## 3. GTK4 + `Gtk4LayerShell` Wayland 서피스 연결

실제 Wayland 프로토콜 바인딩은 [`overlay/wayland_overlay.py`](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py)가 담당합니다.

### 3.1 `libgtk4-layer-shell.so.0` 선행 로드 규칙

[`wayland_overlay.py`](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L2-L9)는 파일 최상단에서 반드시 `from ctypes import CDLL; CDLL('libgtk4-layer-shell.so.0')`를 먼저 실행한 뒤 `import gi`와 `gi.require_version('Gtk', '4.0')`, `gi.require_version('Gtk4LayerShell', '1.0')`를 호출합니다.
`gtk4-layer-shell`은 `libwayland-client` 심볼을 인터포즈(symbol interposition)해 일반 XDG toplevel 대신 `zwlr_layer_surface_v1`을 바인딩하는 방식이므로, GTK/GI 초기화보다 늦게 로드되면 `Gtk4LayerShell.is_supported()`가 `False`를 반환하거나 레이어 셸 서피스 연결에 실패합니다.

### 3.2 워크스페이스 유지·포커스 비탈취 서피스 설정

`Overlay.__init__`([L61-L75](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L61-L75))과 `apply_config`([L109-L133](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L109-L133))는 아래 속성을 `Gtk.Window`에 적용합니다.

| 설정 | 호출 API | 역할 | 코드 위치 |
| :--- | :--- | :--- | :--- |
| 레이어 셸 초기화 | `Gtk4LayerShell.init_for_window(self.window)` | 일반 창 대신 Wayland layer surface로 등록 | [L64](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L64) |
| 네임스페이스 | `set_namespace(win, 'gemini-chan-overlay')` | 컴포지터 규칙/식별용 네임스페이스 부여 | [L65](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L65) |
| 키보드 포커스 차단 | `set_keyboard_mode(win, KeyboardMode.NONE)` | 터미널/에디터 작업 중 포커스를 빼앗지 않음 | [L66](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L66) |
| 배타 영역 해제 | `set_exclusive_zone(win, 0)` | 다른 창 타일링 영역을 밀어내지 않음 | [L67](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L67) |
| 워크스페이스 고정 레이어 | `set_layer(win, Layer.TOP \| Layer.OVERLAY)` | 워크스페이스 전환 시에도 화면 위에 유지 | [L116](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L116) |
| 코너 앵커 및 여백 | `set_anchor` + `set_margin` | 4개 모서리 기준 오프셋 배치 및 드래그 이동 | [L117-L133](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L117-L133) |

### 3.3 단일 투명 캔버스와 정밀 클릭 통과 (`cairo.Region`)

1. **투명 배경 CSS**: `window, drawingarea { background: transparent; box-shadow: none; }`를 디스플레이 CSS 프로바이더로 적용합니다([L68-L73](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L68-L73)).
2. **단일 Cairo/Pango 드로잉**: `Overlay.draw`([L186-L254](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L186-L254))가 말풍선(`bubble`), 캐릭터 스프라이트(`sprite`, 96프레임 `OrderedDict` LRU 캐시 + `edge_peek` 우측 클리핑), `CTX` 링(`ctx_ring`), `Quota` 링(`quota_ring`)을 순서대로 그리며 실제로 그려진 컴포넌트의 사각형만 `self.boxes`에 기록합니다.
3. **입력 마스크 갱신**: 창이 `realize`된 뒤([L105-L107](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L105-L107)) 또는 매 `draw` 이후 `GLib.idle_add(self.update_region)`이 실행되어([L173-L184](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L173-L184), [L233](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L233)) `self.window.get_surface()`의 `set_input_region(region)`을 갱신합니다. 기록된 `self.boxes` 바깥 투명 영역은 Wayland 입력 리전에 포함되지 않으므로 클릭이 아래 창으로 그대로 통과합니다.

### 3.4 대기 숨김(Unmap) 및 드래그 충돌 방지

- **완전 언맵**: `snapshot['characterVisible']`이 `False`가 되면 `self.window.set_visible(False)`로 Wayland 서피스를 내려 보이지도·클릭되지도 않게 하고, 다시 `True`가 되면 `apply_config()` 후 `set_visible(True)`와 `region_key = None` 초기화를 수행합니다([L148-L155](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L148-L155)).
- **24fps 스냅샷 중 드래그 보호**: `apply_config()`는 `(layer, anchor, size)`가 바뀔 때만 레이어·앵커·창 크기를 재설정(`layout_key`)하고, `not self.dragging`이면서 `(marginX, marginY, anchor)`가 실제로 변경됐을 때만 `set_margins()`를 호출합니다([L109-L127](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L109-L127)). 드래그 종료 시점(`drag_end`)에도 직전 스냅샷의 `margin_key`를 유지해 브리지가 새 `set_config`를 반영하기 전 도착하는 stale 스냅샷이 창 위치를 되돌리지 못하게 막습니다([L274-L280](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L274-L280)).

---

## 4. Node ↔ Python NDJSON IPC 프로토콜

두 프로세스는 표준 입출력 파이프 위에서 줄바꿈 구분 JSON(NDJSON)을 교환합니다.

### 4.1 Node → Python (`snapshot`)

[`src/overlay-bridge.mjs`](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/overlay-bridge.mjs#L43-L51)는 `42ms` 주기로 `engine.tick()`을 호출해 직렬화 문자열이 이전과 다를 때만(`line !== last`) `snapshot` 한 줄을 전송합니다.

- 포함 필드: `framePath`, `pose`, `poseLabel`, `poseLayout`, `isAgentWorking`, `antigravityRunning`, `visibilityOverride`, `characterVisible`, `backgroundTasksActive`, `activeWorkCategory`, `bubble`, `context`, `quota`, `toy`, `modelName`, `tool`, `config`, `overlayConfig`, 그리고 `snap.t('overlay.*')`로 번역된 우클릭 메뉴 문자열 `labels`.
- Python 측은 표준입력 FD를 non-blocking으로 열고 `GLib.IOChannel` + `GLib.io_add_watch`로 이벤트 루프 블로킹 없이 읽습니다([L89-L91](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L89-L91), [L135-L158](file:///home/lemn5584j/.local/share/gemini-chan-tui/overlay/wayland_overlay.py#L135-L158)). `stdin` EOF 시 루프를 종료합니다.

### 4.2 Python → Node (`command`)

[`handleCommand`](file:///home/lemn5584j/.local/share/gemini-chan-tui/src/overlay-bridge.mjs#L66-L79)가 처리하는 인바운드 명령은 다음과 같습니다.

| `type` | 페이로드 예시 | 동작 |
| :--- | :--- | :--- |
| `action` | `{"type":"action","name":"pet"}` | `engine.handleAction(name)` 실행 후 즉시 `emit()` |
| `set_visibility` | `{"type":"set_visibility","mode":"toggle\|show\|hide"}` | 현재 `characterVisible`과 비교해 필요 시 `toggle_visibility` 적용 |
| `set_config` | `{"type":"set_config","patch":{"marginX":54,"marginY":64}}` | `validateOverlayPatch` 검증 후 `overlay-config.json` 원자적 저장(미지 필드 보존) |
| `quit` | `{"type":"quit"}` | 브리지 중지, 엔진 상태 flush/dispose 후 프로세스 종료 |
| `ping` | `{"type":"ping"}` | 즉시 최신 스냅샷 재전송 |

---

## 5. 원격 제어 시그널 프로토콜 (`--toggle`, `--show`, `--hide`, `--quit`)

전역 단축키나 다른 터미널에서 실행 중인 오버레이를 제어할 때는 [`bin/gemini-chan-overlay.mjs`](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L71-L83)가 `overlay.pid`를 읽어 POSIX 시그널을 보냅니다.

| CLI 플래그 | 전송 시그널 | 보조 파일 (`~/.antigravity-gemini-chan/`) | 런처 수신 처리 |
| :--- | :--- | :--- | :--- |
| `--toggle` | `SIGUSR1` | 없음 | `bridge.setVisibility('toggle')` ([L115](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L115)) |
| `--show` | `SIGUSR2` | `overlay-signal.json` (`{"mode":"show"}`) | 파일 소비 후 `'show'` 적용 ([L116-L120](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L116-L120)) |
| `--hide` | `SIGUSR2` | `overlay-signal.json` (`{"mode":"hide"}`) | 파일 소비 후 `'hide'` 적용 ([L116-L120](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L116-L120)) |
| `--quit` | `SIGTERM` | 종료 후 `overlay.pid` 제거 | `shutdown()` → 자식 Python 종료 및 정리 ([L78-L81](file:///home/lemn5584j/.local/share/gemini-chan-tui/bin/gemini-chan-overlay.mjs#L78-L81)) |

`overlay-signal.json`을 함께 쓰면서도 원시 `kill -USR1 <pid>`(토글)와 `kill -USR2 <pid>`(파일 없을 때 기본 `'show'`) 역시 단독으로 동작하도록 설계했습니다. 따라서 COSMIC 데스크톱 단축키 등에 `gemini-chan-overlay --toggle`을 바로 연결할 수 있습니다.

---

## 6. 컴포지터 호환성 · 의존성 · 트러블슈팅

| 환경 | 지원 여부 | 비고 |
| :--- | :---: | :--- |
| **COSMIC / Sway / Hyprland / Niri 등 `wlr-layer-shell` 컴포지터** | 지원 | `Layer.TOP`으로 워크스페이스 전환 유지, `set_input_region` 클릭 통과 지원 |
| **GNOME Wayland (Mutter)** | 미지원 | `zwlr_layer_shell_v1` 프로토콜 미구현으로 프리플라이트 프로브 단계에서 실패 |
| **X11 / `WAYLAND_DISPLAY` 미설정** | 미지원 | 프리플라이트 검사에서 즉시 오류 반환 (`--help` 및 원격 시그널만 예외) |

- **필수 시스템 패키지**: `gtk4`, `gtk4-layer-shell`, `python3-gobject`, `python3-cairo`
- **헤드리스/자동 회귀 검증**: [`tests/overlay-headless.py`](file:///home/lemn5584j/.local/share/gemini-chan-tui/tests/overlay-headless.py)가 Cairo 바운딩 박스 기록(`sprite`, `bubble`, `ctx_ring`, `quota_ring`), `edge_peek` 25% 우측 클리핑, 드래그 중 stale 스냅샷 무시 회귀를 검증합니다.
- **자주 겪는 문제**:
  - `GTK4 layer shell unavailable`: `WAYLAND_DISPLAY` 설정 여부, 컴포지터의 `zwlr_layer_shell_v1` 지원 여부, `libgtk4-layer-shell.so.0` 설치 경로를 확인하세요.
  - `Overlay already running`: 이전 비정상 종료로 PID가 살아있는지 `ps -p $(cat ~/.antigravity-gemini-chan/overlay.pid)`로 확인하고 `gemini-chan-overlay --quit`으로 정상 종료하세요.
