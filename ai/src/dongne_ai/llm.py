"""LLM 공급사 어댑터 인터페이스.

클라우드 API와 로컬 모델을 같은 인터페이스로 다룬다.
API 키는 환경변수로만 받고 저장소에 커밋하지 않는다.
LLM은 시뮬레이션 틱 안에서 호출하지 않는다.
"""

from __future__ import annotations

import os
from dataclasses import dataclass
from threading import Lock
from typing import Literal, Protocol

LLMMode = Literal["template", "polish", "deep"]

_POLISH_MAX_TOKENS = 1024
_DEEP_MAX_TOKENS = 2048
_TIMEOUT_SECONDS = 15
_MAX_TOKENS_LIMIT = 8192
_TIMEOUT_LIMIT = 60


class LLM(Protocol):
    def complete(self, system: str, prompt: str) -> str: ...


class EchoLLM:
    """테스트용 가짜 LLM. 프롬프트를 그대로 돌려준다."""

    def complete(self, system: str, prompt: str) -> str:
        return prompt


@dataclass(frozen=True)
class LLMUsage:
    """공급사가 보고한 토큰 수와 요청 수의 누적값."""

    requests: int = 0
    requests_without_usage: int = 0
    reported_input_tokens: int = 0
    reported_output_tokens: int = 0


class AnthropicLLM:
    """Claude API에 요청을 한 번 보내고 공급사가 보고한 사용량을 집계한다."""

    def __init__(self, model: str, max_tokens: int = _POLISH_MAX_TOKENS, *,
                 timeout_seconds: int = _TIMEOUT_SECONDS):
        if not isinstance(model, str) or not model.strip():
            raise ValueError("모델 이름이 비어 있음")
        if type(max_tokens) is not int or not 1 <= max_tokens <= _MAX_TOKENS_LIMIT:
            raise ValueError("출력 토큰 한도가 범위를 벗어남")
        if type(timeout_seconds) is not int or not 1 <= timeout_seconds <= _TIMEOUT_LIMIT:
            raise ValueError("요청 제한 시간이 범위를 벗어남")
        import anthropic

        self.client = anthropic.Anthropic(timeout=timeout_seconds, max_retries=0)
        self.model = model
        self.max_tokens = max_tokens
        self._usage = LLMUsage()
        self._usage_lock = Lock()

    @property
    def usage(self) -> LLMUsage:
        return self._usage

    def complete(self, system: str, prompt: str) -> str:
        reported = None
        try:
            response = self.client.messages.create(
                model=self.model,
                max_tokens=self.max_tokens,
                system=system,
                messages=[{"role": "user", "content": prompt}],
            )
            reported = getattr(response, "usage", None)
        finally:
            input_tokens = getattr(reported, "input_tokens", None)
            output_tokens = getattr(reported, "output_tokens", None)
            has_input = type(input_tokens) is int and input_tokens >= 0
            has_output = type(output_tokens) is int and output_tokens >= 0
            with self._usage_lock:
                usage = self._usage
                self._usage = LLMUsage(
                    requests=usage.requests + 1,
                    requests_without_usage=usage.requests_without_usage + int(not (has_input and has_output)),
                    reported_input_tokens=usage.reported_input_tokens + (input_tokens if has_input else 0),
                    reported_output_tokens=usage.reported_output_tokens + (output_tokens if has_output else 0),
                )
        if response.stop_reason != "end_turn":
            return ""
        return "".join(b.text for b in response.content if b.type == "text")


def llm_from_env(mode: LLMMode = "polish") -> AnthropicLLM | None:
    """모드에 지정된 모델과 요청 설정으로 어댑터를 만들거나 템플릿을 사용한다."""
    if mode not in ("polish", "deep") or not os.getenv("ANTHROPIC_API_KEY", "").strip():
        return None
    if mode == "deep":
        model_var = "DONGNE_LLM_DEEP_MODEL"
        tokens_var = "DONGNE_LLM_DEEP_MAX_TOKENS"
        default_tokens = _DEEP_MAX_TOKENS
    else:
        model_var = "DONGNE_LLM_MODEL"
        tokens_var = "DONGNE_LLM_MAX_TOKENS"
        default_tokens = _POLISH_MAX_TOKENS
    model = os.getenv(model_var, "").strip()
    if not model:
        return None

    try:
        max_tokens = int(os.getenv(tokens_var, str(default_tokens)))
        timeout_seconds = int(os.getenv("DONGNE_LLM_TIMEOUT_SECONDS", str(_TIMEOUT_SECONDS)))
        return AnthropicLLM(model, max_tokens=max_tokens, timeout_seconds=timeout_seconds)
    except (ValueError, ImportError):
        return None
