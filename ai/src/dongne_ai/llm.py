"""LLM 공급사 어댑터 인터페이스.

클라우드 API와 로컬 모델을 같은 인터페이스로 다룬다.
API 키는 환경변수로만 받고 저장소에 커밋하지 않는다.
LLM은 시뮬레이션 틱 안에서 호출하지 않는다.
"""

from __future__ import annotations

from typing import Protocol


class LLM(Protocol):
    def complete(self, system: str, prompt: str) -> str: ...


class EchoLLM:
    """테스트용 가짜 LLM. 프롬프트를 그대로 돌려준다."""

    def complete(self, system: str, prompt: str) -> str:
        return prompt


# 보좌관 브리핑 기본 모델 (Claude Opus 5.5). 바꾸려면 DONGNE_LLM_MODEL 환경변수.
DEFAULT_MODEL = "claude-opus-5-5"


class AnthropicLLM:
    """Claude API 어댑터. `anthropic` 패키지(선택 의존성 `llm`)와 ANTHROPIC_API_KEY가 필요하다.

    정책상 거절(stop_reason == "refusal")이 나면 서버 쪽 대체 모델로 다시 돌린다
    (beta server-side-fallback, fallbacks="default"). 그래도 거절되면 빈 문자열을 돌려주고,
    호출하는 쪽(briefing.llm_briefing)이 템플릿으로 되돌린다.
    """

    def __init__(self, model: str = DEFAULT_MODEL, max_tokens: int = 16000):
        import anthropic

        self.client = anthropic.Anthropic()
        self.model = model
        self.max_tokens = max_tokens

    def complete(self, system: str, prompt: str) -> str:
        response = self.client.beta.messages.create(
            model=self.model,
            max_tokens=self.max_tokens,
            system=system,
            output_config={"effort": "low"},
            betas=["server-side-fallback-2026-07-01"],
            fallbacks="default",
            messages=[{"role": "user", "content": prompt}],
        )
        if response.stop_reason == "refusal":
            return ""
        return "".join(b.text for b in response.content if b.type == "text")


def llm_from_env() -> LLM | None:
    """ANTHROPIC_API_KEY가 있고 anthropic 패키지가 설치돼 있으면 AnthropicLLM, 아니면 None."""
    import os

    if not os.environ.get("ANTHROPIC_API_KEY"):
        return None
    try:
        return AnthropicLLM(os.environ.get("DONGNE_LLM_MODEL", DEFAULT_MODEL))
    except ImportError:
        return None
