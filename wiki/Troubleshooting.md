# Troubleshooting

## 공통

**캐릭터가 안 보이고 `Antigravity 대기 중`만 나와요.**
Antigravity가 실행 중이 아니면 기본으로 숨깁니다. TUI에서는 `h`, 오버레이에서는 `gemini-chan-overlay --show`로 꺼내거나 `--always-show`로 시작하세요.

**애니메이션이 두 장면만 반복돼요.**
24fps 프레임을 아직 추출하지 않아 정적 PNG로 대신 표시하는 상태입니다. `ffmpeg`를 설치하고 `npm run extract-frames`를 실행하세요([Installation](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Installation)).

**작업 포즈가 도구 종류와 상관없이 똑같아요 / `CTX`·`Quota`가 비어 있어요.**
사용자 훅과 `statusLine` 브리지가 연결되지 않은 상태입니다. [Agent Integration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Agent-Integration)을 따라 설정하세요. 저장소 위치나 Node 버전을 바꿨다면 `--install-hook`을 다시 실행하세요.

## TUI

**그림 대신 글자가 깨져 보이거나 아무것도 안 보여요.**
터미널이 Kitty Graphics 프로토콜을 지원하지 않는데 `kitty` 렌더러가 선택된 경우입니다. `Alt+A`로 `halfblock`으로 바꾸거나 `--renderer halfblock`으로 시작하세요. 선택은 저장됩니다.

**창 크기를 바꾼 뒤 캐릭터가 사라졌어요.**
일부 터미널·멀티플렉서는 크기 변경 중 이미지 슬롯을 비웁니다. TUI가 감지해 이미지를 다시 올리지만, 계속 보이지 않으면 TUI를 다시 시작하거나 `halfblock` 렌더러를 쓰세요.

**마우스로 텍스트를 선택할 수 없어요.**
마우스 입력이 켜져 있으면 TUI가 드래그를 받습니다. 드래그한 텍스트는 자동으로 클립보드에 복사됩니다. 터미널 기본 선택을 쓰려면 `Shift`+드래그하거나 `x`로 마우스 입력을 끄세요.

## Wayland 오버레이

**`WAYLAND_DISPLAY is not set; a Wayland session is required`**
X11 세션이거나 Wayland 환경변수가 전달되지 않은 상태입니다. Wayland 세션의 터미널에서 실행하세요.

**`GTK4 layer shell unavailable. ...`**
필요한 패키지가 없거나 컴포지터가 layer-shell을 지원하지 않습니다(예: GNOME). 다음 명령이 오류 없이 끝나는지 확인하세요.

```bash
python3 -c "from ctypes import CDLL; CDLL('libgtk4-layer-shell.so.0'); import gi; gi.require_version('Gtk','4.0'); gi.require_version('Gtk4LayerShell','1.0'); gi.require_foreign('cairo'); from gi.repository import Gtk, Gtk4LayerShell; Gtk.init(); print(Gtk4LayerShell.is_supported())"
```

`True`가 나오면 정상입니다. 모듈을 못 찾는다는 오류는 패키지 문제, `False`는 컴포지터 문제입니다.

**`Overlay already running`**
이미 실행 중인 오버레이가 있습니다. `gemini-chan-overlay --quit`으로 끄세요. 비정상 종료 뒤라면 `ps -p $(cat ~/.antigravity-gemini-chan/overlay.pid)`로 프로세스가 살아 있는지 확인하세요.

**트레이 아이콘이 안 보여요.**
패널이 StatusNotifierItem을 지원해야 합니다. 트레이가 없어도 오버레이는 계속 동작하며, 우클릭 메뉴와 원격 제어 명령을 쓸 수 있습니다.

**오버레이 그림이 깨지거나 느려요.**
기본 GTK 렌더러는 `cairo`입니다. `GSK_RENDERER=gl` 등으로 바꿔 보고 차이를 확인하세요.

## 문제 보고

해결되지 않으면 [Issues](https://github.com/Lemnoideae/gemini-chan-tui/issues)에 터미널·컴포지터 종류와 오류 메시지를 남겨 주세요. 입력이나 말풍선 문제는 `GEMINI_CHAN_DEBUG_INPUT=1` 또는 `GEMINI_CHAN_DEBUG_BUBBLE=1`로 로그를 남기면 도움이 됩니다([Configuration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Configuration)).
