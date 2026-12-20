# Wayland Overlay

`gemini-chan overlay`(`gemini-chan-overlay`)는 캐릭터, 말풍선, `CTX`·`Quota` 원형 링을 데스크톱 위에 띄웁니다. `smithay-client-toolkit`과 `wl_shm`으로 Wayland에 직접 그리며 `tiny-skia`, `cosmic-text`, `ksni`를 씁니다. 상태 엔진은 같은 프로세스 안에서 돕니다.

| 환경 | 지원 |
| :--- | :--- |
| COSMIC | 측정과 실행 확인을 한 환경 |
| Sway, Hyprland, Niri, KDE 등 `wlr-layer-shell` 컴포지터 | 대상 (환경별 확인 필요) |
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
| `--size <px>` | `120`–`480` | `220` |
| `--anchor <corner>` | `bottom-right`, `bottom-left`, `top-right`, `top-left` | `bottom-right` |
| `--margin-x <px>` / `--margin-y <px>` | 기준 모서리에서의 거리, 음수 허용 | `24` / `24` |
| `--layer <top\|overlay>` | Wayland 레이어 | `top` |
| `--shadow <off\|soft\|medium\|strong>` | 그림자 세기 | `medium` |
| `--quality <standard\|hq>` | 프레임 화질: `standard`(392×252), `hq`(560×360) | `standard` |
| `--no-bubble` / `--no-ctx` / `--no-quota` | 말풍선·CTX 링·Quota 링 숨김 | 모두 표시 |
| `--ctx-ring <always\|click\|hidden>` / `--quota-ring <always\|click\|hidden>` | 링 표시 방식 | `always` |
| `--always-show` | Antigravity가 없어도 표시 | 꺼짐 |
| `--lang <ko\|en\|ja\|zh\|zh-TW>` / `--name <name>` | 언어, 플레이어 이름 | TUI와 공유 |
| `--skin <auto\|default\|id>` | 이번 세션의 의상 | TUI와 공유 |
| `--character <auto\|gemini\|claude>` | 이번 세션의 캐릭터 | TUI와 공유 |
| `--api-provider <auto\|gemini\|claude>` | API 환산 금액의 대상 | TUI와 공유 |
| `--api-period <weekly\|5h>` | API 환산 금액의 주기 | TUI와 공유 |
| `--menu-mode <catcher\|focus-grab>` | 우클릭 메뉴를 닫는 방식 | `catcher` |
| `--toggle` / `--show` / `--hide` / `--quit` | 실행 중인 오버레이 제어 | - |
| `-h`, `--help` | 도움말 | - |

CLI 옵션은 이번 세션에만 적용됩니다. 메뉴에서 바꾼 설정은 `overlay-config.json`에 저장됩니다.

`--menu-mode catcher`는 화면 전체를 덮는 투명한 서피스로 바깥 클릭을 받아 메뉴를 닫습니다. `focus-grab`은 `xdg_popup` grab을 씁니다. 메뉴가 닫히지 않으면 다른 방식을 시험해 보세요.

## 마우스

| 대상 | 좌클릭 / 드래그 | 중클릭 | 휠 |
| :--- | :--- | :--- | :--- |
| 캐릭터 | 쓰다듬기 / 이동 | 간식 주기 | 크기 조절 |
| 말풍선 | 터뜨리기 / 캐릭터 이동 | 말풍선 표시 전환 | - |
| `CTX` 링 | 상세 카드 / 링 이동 | 백분율·토큰 표시 전환 | - |
| `Quota` 링 | 상세 카드 / 링 이동 | `Quota` 새로고침 | `Quota` 풀 순환 |

`click`으로 설정한 링은 캐릭터를 좌클릭하면 나타나거나 숨습니다. 투명한 영역의 클릭은 아래 창으로 통과합니다.

## 우클릭 메뉴와 트레이

캐릭터나 링을 우클릭하면 설정 메뉴가 열립니다. 시스템 트레이 아이콘을 클릭하면 표시를 전환하고 트레이 메뉴에서도 설정을 바꿀 수 있습니다. 트레이는 StatusNotifierItem을 지원하는 패널에서만 보입니다. 세션 버스가 없어도 오버레이는 동작합니다.

`화질` 메뉴에서 `표준 (392×252)`과 `고화질 (560×360)`을 고릅니다. `frames-hq/`가 아직 준비되지 않은 상태에서 `고화질`을 고르면 표준 화질 재생은 그대로 두고 뒤에서 프레임을 추출합니다. 그동안 메뉴 항목에는 진행률(`추출 중 12/68`)이 나타납니다. 추출이 끝나는 즉시 고화질로 바뀝니다. 도중에 `표준`으로 되돌리거나 오버레이를 끄면 추출은 취소됩니다. `ffmpeg`가 없는 등 추출에 실패하면 말풍선으로 알리고 표준 화질로 돌아갑니다. Claude-chan과 듀엣처럼 새 클립이 추가된 뒤에는 빠진 클립을 채울 때까지 고화질 추출이 다시 진행됩니다. 캐시 위치와 용량은 [Configuration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Configuration)을 보세요.

## 주간 한도 분할과 계열 색상

우클릭 메뉴와 트레이의 `주간 한도 분할` 항목에서 분할 방식을 고릅니다.

- `사용 요일`(기본): 선택한 요일 수만큼 주간 `Quota` 링을 나눕니다. 요일을 토글하면 자동으로 이 모드로 바뀌며 마지막 남은 요일은 해제할 수 없습니다.
- `칸 수 직접 지정`: 프리셋(`2`, `3`, `4`, `5`, `6`, `7`, `10`, `14`, `20`) 중 하나를 고르면 자동으로 이 모드로 바뀝니다.
- `끄기`: 분할 없이 연속 호로 그립니다.

분할이 켜져 있으면 `Quota` 링에 오늘 기준선 마커가 표시되고 풀별 서브카드에 페이스 배지(`오늘 +X%` / `초과 −X%`)가 붙습니다. 링과 바는 모델 계열에 따라 Gemini 스펙트럼이나 Claude 테라코타 그라데이션을 쓰고 반올림 전 잔여 비율이 `20%` 미만이면 경고색으로 바뀝니다. 설정 키는 [Configuration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Configuration)에 정리되어 있습니다.

## 캐릭터 전환

우클릭 메뉴와 트레이의 `캐릭터` 항목에서 `자동`, `Gemini-chan`, `Claude-chan`을 고릅니다. Claude-chan일 때는 포즈 메뉴에 14개 동작만 나옵니다. 모델 연동과 듀엣 조건은 [TUI Guide](https://github.com/Lemnoideae/gemini-chan-tui/wiki/TUI-Guide)와 같습니다. 듀엣은 캐릭터 자리에 그립니다.

## API 환산 금액

`CTX` 상세 카드에는 현재 대화의 추정 비용과 캐시 절감액이 나옵니다. `Quota` 상세 카드에는 선택한 주기의 값이 나옵니다. 로컬 대화 기록의 토큰 수에 공개 정가를 곱한 값이므로 실제 청구액과 다를 수 있습니다. `+N unpriced`는 정가를 모르는 모델 호출 수입니다. 우클릭 메뉴와 트레이의 `API 환산 금액` 항목에서 대상과 주기를 바꿉니다. 캐릭터와 `Quota` 풀 선택은 그대로 유지됩니다.

## 전역 단축키

`gemini-chan-overlay --toggle`을 데스크톱 환경의 사용자 지정 단축키(예: COSMIC 설정)에 등록하면 키 하나로 표시를 전환합니다.

## 앱 런처 등록 (.desktop)

`~/.local/share/applications/gemini-chan-overlay.desktop`을 만들면 앱 런처에서 오버레이를 켤 수 있습니다. 이미 실행 중이면 `--show`로 다시 보이고 아니면 새로 실행합니다.

```ini
[Desktop Entry]
Type=Application
Name=Gemini-chan Overlay
Exec=sh -c "\\$HOME/.local/bin/gemini-chan-overlay --show >/dev/null 2>&1 || exec \\$HOME/.local/bin/gemini-chan-overlay"
Icon=<plugin-dir>/assets/logo.png
Terminal=false
Categories=Utility;
Actions=Toggle;Hide;Quit;

[Desktop Action Toggle]
Name=Toggle
Exec=sh -c "exec \\$HOME/.local/bin/gemini-chan-overlay --toggle"

[Desktop Action Hide]
Name=Hide
Exec=sh -c "exec \\$HOME/.local/bin/gemini-chan-overlay --hide"

[Desktop Action Quit]
Name=Quit
Exec=sh -c "exec \\$HOME/.local/bin/gemini-chan-overlay --quit"
```

`Icon=`은 `~`나 `$HOME`을 펼치지 않으니 `<plugin-dir>`를 원본 플러그인 디렉터리의 절대 경로로 바꿔 주세요. `.desktop`의 `Exec` 큰따옴표 안에서는 `$`를 `\\$`로 이스케이프해야 XDG Desktop Entry 규격(`desktop-file-validate`)을 통과합니다. `~/.local/bin`이 런처의 `PATH`에 있다면 `Exec=gemini-chan-overlay --toggle`처럼 명령을 바로 적어도 됩니다.

내부 구조는 [`docs/261209-1717-wayland_overlay_integration.md`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261209-1717-wayland_overlay_integration.md)에 있습니다.
