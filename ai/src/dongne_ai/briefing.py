"""시장 보좌관 계절 브리핑 (2단계 #42).

계절 보고서 두 개(직전 계절 `before`, 이번 계절 `after`, `Simulation.run_season()`의 dict)와
이번 계절에 적용된 명령 결과(`outcomes`)를 비교해 "무엇이 바뀌었고 왜"를 지도 근거(셀·도로 ID)와 함께
설명하는 브리핑 dict를 만든다. 형식: schema/briefings/README.md

- 규칙 기반 템플릿(`template_briefing`)이 기본이고 결정적이다. 같은 입력이면 같은 출력.
- 브리핑의 문장에 나오는 숫자는 모두 `facts`에 있고, 각 fact는 보고서의 값을 가리킨다.
  `verify`가 이를 검사한다(환각 검사). 계산한 값(차이 등)은 `derived`로 표시하고 다시 계산해 맞춘다.
- LLM(`llm_briefing`)은 문장만 다듬는다. 결과가 `verify`를 통과하지 못하면 템플릿으로 되돌린다.
  LLM은 틱 밖에서만 부른다(architecture.md 원칙 3).
"""

from __future__ import annotations

import json
import re
from typing import Any

from .llm import LLM

FORMAT_VERSION = 0
SEASON_NAMES = ["봄", "여름", "가을", "겨울"]


def get(report: dict, path: str) -> Any:
    """`a.b.0.c` 형식 경로로 값을 꺼낸다."""
    cur: Any = report
    for part in path.split("."):
        cur = cur[int(part)] if isinstance(cur, list) else cur[part]
    return cur


def fmt(value: float, digits: int, grouping: bool = True) -> str:
    """문장에 쓰는 숫자 형식 (천 단위 쉼표, 소수 `digits`자리). 연도 등은 grouping=False."""
    return f"{value:,.{digits}f}" if grouping else f"{value:.{digits}f}"


class _Facts:
    """문장에 쓴 숫자와 그 출처를 모은다."""

    def __init__(self, reports: dict[str, dict]):
        self.reports = reports
        self.items: list[dict] = []

    def ref(self, src: str, path: str, digits: int = 0, scale: float = 1.0, unit: str = "",
            grouping: bool = True) -> str:
        value = get(self.reports[src], path)
        shown = fmt(value * scale, digits, grouping)
        self.items.append({"source": src, "path": path, "value": value, "scale": scale,
                           "digits": digits, "grouping": grouping, "shown": shown, "unit": unit})
        return shown

    def derived(self, expr: str, value: float, digits: int = 0, unit: str = "") -> str:
        """다른 fact에서 계산한 값. `expr`은 "after:a.b - before:a.b" 같은 식."""
        shown = fmt(value, digits)
        self.items.append({"derived": expr, "value": value, "digits": digits, "shown": shown, "unit": unit})
        return shown


def _eval_expr(expr: str, reports: dict[str, dict]) -> float:
    """`src:path (+|-|/) src:path ...`를 왼쪽부터 계산한다 (`/`는 비율 −1, 백분율)."""
    tokens = expr.split()
    total = float(_term(tokens[0], reports))
    for op, term in zip(tokens[1::2], tokens[2::2]):
        v = float(_term(term, reports))
        if op == "+":
            total += v
        elif op == "-":
            total -= v
        elif op == "%":
            total = (total / v - 1.0) * 100.0 if v else 0.0
        else:
            raise ValueError(f"모르는 연산 {op}")
    return total


def _term(term: str, reports: dict[str, dict]) -> Any:
    src, path = term.split(":", 1)
    return get(reports[src], path)


def _season_label(f: _Facts, r: dict) -> str:
    c = r.get("climate") or {}
    soy = c.get("season_of_year", r["season"] % 4)
    if "year" in c:
        return f"{f.ref('after', 'climate.year', unit='년', grouping=False)}년 {SEASON_NAMES[soy]}"
    return f"이번 {SEASON_NAMES[soy]}"


def template_briefing(before: dict | None, after: dict, outcomes: list[dict] | None = None) -> dict:
    """규칙 기반 브리핑. `before`가 없으면 이번 계절 값만 말한다."""
    reports: dict[str, dict] = {"after": after}
    if before is not None:
        reports["before"] = before
    reports["outcomes"] = {"items": outcomes or []}
    f = _Facts(reports)
    items: list[dict] = []

    def item(topic: str, text: str, refs: dict | None = None, start: int = 0) -> None:
        items.append({"topic": topic, "text": text, "refs": refs or {}, "facts": f.items[start:]})

    # 1. 교통
    s = len(f.items)
    now = f.ref("after", "mean_commute_s", 1, unit="초")
    trips = f.ref("after", "total_trips", unit="통행")
    text = f"{_season_label(f, after)} 평균 통근 시간은 {now}초, 계절 통행은 {trips}건입니다."
    if before is not None:
        prev = f.ref("before", "mean_commute_s", 1, unit="초")
        d = after["mean_commute_s"] - before["mean_commute_s"]
        if abs(d) < 0.05:
            text += f" 직전 계절({prev}초)과 거의 같습니다."
        else:
            expr = ("after:mean_commute_s - before:mean_commute_s" if d > 0
                    else "before:mean_commute_s - after:mean_commute_s")
            dd = f.derived(expr, abs(d), 1, "초")
            text += f" 직전 계절 {prev}초보다 {dd}초 {'늘었' if d > 0 else '줄었'}습니다."
    item("traffic", text, start=s)

    # 2. 재정
    s = len(f.items)
    b = after["budget"]
    tax = f.ref("after", "budget.property_tax", 1, 1e-8, "억 원")
    upkeep = f.ref("after", "budget.road_upkeep", 1, 1e-8, "억 원")
    text = f"재산세 {tax}억 원, 도로 유지비 {upkeep}억 원"
    if b["policy_cost"] > 0:
        pc = f.ref("after", "budget.policy_cost", 1, 1e-8, "억 원")
        text += f", 정책 비용 {pc}억 원"
    bal = f.ref("after", "budget.balance", 1, 1e-8, "억 원")
    debt = f.ref("after", "budget.debt_after", 1, 1e-8, "억 원")
    text += f"으로 이번 계절 수지는 {bal}억 원, 누적 부채는 {debt}억 원입니다."
    item("budget", text, start=s)

    # 3. 정책 (이번 계절에 적용된 명령)
    applied = [(i, o) for i, o in enumerate(outcomes or []) if o["result"]["status"] == "applied"
               and o.get("command", {}).get("type") in POLICY_NAMES]
    if applied:
        s = len(f.items)
        parts = []
        for i, o in applied:
            name = POLICY_NAMES[o["command"]["type"]]
            cells = f.ref("outcomes", f"items.{i}.result.cells", unit="셀")
            cost = f.ref("outcomes", f"items.{i}.result.cost", 1, 1e-8, "억 원")
            parts.append(f"{name} {cells}셀({cost}억 원)")
        item("policy", "이번 계절 시행한 정책: " + ", ".join(parts) + ".", start=s)

    # 4. 폭염
    c = after.get("climate") or {}
    for k, ev in enumerate(c.get("heat_events") or []):
        s = len(f.items)
        p = f"climate.heat_events.{k}.heat"
        tmax = f.ref("after", f"{p}.tmax_c", 1, unit="°C")
        mx = f.ref("after", f"{p}.max_c", 1, unit="°C")
        exp = f.ref("after", f"{p}.exposed_residents", unit="명")
        burden = f.ref("after", f"{p}.heat_burden", unit="명·°C")
        hottest = ev["heat"].get("hottest_cells") or []
        text = (f"'{ev['name']}'(최고 {tmax}°C)에는 가장 더운 셀이 {mx}°C까지 올랐고, "
                f"기준(33°C)을 넘는 셀에 사는 주민은 {exp}명, 열 부담은 {burden}명·°C였습니다.")
        if hottest:
            text += " 가장 더운 셀은 지도 근거에 표시했습니다."
        item("heat", text, {"cells": [[r, cc] for r, cc, _ in hottest]}, start=s)
        if before is not None:
            _heat_change(f, items, before, k, ev)

    # 5. 침수
    for k, ev in enumerate(c.get("flood_events") or []):
        s = len(f.items)
        p = f"climate.flood_events.{k}"
        rain = f.ref("after", f"{p}.flood.rain_total_mm", unit="mm")
        depth = f.ref("after", f"{p}.flood.max_depth_m", 2, unit="m")
        closed = f.ref("after", f"{p}.flood.closed_edges", unit="개")
        hours = f.ref("after", f"{p}.closed_edge_hours", unit="엣지·시간")
        mean = f.ref("after", f"{p}.day.mean_travel_s", 1, unit="초")
        rep = f.ref("after", "representative.mean_travel_s", 1, unit="초")
        d = ev["day"]["mean_travel_s"] - after["representative"]["mean_travel_s"]
        if abs(d) < 0.5:
            tail = f"그날 평균 통행 시간은 {mean}초로 평소({rep}초)와 비슷했습니다."
        else:
            expr = (f"after:{p}.day.mean_travel_s - after:representative.mean_travel_s" if d > 0
                    else f"after:representative.mean_travel_s - after:{p}.day.mean_travel_s")
            dd = f.derived(expr, abs(d), 1, "초")
            tail = f"그날 평균 통행 시간은 {mean}초로 평소 {rep}초보다 {dd}초 {'길었' if d > 0 else '짧았'}습니다."
        text = (f"'{ev['name']}'(비 {rain}mm)에 가장 깊은 곳은 {depth}m까지 잠겼고, "
                f"도로 {closed}개가 막혔습니다(합계 {hours}엣지·시간). " + tail)
        refs = {"edges": ev["flood"].get("closed_edge_ids") or [],
                "cells": [[r, cc] for r, cc, _ in ev["flood"].get("deepest_cells") or []]}
        item("flood", text, refs, start=s)

    return {
        "format_version": FORMAT_VERSION,
        "season": after["season"],
        "source": "template",
        "items": items,
    }


def _heat_change(f: _Facts, items: list[dict], before: dict, k: int, ev: dict) -> None:
    """직전 계절에 같은 이름의 폭염 사건이 있으면 열 부담 변화를 말한다."""
    prev = (before.get("climate") or {}).get("heat_events") or []
    for j, pe in enumerate(prev):
        if pe["name"] != ev["name"]:
            continue
        s = len(f.items)
        a = f"after:climate.heat_events.{k}.heat.heat_burden"
        b = f"before:climate.heat_events.{j}.heat.heat_burden"
        pct = f.derived(f"{a} % {b}", _eval_expr(f"{a} % {b}", f.reports), 1, "%")
        items.append({"topic": "heat", "text": f"같은 사건의 열 부담은 직전 계절보다 {pct}% 달라졌습니다.",
                      "refs": {}, "facts": f.items[s:]})


POLICY_NAMES = {
    "plant_trees": "가로수",
    "pocket_park": "포켓 공원",
    "permeable_paving": "투수성 포장",
}

_NUM = re.compile(r"-?\d[\d,]*(?:\.\d+)?")


def verify(briefing: dict, before: dict | None, after: dict, outcomes: list[dict] | None = None) -> list[str]:
    """환각 검사. 문제 목록을 돌려준다(빈 목록이면 통과).

    1. 각 fact의 값이 보고서의 그 경로 값과 같다(계산 fact는 다시 계산해 같다).
    2. 각 fact의 `shown`이 값을 형식대로 쓴 것이다.
    3. 문장의 모든 숫자가 그 항목 fact의 `shown` 중 하나다(33°C 같은 고정 기준값은 예외 목록).
    4. 지도 근거의 셀·엣지가 보고서에 있는 것이다.
    """
    reports: dict[str, dict] = {"after": after, "outcomes": {"items": outcomes or []}}
    if before is not None:
        reports["before"] = before
    problems: list[str] = []
    for n, it in enumerate(briefing.get("items", [])):
        shown = set()
        for fact in it.get("facts", []):
            try:
                if "derived" in fact:
                    real = _eval_expr(fact["derived"], reports)
                    scale = 1.0
                else:
                    real = get(reports[fact["source"]], fact["path"])
                    scale = fact.get("scale", 1.0)
            except (KeyError, IndexError, ValueError, TypeError) as e:
                problems.append(f"항목 {n}: 없는 경로 {fact}: {e}")
                continue
            if abs(float(real) - float(fact["value"])) > 1e-9 * max(1.0, abs(float(real))):
                problems.append(f"항목 {n}: {fact.get('path', fact.get('derived'))} 값 {fact['value']} ≠ {real}")
            if fmt(float(real) * scale, fact["digits"], fact.get("grouping", True)) != fact["shown"]:
                problems.append(f"항목 {n}: 표시값 {fact['shown']}이 {real}와 다름")
            shown.add(fact["shown"])
        for num in _NUM.findall(it.get("text", "")):
            if num not in shown and num not in FIXED_NUMBERS:
                problems.append(f"항목 {n}: 근거 없는 숫자 '{num}' — {it['text']}")
        problems += _check_refs(n, it.get("refs", {}), after)
    return problems


# 문장에 쓰지만 보고서 값이 아닌 고정 숫자 (폭염 노출 기준 33 °C, heat.rs HeatParams.threshold_c)
FIXED_NUMBERS = {"33"}


def _check_refs(n: int, refs: dict, after: dict) -> list[str]:
    c = after.get("climate") or {}
    edges: set[int] = set()
    cells: set[tuple[int, int]] = set()
    for ev in c.get("flood_events") or []:
        edges.update(ev["flood"].get("closed_edge_ids") or [])
        cells.update((r, cc) for r, cc, _ in ev["flood"].get("deepest_cells") or [])
    for ev in c.get("heat_events") or []:
        cells.update((r, cc) for r, cc, _ in ev["heat"].get("hottest_cells") or [])
    out = [f"항목 {n}: 보고서에 없는 엣지 {e}" for e in refs.get("edges", []) if e not in edges]
    out += [f"항목 {n}: 보고서에 없는 셀 {rc}" for rc in refs.get("cells", []) if tuple(rc) not in cells]
    return out


SYSTEM = (
    "너는 한국 동네 시뮬레이션 게임의 시장 보좌관이다. 주어진 브리핑 항목의 문장을 시장에게 말하듯 "
    "자연스러운 한국어로 다듬어라. 규칙: 숫자는 각 항목의 facts에 있는 shown 값만 그대로 쓴다(새 숫자, "
    "반올림 변경, 단위 환산 금지). 원인을 지어내지 말고 문장과 facts에 있는 사실만 쓴다. 항목 수와 순서, "
    "topic은 바꾸지 않는다. 응답은 {\"texts\": [항목별 문장, ...]} JSON 하나만."
)


def llm_briefing(llm: LLM, before: dict | None, after: dict, outcomes: list[dict] | None = None) -> dict:
    """LLM이 템플릿 문장을 다듬은 브리핑. 검사를 통과하지 못하면 템플릿을 그대로 돌려준다."""
    base = template_briefing(before, after, outcomes)
    prompt = json.dumps({"items": [{"topic": it["topic"], "text": it["text"],
                                    "facts": [x["shown"] + x["unit"] for x in it["facts"]]}
                                   for it in base["items"]]}, ensure_ascii=False)
    # 공급사 예외에는 민감한 정보가 포함될 수 있어 원문을 노출하지 않는다.
    try:
        raw = llm.complete(SYSTEM, prompt)
    except Exception:
        return base | {"llm_rejected": "LLM 호출 실패"}
    if not isinstance(raw, str):
        return base | {"llm_rejected": "응답이 문자열이 아님"}
    try:
        texts = json.loads(_json_part(raw))["texts"]
    except (ValueError, KeyError, TypeError):
        return base | {"llm_rejected": "JSON 형식이 아님"}
    if not isinstance(texts, list) or len(texts) != len(base["items"]):
        return base | {"llm_rejected": "항목 수가 다름"}
    if any(not isinstance(t, str) or not t.strip() for t in texts):
        return base | {"llm_rejected": "항목이 비어 있거나 문자열이 아님"}
    out = base | {"source": "llm", "items": [it | {"text": t} for it, t in zip(base["items"], texts)]}
    if verify(out, before, after, outcomes):
        return base | {"llm_rejected": "LLM 응답 검증 실패"}
    return out


def _json_part(text: str) -> str:
    """응답에서 첫 JSON 객체 부분."""
    i, j = text.find("{"), text.rfind("}")
    return text[i : j + 1] if i >= 0 and j > i else text
