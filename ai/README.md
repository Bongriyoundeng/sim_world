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
