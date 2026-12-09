# gemini-chan-tui

[OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) 플러그인을 터미널에서 실행할 수 있도록 구현한 **Zero-dependency Node.js(ESM) TUI 컴패니언**입니다.  
원본 플러그인의 에셋과 코어 모듈을 읽기 전용으로 재사용하며, Kitty Graphics / Truecolor 하프블록 렌더러, Wayland 데스크톱 오버레이, 에이전트 상태 연동, 한국어(`ko`) 기본 페르소나와 호칭/조사 시스템을 제공합니다.

> [!IMPORTANT]
> 이 프로그램은 원본 플러그인 없이 단독 실행할 수 없습니다. 반드시 [OrangeOrcaDraws/gemini-chan-antigravity-pet](https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet) 플러그인이 `~/.gemini/config/plugins/gemini-chan/`에 설치되어 있어야 합니다.

📖 **사용 설명서는 [Wiki](https://github.com/Lemnoideae/gemini-chan-tui/wiki)에 있습니다.**

---

## 원본(`gemini-chan-antigravity-pet`)과의 차이점

`gemini-chan-tui`는 원본 플러그인의 에셋·훅·설정 파일을 그대로 공유하면서, **Antigravity IDE나 Electron 창 없이 터미널 또는 Wayland 데스크톱에서 함께 띄울 수 있는 컴패니언**입니다.

| 구분 | `gemini-chan-antigravity-pet` (원본) | `gemini-chan-tui` (이 프로젝트) |
| :--- | :--- | :--- |
| **실행 환경** | Antigravity IDE 사이드바 + 선택적 Electron 데스크톱 창 | 터미널 TUI 또는 GTK4 layer-shell Wayland 오버레이 |
| **기본 언어 & 호칭** | 영어(`EN`) · 중국어(`ZH`) · 일본어(`JA`) | **한국어(`KO`) 기본 지원**(`KO/EN/JA/ZH/ZH-TW` 전환) + 플레이어 이름과 받침에 맞춘 한국어 조사 자동 적용 |
| **조작 방식** | 마우스 클릭·드래그, 우클릭 메뉴, 사이드바 설정 중심 | 키보드 단축키(포즈 검색, 크기·배율, 장난감, 할당량 전환 등)와 터미널 마우스 조작 모두 지원 |
| **화면 표시 & 크기** | 브라우저/Electron 투명 영상 + 원형 Quota/CTX 링 UI | 터미널 그래픽(Kitty) / Truecolor 텍스트 렌더러 전환, 좁은 창 자동 축약, 정수 배율 고정 크롭 모드 지원 |
| **시간대·수면 연출** | 기본 수면(`sleeping`) 및 대기(`idle`) 대사 | 시간대 루틴과 일일 아침·심야 첫 인사, 수면·기상 반응 |
| **의상** | 스킨 팩 지원 | 번들 `pajamas`와 사용자 스킨 팩, 자동·수동 선택 (`o`/`O`, `--skin`) |
| **데스크톱 전용 기능** | 풍경/마림바 효과음(SFX), 링 전용 미니 위젯, 화면 자유 이동 | Wayland 플로팅 캐릭터·말풍선·CTX/Quota 링 및 드래그 이동 (효과음 미지원) |

> [!TIP]
> 런타임 상태·설정은 원본과 같은 경로(`~/.antigravity-gemini-chan/`)를 공유하므로 IDE와 터미널을 함께 사용해도 자연스럽게 연동됩니다.

---

## 주요 기능

- **듀얼 렌더러**: Kitty Graphics와 Unicode Truecolor 하프블록(`▀`/`▄`)을 `Alt+A`로 즉시 전환
- **24fps 애니메이션**: `ffmpeg`로 투명 PNG 시퀀스를 추출·캐싱하고, 없으면 정적 PNG로 폴백
- **에이전트 연동**: 훅·`statusLine` 브리지·`agy usage`로 37개 포즈와 `CTX`·`Quota` 표시, 도구 종류별 작업 포즈와 `/tasks` 유지
- **Wayland 오버레이**: 캐릭터·말풍선·CTX/Quota 링, `--ctx-ring`/`--quota-ring` 표시 모드, 의상 메뉴, 클릭 통과·트레이·전역 단축키
- **루틴과 반응**: 시간대별 포즈와 일일 아침·심야 인사, 애정 표현 `pet_nuzzle` 및 잔량 절반 반응 `quota_half`
- **스킨**: 번들 `pajamas` 파자마 및 사용자 팩을 `o`/`O` 또는 `--skin`으로 선택
- **한국어 페르소나**: 기본 언어 `ko`, 플레이어 이름 받침 조사 자동 치환, 시각별 수면·기상·간식 대사
- **적응형 레이아웃**: 좁은 창 UI 축약, 정수 배율 고정 크롭, `edge_peek` 우측 클리핑

---

## 요구 사항

- **원본 플러그인 (필수)**: `agy plugin install https://github.com/OrangeOrcaDraws/gemini-chan-antigravity-pet`
- **Node.js (필수)**: 런타임 npm 의존성 없음
- **`ffmpeg` (선택)**: `libvpx-vp9` 지원 — 24fps 프레임 추출 시
- **Wayland 오버레이 (선택)**: layer-shell 지원 컴포지터, `gtk4`, `gtk4-layer-shell`, PyGObject, Pycairo — [배포판별 안내](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Installation)

---

## 빠른 시작

```bash
git clone https://github.com/Lemnoideae/gemini-chan-tui.git && cd gemini-chan-tui
npm link                            # gemini-chan-tui, gemini-chan-overlay를 PATH에 등록
npm run extract-frames              # 선택: 24fps 애니메이션 프레임 추출
gemini-chan-tui --install-hook      # 선택: 도구별 작업 포즈와 /tasks 감지
gemini-chan-tui                     # 터미널에서 실행
gemini-chan-overlay --always-show   # 또는 Wayland 데스크톱에 띄우기
# 예: 이번 세션에 파자마와 클릭 시 CTX 링 표시
gemini-chan-overlay --always-show --skin pajamas --ctx-ring click --quota-ring always
```

`CTX`·`Quota` 표시를 위한 `statusLine` 설정은 [Agent Integration](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Agent-Integration)을 보세요.

### 자주 쓰는 TUI 단축키

| 키 | 동작 | 키 | 동작 |
| :--- | :--- | :--- | :--- |
| `p` / `Space` | 쓰다듬기 | `m` | 포즈 선택 피커 |
| `f` | 토큰 간식 | `a` | 자동 모드 복귀 |
| `w` / `e` | 장난감 전환 / 놀아 주기 | `l` | 언어 순환 |
| `o` / `O` | 다음 의상 | `Alt+A` | 렌더러 전환 |
| `?` | 전체 단축키 도움말 | | |

전체 옵션·단축키·마우스 조작은 [TUI Guide](https://github.com/Lemnoideae/gemini-chan-tui/wiki/TUI-Guide), 오버레이 옵션은 [Wayland Overlay](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Wayland-Overlay)에 있습니다.

---

## 문서

| 문서 | 내용 |
| :--- | :--- |
| [Wiki](https://github.com/Lemnoideae/gemini-chan-tui/wiki) | 설치, 에이전트 연동, TUI·오버레이 사용법, 설정, 문제 해결, 개발 |
| [docs/261208-1215-architecture_and_code_map.md](docs/261208-1215-architecture_and_code_map.md) | 아키텍처, 모듈 코드 맵, 상태 엔진 우선순위 |
| [docs/261208-1215-project_overview.md](docs/261208-1215-project_overview.md) | CLI·환경변수, 런타임 파일 계약 |
| [docs/261208-1215-rendering_and_i18n_internals.md](docs/261208-1215-rendering_and_i18n_internals.md) | 프레임 추출, 렌더러, 입력·텍스트 폭·조사 엔진 |
| [docs/261209-1717-wayland_overlay_integration.md](docs/261209-1717-wayland_overlay_integration.md) | 오버레이 IPC, 시그널, 트레이 |
| [docs/PERSONA.md](docs/PERSONA.md) | 한국어 페르소나·대사 작성 기준 |

Wiki 원본은 이 저장소의 [`wiki/`](wiki) 폴더에 있으며, 수정은 PR로 받습니다.
