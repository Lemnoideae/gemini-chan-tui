# Installation

## 1. 원본 플러그인 설치 (필수)

`gemini-chan`은 원본 플러그인의 WebM/PNG 에셋, `actions.json`, 대사 파일을 읽습니다. 플러그인의 JavaScript는 실행하지 않으며 디렉터리를 수정하지도 않습니다. Claude-chan과 듀엣 영상, 작업 바리에이션 에셋을 쓰려면 원본 플러그인 `v2.0.0` 이상이 필요합니다.

```bash
agy plugin install https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet
```

기본 경로는 `~/.gemini/config/plugins/gemini-chan/`입니다. 다른 곳에 설치했다면 `GEMINI_CHAN_PLUGIN_DIR`로 알려 주세요([Configuration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Configuration)).

## 2. `gemini-chan` 설치

### 방법 A: GitHub Release

Linux `x86_64`용 `gemini-chan-<tag>-x86_64-unknown-linux-gnu.tar.gz`와 `SHA256SUMS`를 [Releases](https://github.com/Lemnoideae/gemini-chan-tui/releases)에서 같은 디렉터리에 받습니다.

```bash
sha256sum -c SHA256SUMS
tar -xzf gemini-chan-*-x86_64-unknown-linux-gnu.tar.gz
cd gemini-chan-*-x86_64-unknown-linux-gnu/
./scripts/install.sh
```

tarball에는 미리 빌드한 `gemini-chan` 바이너리와 `scripts/install.sh`가 함께 들어 있습니다. 스크립트가 동봉된 바이너리를 알아서 찾으므로 Rust나 Cargo 없이 바로 설치됩니다.

### 방법 B: 소스 빌드

Rust 1.100 이상이 필요합니다.

```bash
git clone https://github.com/Lemnoideae/gemini-chan-tui.git
cd gemini-chan-tui
./scripts/install.sh
```

### 설치 스크립트

기본적으로 `~/.local/bin`에 `gemini-chan`을 복사하고 `gemini-chan-tui`, `gemini-chan-overlay` 심볼릭 링크를 만든 뒤 사용자 훅을 등록합니다. 두 링크는 각각 `gemini-chan tui`, `gemini-chan overlay`와 같습니다.

| 옵션 | 동작 |
| :--- | :--- |
| `--prefix <dir>` | `<dir>/bin`에 설치 (기본 `$PREFIX` 또는 `~/.local`) |
| `--bin-dir <dir>` | 바이너리 디렉터리를 직접 지정 |
| `--binary <path>` | 빌드하지 않고 이미 있는 바이너리를 설치 |
| `--no-hook` | 훅 등록(제거 시에는 훅 제거)을 건너뜀 |
| `--uninstall` | 바이너리와 링크를 제거. 설정과 캐시는 남김 |

설치한 디렉터리가 `PATH`에 없으면 스크립트가 알려 줍니다.

### 이전 JavaScript/Python 버전에서 옮기기

- `install.sh`는 설치 디렉터리에 있던 예전 심볼릭 링크를 새 링크로 덮어쓰고 `hooks.json`의 항목을 새 바이너리로 바꿉니다.
- 설치 스크립트를 거치지 않아도 `tui`나 `overlay`를 처음 실행할 때 예전 Node 훅이 자동으로 옮겨집니다.
- `~/.antigravity-gemini-chan/`의 설정과 `~/.cache/gemini-chan-tui/frames`의 프레임 캐시는 그대로 씁니다.
- 예전 버전을 npm 전역 링크로 등록했다면 `npm unlink -g gemini-chan-tui`로 지우세요. 설치 디렉터리 밖의 링크는 스크립트가 건드리지 않습니다.
- 예전 저장소의 `bin/` 아래 스크립트를 가리키던 `statusLine` 설정은 자동으로 바뀌지 않습니다. [Agent Integration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Agent-Integration)을 보고 고치세요.

## 3. 24fps 프레임 추출 (선택)

`ffmpeg`(`libvpx-vp9` 지원)가 있으면 원본 WebM을 투명 PNG 시퀀스로 추출해 캐시합니다. 추출하지 않으면 플러그인의 정적 PNG를 표시합니다.

```bash
gemini-chan extract-frames          # 바뀐 것만 추출
gemini-chan extract-frames --force  # 전부 다시 추출
gemini-chan extract-frames --hq     # 오버레이 고화질(560×360) frames-hq 추출
gemini-chan extract-frames --quality hq        # --hq와 같음 (standard|hq)
gemini-chan extract-frames --character claude  # all(기본), gemini, claude, duets
gemini-chan-tui --extract-frames    # 전부 다시 추출
```

`extract-frames`는 `--fps <int>`(기본 24)와 `--size <int>`(출력 폭, 기본 392)도 받습니다. `--hq`(`--quality hq`)는 항상 560×360으로 추출하므로 `--size`와 함께 쓸 수 없습니다. 캐시 위치는 `~/.cache/gemini-chan-tui/frames`이며 `GEMINI_CHAN_CACHE_DIR`로 바꿉니다.

## 4. Wayland 오버레이 요구 사항 (선택)

- `wlr-layer-shell`을 지원하는 Wayland 컴포지터
- `fontconfig`의 `fc-match` (오버레이 글꼴 검색)
- 시스템 트레이를 쓰려면 D-Bus 세션 버스와 StatusNotifierItem을 지원하는 패널

GTK4나 PyGObject는 필요 없습니다.

## 5. 다음 단계

- [Agent Integration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Agent-Integration)
- [TUI Guide](https://github.com/Lemnoideae/gemini-chan-tui/wiki/TUI-Guide)
- [Wayland Overlay](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Wayland-Overlay)
