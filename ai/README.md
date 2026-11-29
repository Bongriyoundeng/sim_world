# ai/ — AI 시뮬레이션 (Python)

| 모듈 | 역할 |
| --- | --- |
| `personas` | 대표 페르소나 수백 명의 생활 패턴 템플릿 생성 → `schema/personas` |
| `advisor`, `news` | 도시 통계를 읽고 시장 보좌관 설명·뉴스 생성 |
| `briefing` | 계절 보고서 두 개 → 근거(셀·도로·수치)를 단 보좌관 브리핑, 환각 검사 → `schema/briefings` |
| `llm` | 공급사 어댑터 (Claude API는 선택 의존성 `llm` + `ANTHROPIC_API_KEY`) |
| `experiments/` | 화면 없이 코어를 돌리는 실험 스크립트 |
| `prompts/` | 프롬프트 템플릿 |

원칙: LLM은 틱 밖에서만 부르고, 코어는 그 결과 파일만 읽습니다. API 키는 환경변수로만 받습니다.

```sh
cd ai && uv run pytest
```

## 계절 브리핑 모델 설정

`ai/experiments/season_briefing.py`는 기본적으로 템플릿으로 브리핑을 만듭니다.
PyO3 실험 환경에 `llm` 선택 의존성을 설치하고 `ANTHROPIC_API_KEY`와 해당 모드의 모델을 설정하면 LLM을 호출할 수 있습니다.
저장소 루트에서 다음 명령으로 Windows 실험 환경에 선택 의존성을 설치합니다.

```sh
uv pip install --python core/crates/py/.venv/Scripts/python.exe "./ai[llm]"
```

| 실행 옵션 | 모델 환경변수 | 최대 출력 토큰 환경변수 | 기본값 |
| --- | --- | --- | --- |
| 기본 또는 `--llm-mode template` | 없음 | 없음 | 호출 0회 |
| `--llm` 또는 `--llm-mode polish` | `DONGNE_LLM_MODEL` | `DONGNE_LLM_MAX_TOKENS` | 1,024 토큰 |
| `--llm-mode deep` | `DONGNE_LLM_DEEP_MODEL` | `DONGNE_LLM_DEEP_MAX_TOKENS` | 2,048 토큰 |

최대 출력은 1~8,192 정수로 설정합니다. 모델 ID는 사용하는 Anthropic 환경에서 활성화된 값을 지정합니다.
`DONGNE_LLM_TIMEOUT_SECONDS`는 SDK 요청 타임아웃을 초 단위 정수로 설정합니다. 기본값은 15초, 허용 범위는 1~60초입니다.
각 브리핑은 공급사 요청을 최대 한 번 보냅니다. 설정 누락, 호출 오류, 응답 잘림, 검증 실패 시 템플릿을 사용합니다.

`--llm-usage`를 추가하면 요청 수와 공급사가 보고한 입출력 토큰 합계를 표준 오류에 JSON으로 출력합니다.
`requests_without_usage`는 입출력 중 하나라도 보고되지 않은 요청 수입니다. 토큰 합계는 보고된 값만 누적하므로 전체 사용량이 알려지지 않은 경우에도 0일 수 있습니다.
