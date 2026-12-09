# Wayland Overlay

`gemini-chan-overlay`는 캐릭터와 말풍선, `CTX`·`Quota` 원형 링을 데스크톱 위에 띄웁니다. GTK4와 `gtk4-layer-shell`을 쓰므로 layer-shell을 지원하는 Wayland 컴포지터에서만 동작합니다. 필요한 패키지는 [Installation](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Installation)을 보세요.

| 환경 | 지원 |
| :--- | :--- |
| COSMIC, Sway, Hyprland, Niri 등 `wlr-layer-shell` 컴포지터 | 대상 (실제 동작은 환경별 확인 필요) |
| GNOME Wayland (Mutter) | 미지원 (layer-shell 프로토콜 없음) |
| X11, `WAYLAND_DISPLAY` 미설정 | 미지원 (시작 시 오류) |

## 실행과 원격 제어

```bash
gemini-chan-overlay --always-show --size 220

# 다른 터미널이나 전역 단축키에서
gemini-chan-overlay --toggle   # 표시 전환
gemini-chan-overlay --show     # 표시
gemini-chan-overlay --hide     # 숨김
gemini-chan-overlay --quit     # 종료
```

한 번에 하나만 실행됩니다. 원격 제어 명령은 실행 중인 오버레이에 시그널을 보내고 바로 끝납니다.

## 옵션

| 옵션 | 값 | 기본값 |
| :--- | :--- | :--- |
| `--size <px>` | `120`–`480` 정수 | `220` |
| `--anchor <corner>` | `bottom-right`, `bottom-left`, `top-right`, `top-left` | `bottom-right` |
| `--margin-x <px>` / `--margin-y <px>` | 기준 모서리에서의 거리, 음수 허용 | `24` / `24` |
| `--layer <top\|overlay>` | Wayland 레이어 | `top` |
| `--shadow <off\|soft\|medium\|strong>` | 그림자 세기 | `medium` |
| `--no-bubble`, `--no-ctx`, `--no-quota` | 말풍선·CTX 링·Quota 링 숨김 (`--no-ctx`/`--no-quota`는 해당 링 `hidden`) | 모두 표시 |
| `--ctx-ring <always\|click\|hidden>`, `--quota-ring <always\|click\|hidden>` | 각 링 표시 방식 | `always` |
| `--always-show` | Antigravity가 없어도 표시 | 꺼짐 |
| `--lang <ko\|en\|ja\|zh\|zh-TW>`, `--name <name>` | 언어, 플레이어 이름 | TUI와 공유 |
| `--skin <auto\|default\|id>` | 이번 세션의 의상 선택 | TUI와 공유 |
| `--toggle`, `--show`, `--hide`, `--quit` | 실행 중인 오버레이 제어 | - |
| `-h`, `--help` | 도움말 출력 | - |

음수 마진은 말풍선 바깥의 투명 여백만큼 허용되어, 말풍선을 화면 가장자리에 딱 붙일 수 있습니다. 화면 밖으로 나가는 위치는 자동으로 안쪽으로 당겨집니다. 메뉴에서 바꾼 설정은 `overlay-config.json`에 저장됩니다. CLI 옵션은 이번 세션에만 적용되며, 같은 링 옵션이 반복되면 마지막 옵션이 우선합니다.

## 마우스

| 대상 | 좌클릭 / 드래그 | 중클릭 | 휠 |
| :--- | :--- | :--- | :--- |
| 캐릭터 | 쓰다듬기 / 캐릭터 이동 | 간식 주기 | 캐릭터 크기 조절 |
| 말풍선 | 말풍선 터뜨리기 / 캐릭터 이동 | 말풍선 표시 전환 | - |
| `CTX` 링 | 상세 카드 열기·닫기 / 링 이동 | 백분율·토큰 표시 전환 | - |
| `Quota` 링 | 상세 카드 열기·닫기 / 링 이동 | `Quota` 새로고침 | `Quota` 풀 순환 |

- `click`으로 설정한 링은 캐릭터를 좌클릭하면 쓰다듬기와 함께 나타나거나 숨습니다. `always` 링은 항상 보이고 `hidden` 링은 보이지 않습니다. 캐릭터를 숨기면 클릭 표시 상태는 초기화됩니다.
- 투명한 영역은 클릭이 아래 창으로 통과합니다.
- 링은 처음에 캐릭터 옆에 붙어 따라다니다가, 한 번 드래그하면 그 위치에 따로 고정됩니다. 메뉴의 `위치 초기화`로 되돌립니다.
- `CTX` 카드는 모델, 사용량/한도, 캐시 적중률을 보여 주고, `Quota` 카드는 모든 풀의 잔량과 초기화까지 남은 시간을 보여 줍니다.

## 우클릭 메뉴와 트레이

캐릭터나 링을 우클릭하면 설정 메뉴가 열립니다. 주요 항목은 동작(쓰다듬기·찌르기·간식), 포즈(자동 / 작업·반응·일상), 장난감, 할당량 풀, 위젯 표시, 크기, 기준 모서리, 레이어, 그림자, 언어, 항상 표시, 위치 초기화, 종료입니다.

시스템 트레이 아이콘을 클릭하면 표시를 전환하고, 트레이 메뉴에서도 같은 설정을 바꿀 수 있습니다. 트레이는 StatusNotifierItem을 지원하는 패널에서만 보입니다. COSMIC 패널은 하위 메뉴를 한 단계까지만 펼치므로 트레이 메뉴는 평탄화되어 있습니다.

## `edge_peek` (빼꼼 인사)

말풍선이 데스크톱 오른쪽 끝에 붙어 있을 때만 대기 중 자동 포즈로 `edge_peek`이 나옵니다. 메뉴에서 직접 고르면 위치와 상관없이 재생됩니다.

## 전역 단축키

`gemini-chan-overlay --toggle`을 데스크톱 환경의 사용자 지정 단축키(예: COSMIC 설정의 키보드 단축키)에 등록하면 키 하나로 표시를 전환할 수 있습니다. 명령이 PATH에 있어야 합니다([Installation](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Installation)).

## 렌더링 백엔드

오버레이는 GTK 렌더러를 기본으로 `cairo`로 지정해 실행합니다(`GSK_RENDERER=cairo`). 다른 렌더러를 시험하려면 환경변수로 덮어쓰세요.

```bash
GSK_RENDERER=gl gemini-chan-overlay
```

내부 구조(Node ↔ Python IPC, 시그널 프로토콜)는 [`docs/261209-1717-wayland_overlay_integration.md`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261209-1717-wayland_overlay_integration.md)를 보세요.
