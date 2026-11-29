import json
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

from dongne_ai.briefing import llm_briefing, template_briefing, verify
from dongne_ai.llm import AnthropicLLM, EchoLLM, LLMUsage, llm_from_env


def test_echo():
    assert EchoLLM().complete("sys", "안녕") == "안녕"


@pytest.fixture
def sdk(monkeypatch):
    calls = {"clients": [], "requests": [], "responses": []}

    class Client:
        def __init__(self, **kwargs):
            calls["clients"].append(kwargs)
            self.messages = self

        def create(self, **kwargs):
            calls["requests"].append(kwargs)
            result = calls["responses"].pop(0)
            if isinstance(result, Exception):
                raise result
            return result

    monkeypatch.setitem(sys.modules, "anthropic", SimpleNamespace(Anthropic=Client))
    for key in ("ANTHROPIC_API_KEY", "DONGNE_LLM_MODEL", "DONGNE_LLM_DEEP_MODEL",
                "DONGNE_LLM_MAX_TOKENS", "DONGNE_LLM_DEEP_MAX_TOKENS",
                "DONGNE_LLM_TIMEOUT_SECONDS"):
        monkeypatch.delenv(key, raising=False)
    return calls


def response(text="hello", stop="end_turn", usage=None):
    return SimpleNamespace(stop_reason=stop, content=[SimpleNamespace(type="text", text=text)], usage=usage)


def test_routes_and_defaults(sdk, monkeypatch):
    monkeypatch.setenv("ANTHROPIC_API_KEY", "test-key")
    assert llm_from_env("template") is None
    assert llm_from_env("deep") is None
    assert llm_from_env() is None
    assert sdk["clients"] == []
    monkeypatch.setenv("DONGNE_LLM_MODEL", "polish-model")
    monkeypatch.setenv("DONGNE_LLM_DEEP_MODEL", "deep-model")
    polish, deep = llm_from_env("polish"), llm_from_env("deep")
    assert (polish.model, polish.max_tokens) == ("polish-model", 1024)
    assert (deep.model, deep.max_tokens) == ("deep-model", 2048)
    assert sdk["clients"] == [{"timeout": 15, "max_retries": 0}] * 2


def test_request_is_single_standard_call(sdk, monkeypatch):
    monkeypatch.setenv("ANTHROPIC_API_KEY", "test-key")
    monkeypatch.setenv("DONGNE_LLM_MODEL", "model")
    monkeypatch.setenv("DONGNE_LLM_MAX_TOKENS", "8192")
    monkeypatch.setenv("DONGNE_LLM_TIMEOUT_SECONDS", "60")
    llm = llm_from_env()
    sdk["responses"].append(response())
    assert llm.complete("system", "prompt") == "hello"
    assert sdk["clients"] == [{"timeout": 60, "max_retries": 0}]
    assert sdk["requests"] == [{"model": llm.model, "max_tokens": 8192, "system": "system",
                                "messages": [{"role": "user", "content": "prompt"}]}]


@pytest.mark.parametrize("name,value", [
    ("DONGNE_LLM_MAX_TOKENS", "0"), ("DONGNE_LLM_MAX_TOKENS", "8193"),
    ("DONGNE_LLM_MAX_TOKENS", "1.5"), ("DONGNE_LLM_MAX_TOKENS", ""),
    ("DONGNE_LLM_TIMEOUT_SECONDS", "0"), ("DONGNE_LLM_TIMEOUT_SECONDS", "61"),
    ("DONGNE_LLM_TIMEOUT_SECONDS", "bad"),
])
def test_invalid_polish_configuration_never_constructs_provider(sdk, monkeypatch, name, value):
    monkeypatch.setenv("ANTHROPIC_API_KEY", "test-key")
    monkeypatch.setenv("DONGNE_LLM_MODEL", "model")
    monkeypatch.setenv(name, value)
    assert llm_from_env("polish") is None
    assert sdk["clients"] == sdk["requests"] == []


@pytest.mark.parametrize("value", ["0", "8193", "bad", ""])
def test_invalid_deep_budget_never_constructs_provider(sdk, monkeypatch, value):
    monkeypatch.setenv("ANTHROPIC_API_KEY", "test-key")
    monkeypatch.setenv("DONGNE_LLM_DEEP_MODEL", "deep")
    monkeypatch.setenv("DONGNE_LLM_DEEP_MAX_TOKENS", value)
    assert llm_from_env("deep") is None
    assert sdk["clients"] == []


def test_missing_sdk_returns_none(sdk, monkeypatch):
    monkeypatch.setenv("ANTHROPIC_API_KEY", "test-key")
    monkeypatch.setenv("DONGNE_LLM_MODEL", "model")
    monkeypatch.setitem(sys.modules, "anthropic", None)
    assert llm_from_env() is None


@pytest.mark.parametrize("stop", ["refusal", "max_tokens", "model_context_window_exceeded", "other", None])
def test_only_end_turn_returns_text(sdk, stop):
    llm = AnthropicLLM("model")
    sdk["responses"].append(response(stop=stop, usage=SimpleNamespace(input_tokens=5, output_tokens=2)))
    assert llm.complete("s", "p") == ""
    assert len(sdk["requests"]) == 1
    assert llm.usage.reported_input_tokens == 5
    assert llm.usage.reported_output_tokens == 2


def test_usage_counts_partial_invalid_zero_and_errors(sdk):
    llm = AnthropicLLM("model")
    sdk["responses"].extend([
        response(usage=SimpleNamespace(input_tokens=0, output_tokens=4)),
        response(usage=SimpleNamespace(input_tokens=3)),
        response(usage=SimpleNamespace(input_tokens=-1, output_tokens=2)),
        response(usage=None),
        TimeoutError("private"),
    ])
    initial = llm.usage
    for _ in range(4):
        assert llm.complete("s", "p") == "hello"
    with pytest.raises(TimeoutError):
        llm.complete("s", "p")
    assert initial == LLMUsage()
    assert llm.usage == LLMUsage(requests=5, requests_without_usage=4,
                                 reported_input_tokens=3, reported_output_tokens=6)
    assert len(sdk["requests"]) == 5


def test_parseable_truncated_response_uses_template(sdk):
    fixture = json.loads((Path(__file__).parent / "fixtures" / "season_briefing.json").read_text(encoding="utf-8"))
    before, after, outcomes = fixture["before"], fixture["after"], fixture["outcomes"]
    template = template_briefing(before, after, outcomes)
    text = json.dumps({"texts": [item["text"] for item in template["items"]]}, ensure_ascii=False)
    sdk["responses"].append(response(text, "max_tokens", SimpleNamespace(input_tokens=1, output_tokens=1)))
    result = llm_briefing(AnthropicLLM("model"), before, after, outcomes)
    assert result == template | {"llm_rejected": "JSON 형식이 아님"}
    assert verify(result, before, after, outcomes) == []
    assert len(sdk["requests"]) == 1
