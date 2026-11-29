"""2단계 시나리오 (이슈 #44): 정책을 바꾸면 지표가 정해진 방향으로 움직여야 한다.

- 가로수를 심으면 그 블록의 폭염 노출(셀 기온·열 부담)이 준다
- 투수성 포장을 하면 집중호우 때 고인 물과 최대 수심이 준다
- 포켓 공원은 기온과 고인 물을 줄인다
- 재산세율을 올리면 세수는 늘고 토지가치는 준다
- 여름 계절 진행에서도 가로수가 폭염 열 부담을 줄이고, 정책 비용이 예산에 반영된다

평택역 맵, synthetic 기후 시나리오(schema/climate, 값을 임의로 정함). 크기가 아니라 방향만 본다.
"""

import json
import sys
from pathlib import Path

import pytest

import dongne_core

sys.path.insert(0, str(Path(__file__).parent))
from scenario import MAP, SEED, ZONES  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
SCENARIO = json.loads((ROOT / "schema" / "climate" / "examples" / "synthetic.json").read_text(encoding="utf-8"))
STORM = next(e["rain_mm_per_h"] for e in SCENARIO["events"] if e["rain_mm_per_h"])
HEAT_DAY = next(e["tmax_c"] for e in SCENARIO["events"] if e.get("tmax_c"))

# 원도심 가운데 블록 300 m × 300 m (셀 10 × 10)
X0, Y0, X1, Y1 = -150.0, -150.0, 150.0, 150.0
BLOCK = {"polygon": [{"x": X0, "y": Y0}, {"x": X1, "y": Y0}, {"x": X1, "y": Y1}, {"x": X0, "y": Y1}]}
# 정책 효과를 맵 전체 지표로 볼 때 쓰는 넓은 범위 600 m × 600 m
CENTRE = {"polygon": [{"x": -300, "y": -300}, {"x": 300, "y": -300}, {"x": 300, "y": 300}, {"x": -300, "y": 300}]}


def sim_with(*commands: dict) -> dongne_core.Simulation:
    sim = dongne_core.Simulation.load(str(MAP))
    for c in commands:
        sim.submit(c)
    sim.step(0)
    for o in sim.snapshot(vehicles=False)["outcomes"]:
        assert o["result"]["status"] == "applied", o
    return sim


def block_cells(h: dict) -> list[float]:
    """BLOCK 안에 중심이 있는 셀의 값."""
    rows, cols, res = h["rows"], h["cols"], 30.0
    half_w, half_h = cols * res / 2, rows * res / 2
    out = []
    for r in range(rows):
        for c in range(cols):
            x, y = -half_w + (c + 0.5) * res, half_h - (r + 0.5) * res
            if X0 < x < X1 and Y0 < y < Y1:
                out.append(h["cells"][r * cols + c])
    return out


def mean(v: list[float]) -> float:
    return sum(v) / len(v)


@pytest.fixture(scope="module")
def base() -> dongne_core.Simulation:
    return sim_with()


def test_street_trees_cool_the_block(base):
    before = base.heat(HEAT_DAY)
    after = sim_with({"type": "plant_trees", "area": BLOCK}).heat(HEAT_DAY)
    b, a = mean(block_cells(before)), mean(block_cells(after))
    print(f"가로수 블록 평균 {b:.2f} → {a:.2f} °C, 열 부담 {before['heat_burden']:.0f} → {after['heat_burden']:.0f}")
    assert a < b
    assert after["heat_burden"] < before["heat_burden"]
    assert after["exposed_residents"] <= before["exposed_residents"]


def test_permeable_paving_reduces_flooding(base):
    heavy = [r * 1.5 for r in STORM]   # 시간당 최대 82 mm: 도로가 막힐 만큼
    before = base.flood(heavy)
    after = sim_with({"type": "permeable_paving", "area": CENTRE}).flood(heavy)
    print(f"투수성 포장 고인 물 {before['peak_volume_m3']:.0f} → {after['peak_volume_m3']:.0f} m³, "
          f"최대 수심 {before['max_depth_m']:.2f} → {after['max_depth_m']:.2f} m, "
          f"막힌 엣지 {before['closed_edges']} → {after['closed_edges']}")
    assert after["peak_volume_m3"] < before["peak_volume_m3"]
    assert after["max_depth_m"] <= before["max_depth_m"]
    assert after["closed_edges"] <= before["closed_edges"]


def test_pocket_park_cools_and_absorbs(base):
    park = sim_with({"type": "pocket_park", "area": BLOCK})
    assert park.heat(HEAT_DAY)["mean_c"] < base.heat(HEAT_DAY)["mean_c"]
    assert park.flood(STORM)["peak_volume_m3"] < base.flood(STORM)["peak_volume_m3"]


def test_higher_tax_rate_raises_revenue_and_lowers_land_value():
    def season(rate: float | None) -> dict:
        sim = dongne_core.Simulation.load(str(MAP))
        if rate is not None:
            sim.submit({"type": "set_tax_rate", "property_tax_rate": rate})
        return sim.run_season(seed=SEED, residents_per_cell=0)["budget"]

    low, high = season(None), season(0.004)
    print(f"세율 0.2% → 0.4%: 재산세 {low['property_tax'] / 1e8:.1f} → {high['property_tax'] / 1e8:.1f}억 원, "
          f"평균 토지가치 {low['mean_land_value']:,.0f} → {high['mean_land_value']:,.0f}원/㎡")
    assert high["property_tax"] > low["property_tax"]
    assert high["mean_land_value"] < low["mean_land_value"]
    bad = dongne_core.Simulation.load(str(MAP))
    bad.submit({"type": "set_tax_rate", "property_tax_rate": -0.01})
    bad.step(0)
    assert bad.snapshot(vehicles=False)["outcomes"][0]["result"]["status"] == "rejected"


def summer(*policies: dict) -> dict:
    sim = dongne_core.Simulation.load(str(MAP))
    sim.set_climate(SCENARIO)
    for area, zone in ZONES:
        sim.submit({"type": "set_zone", "area": area, "zone": zone})
    sim.run_season(seed=SEED)
    for p in policies:
        sim.submit(p)
    return sim.run_season(seed=SEED)


def test_summer_season_with_street_trees():
    base, trees = summer(), summer({"type": "plant_trees", "area": CENTRE})
    hb = base["climate"]["heat_events"][0]["heat"]["heat_burden"]
    ht = trees["climate"]["heat_events"][0]["heat"]["heat_burden"]
    print(f"여름 폭염일 열 부담 {hb:.0f} → {ht:.0f}명·°C, 정책 비용 {trees['budget']['policy_cost'] / 1e8:.1f}억 원")
    assert ht < hb
    assert trees["budget"]["policy_cost"] > 0 and base["budget"]["policy_cost"] == 0
    assert trees["budget"]["balance"] < base["budget"]["balance"]
    # 통근은 가로수와 무관 (같은 수요·같은 도로)
    assert trees["mean_commute_s"] == base["mean_commute_s"]
