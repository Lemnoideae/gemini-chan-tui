# Agent Integration

컴패니언(Gemini-chan·Claude-chan)은 세 경로로 에이전트 상태를 받습니다. 모두 선택 사항입니다.

| 경로 | 얻는 정보 | 설정 |
| :--- | :--- | :--- |
| 원본 플러그인 훅 (`state.json`) | 작업 중·에러·완료 상태, `modelSlug`·병행 작업 정보 | 원본 플러그인 설치 시 자동 |
| 이 프로젝트의 사용자 훅 | 도구 종류별 작업 포즈, `/tasks` 작업 유지 | `gemini-chan install-hook` |
| `statusLine` 브리지 | 모델, `CTX` 사용량, `Quota` 잔량 | `agy` 설정 파일 |

`Quota`는 `agy usage` 폴링으로도 갱신됩니다. 런타임 상태는 원본 플러그인과 같은 `~/.antigravity-gemini-chan/`에 있습니다. 훅의 `modelSlug`와 활성 대화의 모델 정보는 `auto` 캐릭터 전환과 병행 작업 듀엣 감지에도 쓰입니다.

## 사용자 훅

```bash
gemini-chan install-hook      # 등록
gemini-chan uninstall-hook    # 제거
gemini-chan-tui --install-hook
gemini-chan-tui --uninstall-hook
```

- `~/.gemini/config/hooks.json`의 `gemini-chan-tui` 키만 추가하거나 제거합니다. 다른 항목은 순서까지 그대로 둡니다.
- 등록 이벤트는 `SessionStart`, `PreInvocation`, `PreToolUse`, `PostToolUse`(매처 `*`), `PostInvocation`, `Stop`입니다.
- 훅 명령은 `'<실행 파일 절대 경로>' 'hook'`이고 타임아웃은 5초입니다. 바이너리를 옮겼다면 다시 등록하세요.
- 예전 `tui-hook` 스크립트를 가리키는 항목은 `tui`나 `overlay`를 실행할 때 자동으로 새 명령으로 바뀝니다.
- 훅은 `tui-hook-hint.json`에 이벤트, 도구 이름, 분류를 기록합니다. 명령 내용과 작업 대상 파일 경로는 저장하지 않습니다. 백그라운드 작업을 감지하는 데 쓰는 대화의 `tasks` 디렉터리 경로만 남깁니다.

### 도구 분류

| 포즈 | 언제 |
| :--- | :--- |
| `notes` | 문서 파일(`.md`, `.txt` 등) 쓰기 |
| `coding` | 코드 파일 쓰기 |
| `wrench` | 설정 파일(`.json`, `.yaml` 등) 쓰기, 패키지·시스템 조작 명령 |
| `reading` | 파일 읽기, 목록 보기 |
| `searching` | 검색 도구, `rg`·`grep`·`find` 등 검색 명령 |
| `running` | 빌드·테스트 명령, 백그라운드 작업 |

분류 규칙은 [`classify.rs`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/crates/gc-core/src/classify.rs), 힌트 생성은 [`hook.rs`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/crates/gc-core/src/hook.rs)에 있습니다.

### `/tasks` 백그라운드 작업

에이전트가 응답을 마친 뒤에도(`Stop`) `/tasks` 작업이 남아 있으면 작업 포즈를 유지합니다.

## `statusLine` 브리지

`gemini-chan statusline`은 `statusLine` 훅이 표준 입력으로 보내는 JSON을 `cli-telemetry.json`에 기록하고 한 줄 상태줄을 출력합니다. `agy` 설정 파일(예: `~/.gemini/antigravity-cli/settings.json`)에 다음 항목을 추가하세요.

```json
{
  "statusLine": {
    "type": "command",
    "command": "gemini-chan statusline",
    "enabled": true,
    "stack_with_default": true
  }
}
```

- `PATH`에서 찾지 못하면 `~/.local/bin/gemini-chan statusline`처럼 경로를 쓰세요.
- 위 필드 구성은 한 사용자 환경에서 확인한 형식입니다. `agy` 버전에 따라 다를 수 있습니다.
- `GEMINI_CHAN_STATUSLINE_SILENT=1`이면 출력만 끄고 기록은 계속합니다.
- 입력이 비었거나 잘못되어도 종료 코드 `0`으로 끝납니다.

출력 형식은 [`gc-core`의 statusline.rs](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/crates/gc-core/src/statusline.rs), 입출력 처리는 [`gemini-chan`의 statusline.rs](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/crates/gemini-chan/src/statusline.rs)에 있습니다.

## 표시 조건

Antigravity가 실행 중이 아니면 캐릭터는 기본적으로 숨습니다. TUI에서는 `h`, 오버레이에서는 `--show`/`--toggle`로 꺼낼 수 있습니다. `--always-show`로 시작하면 항상 표시합니다.
