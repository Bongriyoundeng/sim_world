//! 기후 정책 명령 (#41): 가로수 → 셀 기온 하락, 투수성 포장·포켓 공원 → 최대 수심 감소,
//! 비용이 다음 계절 예산에 반영, 잘못된 대상은 거부.

use std::path::PathBuf;

use dongne_api::{Command, CommandResult, Point, ZoneArea};
use dongne_sim_core::flood::{flood, vehicle_road_cells, FloodParams};
use dongne_sim_core::heat::{heat, HeatParams};
use dongne_sim_core::{DemandParams, Simulation};
use dongne_world::load_map;

fn sim() -> Simulation {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    Simulation::new(load_map(&dir).unwrap())
}

/// 맵 가운데 600 m × 600 m
fn centre() -> ZoneArea {
    ZoneArea::Polygon(vec![
        Point {
            x: -300.0,
            y: -300.0,
        },
        Point {
            x: 300.0,
            y: -300.0,
        },
        Point { x: 300.0, y: 300.0 },
        Point {
            x: -300.0,
            y: 300.0,
        },
    ])
}

fn applied(sim: &Simulation, i: usize) -> (u32, f64) {
    match &sim.outcomes[i].result {
        CommandResult::Applied { cells, cost, .. } => (*cells, *cost),
        r => panic!("거부됨: {r:?}"),
    }
}

/// 33 °C 날 맵 전체 최대 수심을 보려고 쓰는 비: synthetic 집중호우의 1.5배 (최대 82 mm/h)
fn storm() -> Vec<f64> {
    [
        0., 0., 0., 0., 0., 0., 2.5, 8., 21., 38., 54.5, 30., 12., 6., 3., 1., 0., 0., 0., 0., 0.,
        0., 0., 0.,
    ]
    .iter()
    .map(|r| r * 1.5)
    .collect()
}

#[test]
fn street_trees_cool_road_cells() {
    let mut s = sim();
    let hp = HeatParams::default();
    let before = heat(&s.world, 33.0, &hp);
    s.submit(Command::PlantTrees {
        area: centre(),
        canopy: None,
    });
    s.step(0);
    let (cells, cost) = applied(&s, 0);
    assert!(cells > 100 && cost > 0.0, "{cells}셀, {cost}원");
    let after = heat(&s.world, 33.0, &hp);
    let road = vehicle_road_cells(&s.world);
    let cols = s.world.zones.cols;
    let i = (0..road.len())
        .find(|&i| road[i] && i as u32 / cols == 25 && (20..30).contains(&(i as u32 % cols)))
        .unwrap();
    println!(
        "가로수 {cells}셀 ({:.1}억 원): 셀 {i} {:.2} → {:.2} °C, 평균 {:.2} → {:.2} °C, 열 부담 {:.0} → {:.0}",
        cost / 1e8,
        before.cell_c[i],
        after.cell_c[i],
        before.mean_c,
        after.mean_c,
        before.heat_burden,
        after.heat_burden
    );
    assert!(after.cell_c[i] < before.cell_c[i] - 0.2);
    assert!(after.mean_c < before.mean_c && after.heat_burden < before.heat_burden);
    // 다음 계절 예산에서 비용이 빠짐
    let p = DemandParams {
        residents_per_cell: 0,
        ..DemandParams::default()
    };
    let r = s.run_season(&p, 1);
    assert_eq!(r.budget.policy_cost, cost);
    assert_eq!(s.run_season(&p, 1).budget.policy_cost, 0.0, "한 번만 빠짐");
}

#[test]
fn permeable_paving_and_pocket_parks_reduce_flooding() {
    let fp = FloodParams::default();
    let base = flood(&sim().world, &storm(), &fp);

    let mut paved = sim();
    paved.submit(Command::PermeablePaving {
        area: centre(),
        share: None,
    });
    paved.step(0);
    let (cells, cost) = applied(&paved, 0);
    let f = flood(&paved.world, &storm(), &fp);
    println!(
        "투수성 포장 {cells}셀 ({:.1}억 원): 10 cm 이상 {} → {}셀, 막힌 엣지 {} → {}",
        cost / 1e8,
        base.cells_over_10cm,
        f.cells_over_10cm,
        base.closed_edges,
        f.closed_edges
    );
    assert!(f.cells_over_10cm < base.cells_over_10cm && f.closed_edges < base.closed_edges);
    assert!(f.peak_volume_m3 < base.peak_volume_m3);
    // 열섬에는 그대로 포장으로 셈
    assert_eq!(
        heat(&paved.world, 33.0, &HeatParams::default()).mean_c,
        heat(&sim().world, 33.0, &HeatParams::default()).mean_c
    );

    let mut park = sim();
    park.submit(Command::PocketPark { area: centre() });
    park.step(0);
    let (cells, cost) = applied(&park, 0);
    let f = flood(&park.world, &storm(), &fp);
    println!(
        "포켓 공원 {cells}셀 ({:.1}억 원): 고인 물 최대 {:.0} → {:.0} m³, 10 cm 이상 {} → {}셀",
        cost / 1e8,
        base.peak_volume_m3,
        f.peak_volume_m3,
        base.cells_over_10cm,
        f.cells_over_10cm
    );
    assert!(f.peak_volume_m3 < base.peak_volume_m3 && f.cells_over_10cm <= base.cells_over_10cm);
    assert!(
        heat(&park.world, 33.0, &HeatParams::default()).mean_c
            < heat(&sim().world, 33.0, &HeatParams::default()).mean_c
    );
}

#[test]
fn invalid_targets_are_rejected_without_change() {
    let mut s = sim();
    let road = vehicle_road_cells(&s.world);
    let cols = s.world.zones.cols;
    let road_cell = (0..road.len()).find(|&i| road[i]).unwrap() as u32;
    let no_road = (0..road.len()).find(|&i| !road[i]).unwrap() as u32;
    let before = s.world.landcover.clone();
    for c in [
        // 도로가 지나는 셀에는 공원 없음
        Command::PocketPark {
            area: ZoneArea::Cells(vec![[road_cell / cols, road_cell % cols]]),
        },
        // 도로가 없는 셀에는 가로수·투수성 포장 없음
        Command::PlantTrees {
            area: ZoneArea::Cells(vec![[no_road / cols, no_road % cols]]),
            canopy: None,
        },
        Command::PermeablePaving {
            area: ZoneArea::Cells(vec![[no_road / cols, no_road % cols]]),
            share: None,
        },
        // 비율 범위 밖
        Command::PlantTrees {
            area: centre(),
            canopy: Some(1.5),
        },
        Command::PermeablePaving {
            area: centre(),
            share: Some(0.0),
        },
        // 격자 밖
        Command::PocketPark {
            area: ZoneArea::Cells(vec![[99, 0]]),
        },
    ] {
        s.submit(c);
    }
    s.step(0);
    for o in &s.outcomes {
        assert!(
            matches!(o.result, CommandResult::Rejected { .. }),
            "{:?}",
            o.result
        );
    }
    assert_eq!(s.world.landcover, before);
    assert_eq!(s.policy_cost_pending, 0.0);
}

/// 3단계 #82: 미리 보기는 세계를 바꾸지 않고, 실제 적용과 셀 수·비용이 같다.
#[test]
fn preview_matches_apply_without_changing_world() {
    let mut s = sim();
    let cmd = Command::PlantTrees {
        area: centre(),
        canopy: None,
    };
    let before = s.world.landcover.clone();
    let p = s.preview(&cmd).unwrap();
    assert_eq!(s.world.landcover, before, "미리 보기는 세계를 바꾸지 않음");
    s.submit(cmd);
    s.step(0);
    let CommandResult::Applied { cells, cost, .. } = s.outcomes[0].result else {
        panic!("{:?}", s.outcomes[0]);
    };
    assert_eq!((p.cells, p.cost), (cells, cost));

    let up = s
        .preview(&Command::SetTaxRate {
            property_tax_rate: 0.004,
        })
        .unwrap();
    assert!(up.property_tax_change > 0.0 && up.cost == 0.0);
    assert!(s
        .preview(&Command::SetTaxRate {
            property_tax_rate: 1.0
        })
        .is_err());
}
