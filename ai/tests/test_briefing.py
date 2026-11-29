"""보좌관 브리핑 (#42): 템플릿이 결정적이고, 모든 숫자·지도 근거가 보고서에서 검증되며,
LLM 결과가 검사를 통과하지 못하면 템플릿으로 되돌린다."""

import copy
import json
from pathlib import Path

from dongne_ai.briefing import llm_briefing, template_briefing, verify
from dongne_ai.llm import llm_from_env

# ai/experiments/season_briefing.py --fixture 로 만든 실제 코어 결과 (봄 → 가로수·투수성 포장 → 여름)
FIX = json.loads((Path(__file__).parent / "fixtures" / "season_briefing.json").read_text(encoding="utf-8"))
B, A, O = FIX["before"], FIX["after"], FIX["outcomes"]


def test_template_is_deterministic_and_verified():
    b1 = template_briefing(B, A, O)
    b2 = template_briefing(copy.deepcopy(B), copy.deepcopy(A), copy.deepcopy(O))
    assert b1 == b2
    assert json.dumps(b1, ensure_ascii=False) == json.dumps(b2, ensure_ascii=False)
    assert verify(b1, B, A, O) == []
    topics = [it["topic"] for it in b1["items"]]
    assert topics == ["traffic", "budget", "policy", "heat", "flood"]
    flood = b1["items"][-1]
    assert flood["refs"]["edges"] == A["climate"]["flood_events"][0]["flood"]["closed_edge_ids"]
    assert all(it["facts"] for it in b1["items"])


def test_without_before_and_without_climate():
    a = copy.deepcopy(A)
    a.pop("climate")
    b = template_briefing(None, a)
    assert [it["topic"] for it in b["items"]] == ["traffic", "budget"]
    assert verify(b, None, a) == []


def test_tampered_numbers_and_refs_are_caught():
    b = template_briefing(B, A, O)
    bad = copy.deepcopy(b)
    bad["items"][0]["text"] += " 내년에는 12.5% 줄어듭니다."
    assert any("12.5" in p for p in verify(bad, B, A, O))
    bad = copy.deepcopy(b)
    bad["items"][1]["facts"][0]["value"] *= 1.01
    assert verify(bad, B, A, O)
    bad = copy.deepcopy(b)
    bad["items"][4]["refs"]["edges"].append(999_999)
    assert any("999999" in p for p in verify(bad, B, A, O))
    # 보고서 쪽이 바뀌면(다른 계절과 짝지으면) 기존 브리핑은 통과하지 못함
    other = copy.deepcopy(A)
    other["mean_commute_s"] += 3.0
    assert verify(b, B, other, O)


class _GoodLLM:
    """숫자는 그대로 두고 문장만 바꾸는 가짜 LLM."""

    def complete(self, system: str, prompt: str) -> str:
        items = json.loads(prompt)["items"]
        return json.dumps({"texts": ["시장님, " + it["text"] for it in items]}, ensure_ascii=False)


class _LyingLLM:
    """숫자를 지어내는 가짜 LLM."""

    def complete(self, system: str, prompt: str) -> str:
        items = json.loads(prompt)["items"]
        return json.dumps({"texts": [it["text"] + " 사망자는 3명입니다." for it in items]}, ensure_ascii=False)


class _BrokenLLM:
    def complete(self, system: str, prompt: str) -> str:
        return "죄송합니다"


def test_llm_rewrite_is_checked():
    good = llm_briefing(_GoodLLM(), B, A, O)
    assert good["source"] == "llm" and good["items"][0]["text"].startswith("시장님, ")
    assert verify(good, B, A, O) == []
    lie = llm_briefing(_LyingLLM(), B, A, O)
    assert lie == template_briefing(B, A, O) | {"llm_rejected": "LLM 응답 검증 실패"}
    broken = llm_briefing(_BrokenLLM(), B, A, O)
    assert broken["source"] == "template" and broken["llm_rejected"]


def test_llm_only_with_key(monkeypatch):
    monkeypatch.delenv("ANTHROPIC_API_KEY", raising=False)
    assert llm_from_env() is None


def test_llm_provider_failure_returns_template():
    class FailingLLM:
        calls = 0

        def complete(self, system, prompt):
            self.calls += 1
            raise TimeoutError("private provider detail")

    model = FailingLLM()
    result = llm_briefing(model, B, A, O)
    assert model.calls == 1
    assert result == template_briefing(B, A, O) | {"llm_rejected": "LLM 호출 실패"}
    assert "private provider detail" not in json.dumps(result, ensure_ascii=False)
    assert verify(result, B, A, O) == []


def test_llm_rejects_non_text_and_blank_items():
    class BadOutputLLM:
        def __init__(self, invalid):
            self.invalid = invalid

        def complete(self, system, prompt):
            items = json.loads(prompt)["items"]
            texts = [it["text"] for it in items]
            texts[0] = self.invalid
            return json.dumps({"texts": texts}, ensure_ascii=False)

    expected = template_briefing(B, A, O) | {
        "llm_rejected": "항목이 비어 있거나 문자열이 아님"
    }
    for invalid in (None, 123, {}, "", "   "):
        result = llm_briefing(BadOutputLLM(invalid), B, A, O)
        assert result == expected
        assert verify(result, B, A, O) == []


def test_llm_rejects_non_string_raw_response():
    class NonStringLLM:
        def complete(self, system, prompt):
            return {"texts": []}

    result = llm_briefing(NonStringLLM(), B, A, O)
    assert result == template_briefing(B, A, O) | {"llm_rejected": "응답이 문자열이 아님"}
    assert verify(result, B, A, O) == []
