# Agent Integration

Gemini-chan은 세 가지 경로로 에이전트 상태를 받습니다. 모두 선택 사항이며, 연결한 만큼 표시가 풍부해집니다.

| 경로 | 얻는 정보 | 설정 |
| :--- | :--- | :--- |
| 원본 플러그인 훅 (`state.json`) | 작업 중·에러·완료 같은 기본 포즈 | 원본 플러그인 설치 시 자동 |
| 이 프로젝트의 사용자 훅 | 도구 종류별 작업 포즈, `/tasks` 백그라운드 작업 유지 | `--install-hook` |
| `statusLine` 브리지 | 모델, `CTX` 사용량, `Quota` 잔량 | `agy` 설정 파일 |

`Quota`는 `agy usage` 폴링으로도 갱신됩니다. 런타임 상태는 원본 플러그인과 같은 `~/.antigravity-gemini-chan/`를 공유하므로 IDE 사이드바와 함께 써도 됩니다.

## 사용자 훅 설치

```bash
gemini-chan-tui --install-hook     # 등록 후 종료
gemini-chan-tui --uninstall-hook   # 제거 후 종료
```

- `~/.gemini/config/hooks.json`에 `gemini-chan-tui` 키 하나를 추가하거나 제거합니다. 다른 훅 항목은 그대로 둡니다.
- 등록 이벤트: `SessionStart`, `PreInvocation`, `PreToolUse`, `PostToolUse`(매처 `*`), `PostInvocation`, `Stop`.
- 훅 명령은 현재 `node` 실행 파일과 [`bin/tui-hook.mjs`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/bin/tui-hook.mjs)의 절대 경로로 기록되며 타임아웃은 5초입니다. 저장소를 옮기거나 Node 버전을 바꾸면 다시 설치하세요.
- 훅은 `tui-hook-hint.json`에 이벤트, 도구 이름, 분류를 기록합니다. 명령 내용이나 작업 대상 파일 경로는 저장하지 않으며, 백그라운드 작업 감지용으로 대화의 `tasks` 디렉터리 경로만 기록합니다.

### 도구 분류

| 포즈 | 언제 |
| :--- | :--- |
| `notes` | 문서 파일(`.md`, `.txt` 등) 쓰기 |
| `coding` | 코드 파일 쓰기 |
| `wrench` | 설정 파일(`.json`, `.yaml` 등) 쓰기, 패키지·시스템 조작 명령 |
| `reading` | 파일 읽기, 목록 보기 |
| `searching` | 검색 도구, `rg`·`grep`·`find` 등 검색 명령 |
| `running` | 빌드·테스트 명령, 백그라운드 작업 |

분류 규칙은 [`src/tool-classifier.mjs`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/src/tool-classifier.mjs)에 있습니다.

### `/tasks` 백그라운드 작업

에이전트가 응답을 마쳤어도(`Stop`) `/tasks` 작업이 남아 있으면 작업 포즈를 유지합니다. 작업 로그가 더 이상 갱신되지 않거나 새 세션이 시작되면 대기 상태로 돌아갑니다.

## `statusLine` 브리지 연결

[`bin/statusline-bridge.mjs`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/bin/statusline-bridge.mjs)는 `statusLine` 훅이 `stdin`으로 보내는 JSON을 `cli-telemetry.json`에 기록하고 한 줄 상태줄을 출력합니다. `agy` 설정 파일(예: `~/.gemini/antigravity-cli/settings.json`)에 다음 항목을 추가하세요.

```json
{
  "statusLine": {
    "type": "command",
    "command": "/path/to/gemini-chan-tui/bin/statusline-bridge.mjs",
    "enabled": true,
    "stack_with_default": true
  }
}
```

- `command`는 클론한 저장소의 실제 경로로 바꾸세요.
- 위 필드 구성은 작성 시점의 한 사용자 환경에서 확인한 형식입니다. `agy` 버전에 따라 다를 수 있으니 `agy` 문서를 함께 확인하세요.
- 상태줄 출력이 필요 없으면 `GEMINI_CHAN_STATUSLINE_SILENT=1`로 끌 수 있습니다. 기록은 계속됩니다.
- 입력이 비었거나 잘못되어도 항상 종료 코드 `0`으로 끝나서, 호스트 CLI가 상태줄을 꺼 버리지 않습니다.

## 표시 조건

Antigravity가 실행 중이 아니면 캐릭터는 기본적으로 숨겨집니다. TUI에서는 `h`, 오버레이에서는 `--show`/`--toggle`로 꺼내거나, 두 명령 모두 `--always-show`로 시작하면 항상 표시합니다.
