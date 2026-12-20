# gemini-chan-tui

[OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) 플러그인의 캐릭터를 터미널과 Wayland 데스크톱에 띄우는 컴패니언입니다. Rust로 만든 단일 바이너리 `gemini-chan`이 TUI, 네이티브 Wayland 오버레이, 에이전트 훅, 상태줄 브리지를 모두 담당합니다. 원본 플러그인의 에셋은 읽기만 합니다.

> [!IMPORTANT]
> 원본 플러그인 없이는 실행할 수 없습니다. [OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) 플러그인이 `~/.gemini/config/plugins/gemini-chan/`에 설치되어 있어야 합니다.

📖 **사용 설명서는 [Wiki](https://github.com/Lemnoideae/gemini-chan-tui/wiki)에 있습니다.**

---

## 원본과의 차이점

| 구분 | `gemini-chan-antigravity-pet` (원본) | `gemini-chan` (이 프로젝트) |
| :--- | :--- | :--- |
| **실행 환경** | Antigravity IDE 사이드바, 선택적 Electron 데스크톱 창 | 터미널 TUI, Wayland 컴포지터 위의 네이티브 오버레이 (GTK4 불필요) |
| **기본 언어와 호칭** | 영어(`EN`) · 중국어(`ZH`) · 일본어(`JA`) | 한국어(`KO`) 기본 (`KO/EN/JA/ZH/ZH-TW` 전환), 플레이어 이름의 받침에 맞춘 조사 |
| **조작 방식** | 마우스 중심 | 키보드 단축키와 마우스 |
| **화면 표시** | 투명 영상, 원형 Quota/CTX 링 | Kitty Graphics / Truecolor 하프블록, 오버레이의 원형 Quota/CTX 링 |
| **효과음과 미니 위젯** | 지원 | 효과음 미지원 |

런타임 상태와 설정은 원본과 같은 `~/.antigravity-gemini-chan/`를 공유하므로 IDE와 함께 써도 됩니다.

---

## 주요 기능

- **듀얼 렌더러**: Kitty Graphics와 Unicode Truecolor 하프블록(`▀`/`▄`)을 `Alt+A`로 전환
- **24fps 애니메이션**: `ffmpeg`로 투명 PNG 시퀀스를 추출해 캐시하고 캐시가 없으면 플러그인의 정적 PNG를 표시
- **에이전트 연동**: 훅, `statusLine`, `agy usage`를 읽어 포즈와 `CTX`·`Quota`를 표시
- **Wayland 오버레이**: 캐릭터, 말풍선, `CTX`/`Quota` 링, 우클릭 메뉴, 시스템 트레이, 원격 제어
- **루틴과 반응**: 시간대별 포즈, 일일 아침·심야 인사, 쓰다듬기·간식·장난감 반응
- **스킨**: 번들 `pajamas`와 사용자 스킨 팩 (`o`/`O`, `--skin`)
- **두 캐릭터**: 대화 모델에 맞춰 Gemini-chan과 Claude-chan을 자동 전환 (`c`, `--character`). 전환·병행 작업·할당량 소진 때는 듀엣 영상 재생

---

## 요구 사항

- **원본 플러그인 (필수)**: `agy plugin install https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet`
- **바이너리**: GitHub Release의 Linux `x86_64` tarball. 소스에서 빌드할 때는 Rust 1.100 이상(`cargo`)
- **`ffmpeg` (선택)**: `libvpx-vp9`를 지원해야 하며 24fps 프레임 추출에 사용
- **Wayland 오버레이 (선택)**: `wlr-layer-shell` 컴포지터, `fontconfig`(`fc-match`), 트레이를 쓰려면 D-Bus 세션 버스

---

## 빠른 시작

```bash
git clone https://github.com/Lemnoideae/gemini-chan-tui.git && cd gemini-chan-tui
./scripts/install.sh                # 빌드, ~/.local/bin 설치, 사용자 훅 등록
gemini-chan extract-frames          # 선택: 24fps 애니메이션 프레임 추출
gemini-chan extract-frames --hq     # 선택: 오버레이용 560×360 고화질 프레임 미리 추출
gemini-chan tui                     # 터미널에서 실행 (gemini-chan-tui와 같음)
gemini-chan-overlay --always-show   # 또는 Wayland 데스크톱에 띄우기
```

Rust 없이 설치하려면 [Releases](https://github.com/Lemnoideae/gemini-chan-tui/releases)에서 Linux `x86_64` tarball(`v0.1.0` 이상)을 받으세요. 압축을 푼 디렉터리에서 `./scripts/install.sh`를 실행하면 Cargo 빌드 없이 동봉된 바이너리가 설치됩니다. 체크섬 확인을 포함한 순서는 [Installation](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Installation)에 있습니다.

`CTX`·`Quota` 표시에 필요한 `statusLine` 설정은 [Agent Integration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Agent-Integration)에 있습니다.

### 자주 쓰는 TUI 단축키

| 키 | 동작 | 키 | 동작 |
| :--- | :--- | :--- | :--- |
| `p` / `Space` | 쓰다듬기 | `m` | 포즈 선택 피커 |
| `f` | 토큰 간식 | `a` | 자동 모드 복귀 |
| `w` / `e` | 장난감 전환 / 놀아 주기 | `l` | 언어 순환 |
| `o` / `O` | 의상 순환 | `Alt+A` | 렌더러 전환 |
| `c` | 캐릭터 전환 (`auto`·Gemini-chan·Claude-chan) | | |
| `?` | 전체 단축키 도움말 | | |

전체 옵션과 조작은 [TUI Guide](https://github.com/Lemnoideae/gemini-chan-tui/wiki/TUI-Guide)와 [Wayland Overlay](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Wayland-Overlay)를 보세요.

---

## 리소스 사용량

개발 환경에서 잰 값입니다. 터미널 크기, 배율, 스킨, 컴포지터에 따라 달라집니다. 측정 도구는 [`bench/`](bench/README.md)에 있습니다.

| 대상 | 조건 | 최대 RSS | CPU | 이전 Node/Python 구현 |
| :--- | :--- | :--- | :--- | :--- |
| `hook` | release, 200회 | 2.97 MiB | 실행당 0.69 ms (중앙값) | 약 53 MiB, 23–25 ms |
| `statusline` | release, 200회 | 3.01 MiB | 실행당 0.70 ms (중앙값) | 약 53 MiB, 23–25 ms |
| `tui` Kitty | tmux 200×60, 4x | 8.0 MiB | 0.95% | 89.5 MiB, 3.42% |
| `tui` Halfblock | tmux 200×60, 4x | 14.3 MiB | 1.85% | 565.2 MiB, 9.47% |
| `overlay` | COSMIC, 600초 | 29.0 MiB | 1.37–1.77% | PSS 330.6 MiB, 4.93% |

`overlay`의 60분 연속 실행에서는 최대 RSS가 36.44 MiB였습니다(RSS+Swap 38.28 MiB).

---

## 문서

| 문서 | 내용 |
| :--- | :--- |
| [Wiki](https://github.com/Lemnoideae/gemini-chan-tui/wiki) | 설치, 에이전트 연동, TUI·오버레이 사용법, 설정, 문제 해결, 개발 |
| [architecture_and_code_map](docs/261208-1215-architecture_and_code_map.md) | crate 구성, 모듈 코드 맵, 상태 엔진 우선순위 |
| [project_overview](docs/261208-1215-project_overview.md) | CLI, 환경변수, 런타임 파일 계약 |
| [rendering_and_i18n_internals](docs/261208-1215-rendering_and_i18n_internals.md) | 프레임 추출, 렌더러, 입력, 텍스트 폭, 조사 엔진 |
| [wayland_overlay_integration](docs/261209-1717-wayland_overlay_integration.md) | 오버레이의 서피스, 메뉴, 트레이, 원격 제어 |
| [PERSONA](docs/PERSONA.md) | 한국어 페르소나와 대사 작성 기준 |

Wiki 원본은 [`wiki/`](wiki) 폴더에 있으며 수정은 PR로 받습니다.
