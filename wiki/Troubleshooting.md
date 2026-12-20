# Troubleshooting

## 공통

**캐릭터가 안 보이고 `Antigravity 대기 중`만 나와요.**
Antigravity가 실행 중이 아니면 기본으로 숨깁니다. TUI에서는 `h`, 오버레이에서는 `gemini-chan-overlay --show`로 꺼내거나 `--always-show`로 시작하세요.

**애니메이션이 두 장면만 반복돼요.**
24fps 프레임을 아직 추출하지 않아 정적 PNG로 대신 표시하는 상태입니다. `ffmpeg`를 설치하고 `gemini-chan extract-frames`를 실행하세요([Installation](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Installation)).

**작업 포즈가 도구 종류와 상관없이 똑같아요 / `CTX`·`Quota`가 비어 있어요.**
사용자 훅과 `statusLine` 브리지가 연결되지 않은 상태입니다. [Agent Integration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Agent-Integration)을 따라 설정하세요. 바이너리를 다른 곳으로 옮겼다면 `gemini-chan install-hook`을 다시 실행하세요.

**듀엣 영상이 나오지 않아요.**
듀엣은 추출된 `_duets/` 프레임이 있어야 재생됩니다. `gemini-chan extract-frames` 또는 `gemini-chan extract-frames --character duets`를 실행하세요. 직전 듀엣에서 15초가 지나지 않았거나 에러·들어 올리기·쓰다듬기 중이면 시작하지 않거나 바로 멈춥니다.

**`auto` 모드인데 Claude-chan으로 바뀌지 않아요.**
자동 전환은 원본 플러그인 `v2.0.0` 훅의 `modelSlug` 또는 대화 기록의 모델 이름을 참고합니다. 원본 플러그인 버전과 현재 `characterMode`(TUI의 `c` 키나 오버레이 `캐릭터` 메뉴)를 확인하세요.

## TUI

**그림 대신 글자가 깨져 보이거나 아무것도 안 보여요.**
터미널이 Kitty Graphics 프로토콜을 지원하지 않는데 `kitty` 렌더러가 선택된 경우입니다. `Alt+A`로 `halfblock`으로 바꾸거나 `--renderer halfblock`으로 시작하세요. 선택은 저장됩니다.

**창 크기를 바꾼 뒤 캐릭터가 사라졌어요.**
일부 터미널·멀티플렉서는 크기 변경 중 이미지 슬롯을 비웁니다. TUI가 감지해 이미지를 다시 올리지만 계속 보이지 않으면 TUI를 다시 시작하거나 `halfblock` 렌더러를 쓰세요.

**마우스로 텍스트를 선택할 수 없어요.**
마우스 입력이 켜져 있으면 TUI가 드래그를 받습니다. 드래그한 텍스트는 자동으로 클립보드에 복사됩니다. 터미널 기본 선택을 쓰려면 `Shift`+드래그하거나 `x`로 마우스 입력을 끄세요.

## Wayland 오버레이

**`WAYLAND_DISPLAY is not set; a Wayland session is required`**
X11 세션이거나 Wayland 환경변수가 전달되지 않은 상태입니다. Wayland 세션의 터미널에서 실행하세요.

**`Wayland layer shell unavailable: ...`**
컴포지터가 `wlr-layer-shell`을 지원하지 않거나(예: GNOME) Wayland 소켓에 연결할 수 없는 상태입니다. 오류 메시지 뒷부분에 원인이 나옵니다.

**오버레이가 글꼴 오류로 시작하지 않아요.**
`fontconfig`가 필요합니다. `fc-match sans-serif`가 글꼴 이름을 출력하는지 확인하세요.

**`Overlay already running`**
이미 실행 중인 오버레이가 있습니다. `gemini-chan-overlay --quit`으로 끄세요. 비정상 종료 뒤라면 `ps -p $(cat ~/.antigravity-gemini-chan/overlay.pid)`로 프로세스가 살아 있는지 확인하세요.

**트레이 아이콘이 안 보여요.**
패널이 StatusNotifierItem을 지원해야 합니다. 트레이가 없어도 오버레이는 계속 동작하며 우클릭 메뉴와 원격 제어 명령을 쓸 수 있습니다.

**우클릭 메뉴가 바깥을 눌러도 닫히지 않아요.**
`--menu-mode focus-grab` 또는 `--menu-mode catcher`로 바꿔 시작해 보세요.

**업데이트 뒤에 `고화질` 추출이 다시 시작돼요.**
Claude-chan과 듀엣 클립이 추가되면서 전체 고화질 세트에 새 항목이 생겼기 때문입니다. 이미 추출된 클립은 건너뛰고 새로 필요한 항목만 증분 추출합니다.

## 문제 보고

해결되지 않으면 [Issues](https://github.com/Lemnoideae/gemini-chan-tui/issues)에 터미널·컴포지터 종류와 오류 메시지를 남겨 주세요. 입력이나 말풍선 문제는 `GEMINI_CHAN_DEBUG_INPUT=1` 또는 `GEMINI_CHAN_DEBUG_BUBBLE=1`로 로그를 남기면 도움이 됩니다([Configuration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Configuration)).
