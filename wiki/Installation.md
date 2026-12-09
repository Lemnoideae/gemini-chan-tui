# Installation

## 1. 원본 플러그인 설치 (필수)

`gemini-chan-tui`는 원본 플러그인의 WebM/PNG 에셋, `actions.json`, 코어 스케줄링·컨텍스트 모듈을 읽어서 동작합니다. 먼저 원본 플러그인을 설치하세요.

```bash
agy plugin install https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet
```

기본 설치 경로는 `~/.gemini/config/plugins/gemini-chan/`입니다. 다른 경로를 쓰면 `GEMINI_CHAN_PLUGIN_DIR`로 알려 주세요([Configuration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Configuration)). 이 프로젝트는 플러그인 디렉터리를 읽기만 하고 수정하지 않습니다.

## 2. 저장소 받기

```bash
git clone https://github.com/Lemnoideae/gemini-chan-tui.git
cd gemini-chan-tui
```

Node.js만 있으면 실행됩니다. 런타임 npm 의존성이 없어서 `npm install`은 개발(타입 검사)할 때만 필요합니다.

## 3. 명령어를 PATH에 등록

`package.json`의 `bin`에 `gemini-chan-tui`, `gemini-chan-overlay` 두 명령이 등록되어 있습니다. 둘 중 한 가지 방법을 고르세요.

```bash
# 방법 A: npm 전역 bin 디렉터리에 링크
npm link

# 방법 B: ~/.local/bin 등 PATH에 있는 디렉터리에 심볼릭 링크
ln -s "$PWD/bin/gemini-chan-tui.mjs" ~/.local/bin/gemini-chan-tui
ln -s "$PWD/bin/gemini-chan-overlay.mjs" ~/.local/bin/gemini-chan-overlay
```

등록하지 않아도 `node bin/gemini-chan-tui.mjs`처럼 직접 실행할 수 있습니다. 전역 단축키에 `gemini-chan-overlay --toggle`을 연결하려면 PATH 등록이 필요합니다.

## 4. 24fps 애니메이션 프레임 추출 (선택)

`ffmpeg`(`libvpx-vp9` 지원)가 있으면 원본 WebM 클립을 24fps `256×256` 투명 PNG로 추출해 캐시합니다. 추출하지 않으면 플러그인의 2프레임 정적 PNG로 대신 표시합니다.

```bash
npm run extract-frames
# 또는
gemini-chan-tui --extract-frames
```

캐시 위치는 `~/.cache/gemini-chan-tui/frames`입니다(`GEMINI_CHAN_CACHE_DIR`로 변경). `npm run extract-frames -- --force`는 캐시를 무시하고 다시 추출하며, `--fps <int>`, `--size <int>`로 추출 파라미터를 바꿀 수 있습니다.

## 5. Wayland 오버레이용 시스템 패키지 (선택)

오버레이를 쓰려면 layer-shell을 지원하는 Wayland 컴포지터와 다음 구성 요소가 필요합니다.

| 구성 요소 | Arch 계열 패키지 |
| :--- | :--- |
| GTK4 | `gtk4` |
| gtk4-layer-shell | `gtk4-layer-shell` |
| PyGObject | `python-gobject` |
| Pycairo | `python-cairo` |

다른 배포판에서는 이름이 다를 수 있습니다(예: `python3-gobject`, `python3-cairo`). PyGObject의 Cairo 바인딩(`gi.require_foreign('cairo')`)이 동작해야 합니다. 설치 확인 방법은 [Troubleshooting](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Troubleshooting)을 보세요.

## 6. 다음 단계

- 에이전트 작업 상태를 연동하려면 [Agent Integration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Agent-Integration)
- 터미널에서 실행하려면 [TUI Guide](https://github.com/Lemnoideae/gemini-chan-tui/wiki/TUI-Guide)
- 데스크톱에 띄우려면 [Wayland Overlay](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Wayland-Overlay)
