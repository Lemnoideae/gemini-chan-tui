# Development

## 검사 실행

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps
cargo test --workspace --locked
cargo test --workspace --all-features --locked   # 업스트림 오라클 포함
```

- `--all-features`는 설치된 원본 플러그인과 Node.js가 있어야 합니다. 설명은 [`tests/oracle/README.md`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/tests/oracle/README.md)에 있습니다.
- [`repo_checks.rs`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/crates/gemini-chan/tests/repo_checks.rs)는 README, `docs/`, `wiki/`의 링크와 `--help`의 옵션·단축키가 Wiki에 있는지, 커밋된 파일에 개인 홈 경로가 없는지 검사합니다.
- [`persona_quotes.rs`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/crates/gc-tui/tests/persona_quotes.rs)는 [`docs/PERSONA.md`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/PERSONA.md)의 한국어 대사 불변식을 자동으로 검사합니다. Gemini-chan(`quotes-ko.json`)과 Claude-chan(`quotes-claude-ko.json`) 모두 대사 풀의 개수와 중복, 플레이스홀더 치환, `수염`·`whisker` 금지, `innerW = 36` 기준 두 줄 표시 폭이 대상이며 Claude-chan은 고양이 표현 금지와 연결어미 쉼표 금지도 추가로 검사합니다.
- 메모리와 CPU 측정은 [`bench/README.md`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/bench/README.md)를 보세요.

## 저장소 구조

| 경로 | 역할 |
| :--- | :--- |
| `crates/gc-core/` | 경로, 런타임 JSON, 훅·상태줄 로직, 설치기, 파일 감시 |
| `crates/gc-frames/` | 동작 목록, 스킨 팩, 프레임 추출·해석·디코딩·캐시 |
| `crates/gc-engine/` | 상태 엔진, 대사와 한국어 로컬라이제이션, 호스트 정보 소스 |
| `crates/gc-tui/` | 터미널 입력, 렌더러, 레이아웃, 실행 루프 |
| `crates/gc-overlay/` | Wayland 오버레이 |
| `crates/gemini-chan/` | 실행 파일과 하위 명령 |
| `scripts/` | 설치 스크립트, Wiki 동기화 |
| `tests/oracle/` | 업스트림 차분 오라클 스크립트 |
| `docs/`, `wiki/` | 내부 구조 문서, 이 Wiki의 원본 |

## CI와 릴리스

| Workflow | 하는 일 |
| :--- | :--- |
| [`ci.yml`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/.github/workflows/ci.yml) | `dev`·`main`의 push와 PR에서 fmt, clippy, doc, test |
| [`release.yml`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/.github/workflows/release.yml) | `v*` 태그에서 Linux `x86_64` tarball과 `SHA256SUMS`를 게시 |
| [`sync-wiki.yml`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/.github/workflows/sync-wiki.yml) | `dev`의 `wiki/` 변경을 GitHub Wiki에 게시 |

## 내부 구조 문서

| 문서 | 내용 |
| :--- | :--- |
| [project_overview](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261208-1215-project_overview.md) | CLI, 런타임 파일 계약 |
| [architecture_and_code_map](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261208-1215-architecture_and_code_map.md) | 아키텍처, 코드 맵, 상태 엔진 |
| [rendering_and_i18n_internals](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261208-1215-rendering_and_i18n_internals.md) | 프레임, 렌더러, 입력, 조사 엔진 |
| [wayland_overlay_integration](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261209-1717-wayland_overlay_integration.md) | 오버레이 구조 |
| [PERSONA](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/PERSONA.md) | 한국어 페르소나·대사 기준 |

## Wiki 수정

1. `wiki/*.md`를 고쳐 PR을 보냅니다. 파일명이 페이지 제목이 되고 `_Sidebar.md`는 사이드바입니다.
2. 링크는 전체 URL로 씁니다. 상대 경로 링크는 Wiki에서 깨집니다.
3. `dev`에 병합되면 `Sync wiki` workflow가 게시합니다. 로컬에서 `scripts/sync-wiki.sh`를 인자 없이 실행하면 게시하지 않고 바뀔 내용만 보여 줍니다.
