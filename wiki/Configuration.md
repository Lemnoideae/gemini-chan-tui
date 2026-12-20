# Configuration

## 환경변수

| 환경변수 | 용도 | 기본값 |
| :--- | :--- | :--- |
| `GEMINI_CHAN_PLUGIN_DIR` | 원본 플러그인 경로 | `~/.gemini/config/plugins/gemini-chan` |
| `GEMINI_CHAN_DATA_DIR` | 런타임 상태·설정 디렉터리 | `~/.antigravity-gemini-chan` |
| `GEMINI_CHAN_CACHE_DIR` | 추출한 PNG 프레임 캐시 | `~/.cache/gemini-chan-tui/frames` |
| `GEMINI_CHAN_STATUSLINE_SILENT` | `1`이면 `gemini-chan statusline`의 출력 끄기 | 미설정 |
| `GEMINI_CHAN_DEBUG_INPUT` | `1`이면 원시 입력·마우스 로그(`input-debug.log`) 기록 | 미설정 |
| `GEMINI_CHAN_DEBUG_BUBBLE` | `1`이면 말풍선 전환 로그(`bubble-debug.log`) 기록 | 미설정 |
| `HERDR_ENV`, `KITTY_WINDOW_ID`, `TERM_PROGRAM` | TUI 렌더러 자동 감지에 사용 | - |

## 런타임 파일

모두 `GEMINI_CHAN_DATA_DIR`(기본 `~/.antigravity-gemini-chan/`) 아래에 있습니다. 원본 플러그인과 같은 디렉터리를 공유합니다.

| 파일 | 쓰는 쪽 | 내용 |
| :--- | :--- | :--- |
| `state.json`, `active-conversation.json` | 원본 플러그인 훅 | 에이전트 상태, 활성 대화 |
| `tui-hook-hint.json` | 이 프로젝트의 사용자 훅 | 도구 분류, 백그라운드 작업 힌트 |
| `cli-telemetry.json` | `gemini-chan statusline` | 모델, 컨텍스트, `Quota` |
| `quota-snapshot.json` | `Quota` 폴러 | 마지막 `agy usage` 결과 |
| `tui-config.json` | TUI·오버레이 | 렌더러, 언어, 이름, 말풍선, 자동 모드 등 |
| `overlay-config.json` | 오버레이 | 크기, 위치, 레이어, 그림자, 링 위치 등 |
| `overlay.pid` | 오버레이 | 실행 중인 인스턴스 PID |
| `custom-quotes.json` | 사용자 | 사용자 대사 (아래 참고) |

오버레이는 디코딩한 프레임을 `~/.cache/gemini-chan-tui/overlay-sprites-v1/`(프레임 캐시의 옆 디렉터리)에 저장합니다. 이 캐시의 기본 상한은 512 MiB입니다. 오버레이가 시작할 때와 새로 쓴 양이 32 MiB 쌓일 때마다 정리가 돌아갑니다. 정리 과정에서 원본 PNG가 사라진 `.gcspr` 항목을 지우고 상한 안으로 들어올 때까지 가장 오래된 `.gcspr` 파일부터 지운 다음 빈 하위 디렉터리를 치웁니다. 디렉터리를 직접 지워도 필요할 때 다시 만들어지므로 괜찮습니다.

고화질 모드(`overlay-config.json`의 `"frameQuality": "hq"`)는 560×360 프레임을 `~/.cache/gemini-chan-tui/frames-hq/`에, 디코딩한 프레임을 `~/.cache/gemini-chan-tui/overlay-sprites-hq-v1/`에 따로 둡니다. `overlay-sprites-hq-v1/`에도 같은 512 MiB 상한과 정리 규칙이 적용됩니다. 프레임은 오버레이가 처음 고화질로 바뀔 때 추출하며 `gemini-chan extract-frames --hq`로 미리 받아 둘 수도 있습니다. TUI는 계속 `frames/`(392×252)를 쓰므로 고화질을 켜 두면 표준 프레임 캐시와 별도로 `frames-hq/`와 `overlay-sprites-hq-v1/`(최대 512 MiB) 공간을 더 씁니다.

설정 파일은 앱이 원자적으로 다시 쓰므로, 손으로 고칠 때는 TUI와 오버레이를 끈 상태에서 고치세요. 각 파일의 상세 계약은 [`docs/261208-1215-project_overview.md`](https://github.com/Lemnoideae/gemini-chan-tui/blob/dev/docs/261208-1215-project_overview.md)에 있습니다.

## 주요 설정 (`tui-config.json`)

| 키 | 값 | 기본값 |
| :--- | :--- | :--- |
| `weeklyQuotaSegmentMode` | `schedule`, `custom`, `off` | `schedule` |
| `weeklyQuotaDays` | `0`–`6` 배열 (`0`은 일요일) | `[1, 2, 3, 4, 5, 6, 0]` |
| `weeklyQuotaSegments` | `2`–`20` 정수 | `7` |
| `apiProvider` | `auto`, `gemini`, `claude` | `auto` |
| `apiPeriod` | `weekly`, `5h` | `weekly` |
| `characterMode` | `auto`, `gemini`, `claude` | `auto` |
| `defaultCharacter` | `gemini`, `claude` (`auto`에서 모델을 모를 때) | `gemini` |
| `claudeSkin` | `auto`, `default`, 스킨 ID (`characterId`가 `claude`인 팩) | `auto` |

프레임 캐시에서 Gemini-chan은 `<cache>/<동작>/`, Claude-chan은 `<cache>/_characters/claude/<동작>/`, 듀엣은 `<cache>/_duets/<장면>/`을 씁니다. 표준 화질로 전부 추출하면 약 590 MiB(2026-12-20 측정)입니다. 오버레이의 512 MiB 상한은 디코딩 캐시에 적용됩니다. 두 캐릭터의 모든 동작을 재생하면 상한을 넘을 수 있고 그때는 오래된 항목부터 지운 뒤 필요할 때 다시 디코딩합니다.

## 오버레이 설정 (`overlay-config.json`)

| 키 | 값 | 기본값 |
| :--- | :--- | :--- |
| `monitor` | `null`(자동), 또는 출력 커넥터 이름(`"DP-1"`, `"eDP-1"` 등) | `null` |

`monitor`는 오버레이를 띄울 모니터입니다. 이름은 `gemini-chan overlay --list-monitors`로 확인합니다. `"auto"`를 넣으면 `null`로 바뀌어 저장되고 앞뒤 공백은 지워집니다. 빈 문자열, 제어 문자가 든 값, 128바이트가 넘는 값은 무시합니다. 모니터를 바꿔도 `marginX`, `marginY`와 링 위치는 그대로 두며 작은 모니터에서는 표시할 때만 화면 안으로 보정합니다. 지정한 모니터가 연결돼 있지 않으면 값은 남겨 두고 남은 모니터에 임시로 표시하다가 다시 연결되면 돌아옵니다.

## 사용자 대사 (`custom-quotes.json`)

원본 플러그인과 같은 형식입니다. `states`의 키는 포즈(액션) ID이고 `ambient`는 대기 중 대사입니다. 최상위 `states`·`ambient`는 영어 대사에 더해지고 다른 언어는 `languages` 아래에 같은 모양으로 넣습니다. 이 프로젝트는 `languages.ko`(한국어)와 `languages["zh-TW"]`(중국어 번체)도 읽습니다.

```json
{
  "states": {
    "coffee": ["One espresso. Then we ship."]
  },
  "languages": {
    "ko": {
      "states": {
        "coffee": ["{name:아/야}, 에스프레소 한 잔만 하고 배포하자!"]
      }
    }
  }
}
```

실행 중에 파일이 바뀌면 다시 읽습니다. `{name:아/야}` 같은 호칭 템플릿은 [Language and Persona](https://github.com/Lemnoideae/gemini-chan-tui/wiki/Language-and-Persona)를 보세요.
