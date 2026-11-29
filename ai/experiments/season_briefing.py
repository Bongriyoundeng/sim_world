"""헤드리스 실험: 봄 → (가로수·투수성 포장) → 여름 계절을 돌리고 보좌관 브리핑을 만든다 (이슈 #42).

평택역 맵, tests/scenarios/scenario.py와 같은 구역, synthetic 기후 시나리오(schema/climate).
`--fixture`를 주면 두 계절 보고서와 명령 결과를 ai/tests/fixtures/에 저장한다(브리핑 테스트 입력).
`--llm`은 모델이 설정된 경우 문장을 다듬는다. 별도 모델이 설정된 고난도 경로는 `--llm-mode deep`이다.

    core/crates/py/.venv/Scripts/python ai/experiments/season_briefing.py --fixture
"""

from __future__ import annotations

import argparse
import json
import sys
from dataclasses import asdict
from pathlib import Path

import dongne_core

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tests" / "scenarios"))
sys.path.insert(0, str(ROOT / "ai" / "src"))
from scenario import MAP, SEED, ZONES  # noqa: E402

from dongne_ai.briefing import llm_briefing, template_briefing, verify  # noqa: E402
from dongne_ai.llm import LLMUsage, llm_from_env  # noqa: E402

CENTRE = {"polygon": [{"x": -300, "y": -300}, {"x": 300, "y": -300}, {"x": 300, "y": 300}, {"x": -300, "y": 300}]}
POLICIES = [
    {"type": "plant_trees", "area": CENTRE},
    {"type": "permeable_paving", "area": CENTRE},
]


def run() -> tuple[dict, dict, list[dict]]:
    sim = dongne_core.Simulation.load(str(MAP))
    scenario = json.loads((ROOT / "schema" / "climate" / "examples" / "synthetic.json").read_text(encoding="utf-8"))
    sim.set_climate(scenario)
    for area, zone in ZONES:
        sim.submit({"type": "set_zone", "area": area, "zone": zone})
    spring = sim.run_season(seed=SEED)
    ids = {sim.submit(c): c for c in POLICIES}
    summer = sim.run_season(seed=SEED)
    outcomes = [o | {"command": ids[o["id"]]} for o in sim.snapshot(vehicles=False)["outcomes"] if o["id"] in ids]
    return spring, summer, outcomes


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--fixture", action="store_true", help="ai/tests/fixtures/season_briefing.json 저장")
    modes = ap.add_mutually_exclusive_group()
    modes.add_argument("--llm", dest="llm_mode", action="store_const", const="polish", help="문장 다듬기")
    modes.add_argument("--llm-mode", choices=("template", "polish", "deep"), help="브리핑 모드")
    ap.set_defaults(llm_mode="template")
    ap.add_argument("--llm-usage", action="store_true", help="LLM 호출·토큰 집계를 표준 오류로 출력")
    args = ap.parse_args()
    before, after, outcomes = run()
    if args.fixture:
        out = ROOT / "ai" / "tests" / "fixtures" / "season_briefing.json"
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps({"before": before, "after": after, "outcomes": outcomes},
                                  ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
        print(f"저장: {out.relative_to(ROOT)}")
    llm = llm_from_env(args.llm_mode)
    if llm is None:
        b = template_briefing(before, after, outcomes)
    else:
        b = llm_briefing(llm, before, after, outcomes)
    for it in b["items"]:
        print(f"[{it['topic']}] {it['text']}")
    problems = verify(b, before, after, outcomes)
    print("검사:", "통과" if not problems else problems)
    if args.llm_usage:
        usage = llm.usage if llm is not None else LLMUsage()
        print(json.dumps(asdict(usage)), file=sys.stderr)


if __name__ == "__main__":
    main()
