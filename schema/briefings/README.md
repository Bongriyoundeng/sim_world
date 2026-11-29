# briefings

시장 보좌관의 계절 브리핑입니다(2단계 #42). 만드는 코드는 `ai/src/dongne_ai/briefing.py`, 예시 입력은 `ai/tests/fixtures/season_briefing.json`(실제 코어 결과)입니다.

```json
{
  "format_version": 0,
  "season": 1,
  "source": "template",
  "items": [
    {
      "topic": "flood",
      "text": "'여름 집중호우 (가정 시계열)'(비 176mm)에 가장 깊은 곳은 0.43m까지 잠겼고, …",
      "refs": { "edges": [580, 642], "cells": [[35, 46], [22, 44]] },
      "facts": [
        { "source": "after", "path": "climate.flood_events.0.flood.max_depth_m", "value": 0.4306,
          "scale": 1.0, "digits": 2, "grouping": true, "shown": "0.43", "unit": "m" }
      ]
    }
  ]
}
```

| 필드 | 뜻 |
| --- | --- |
| `source` | `template`(규칙 기반) 또는 `llm`(LLM이 문장을 다듬고 검사를 통과함). LLM 결과가 검사에 떨어지면 `template`이고 `llm_rejected`에 이유 |
| `items[].topic` | `traffic`·`budget`·`policy`·`heat`·`flood` |
| `items[].text` | 시장에게 하는 말. 숫자는 모두 같은 항목 `facts`의 `shown`이어야 함(폭염 기준 33만 예외) |
| `items[].refs` | 지도 근거: `edges`(도로 엣지 번호), `cells`(`[행, 열]`, 행 0 = 북쪽). 보고서에 있는 것만 |
| `items[].facts` | 문장의 숫자마다 출처. `source`는 `before`·`after`(계절 보고서)·`outcomes`(명령 결과), `path`는 점으로 이은 경로. 계산값은 `derived`(예: `"after:mean_commute_s - before:mean_commute_s"`, `%`는 비율 변화) |

규칙: `verify(briefing, before, after, outcomes)`가 빈 목록을 돌려줘야 화면에 냅니다 — 값이 보고서와 같은지, 표시값이 형식대로인지, 문장에 근거 없는 숫자가 없는지, 지도 근거가 보고서에 있는지 검사합니다. LLM은 틱 밖에서만, `ANTHROPIC_API_KEY`가 있을 때만 씁니다.
