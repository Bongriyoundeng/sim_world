//! 시민 만족도 (3단계 #79): 범위, 정책 방향, 결정론.

use std::path::PathBuf;

use dongne_api::{Command, Point, ZoneArea};
use dongne_sim_core::demand::{DemandParams, DAY_MS};
use dongne_sim_core::satisfaction::SatisfactionParams;
use dongne_sim_core::Simulation;
use dongne_world::land_use::LandUseParams;
use dongne_world::load_map;

fn sim() -> Simulation {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    Simulation::new(load_map(&dir).unwrap())
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> ZoneArea {
    ZoneArea::Polygon(vec![
        Point { x: x0, y: y0 },
        Point { x: x1, y: y0 },
        Point { x: x1, y: y1 },
        Point { x: x0, y: y1 },
    ])
}

/// 거주자 가중 평균 만족도 (범위 안 셀만).
fn area_mean(
    s: &Simulation,
    r: &dongne_sim_core::satisfaction::SatisfactionReport,
    area: &ZoneArea,
) -> f64 {
    let cells = s.world.zones.resolve(area).unwrap();
    let (mut sum, mut w) = (0.0, 0.0);
    for (row, col) in cells {
        let i = (row * r.cols + col) as usize;
        if r.cell_score[i] >= 0.0 {
            sum += r.cell_score[i] * r.residents[i];
            w += r.residents[i];
        }
    }
    sum / w
}

#[test]
fn satisfaction_is_in_range_and_uses_trips() {
    let mut s = sim();
    s.add_building_demand_at(&LandUseParams::default(), &DemandParams::default(), 1, 0);
    s.step(DAY_MS / 100);
    let p = SatisfactionParams::default();
    let r = s.satisfaction(0, None, &p);
    println!("{}", r.summary_json());
    assert!(r.trips_used > 1000);
    assert!(r.mean > 0.0 && r.mean < 100.0, "mean={}", r.mean);
    assert!(r.factor_mean.iter().all(|&f| (0.0..=100.0).contains(&f)));
    assert!(r.cell_score.iter().any(|&c| c < 0.0), "주민 없는 셀은 -1");
    assert_eq!(r, s.satisfaction(0, None, &p), "결정론");
}

#[test]
fn trees_raise_and_tax_lowers_satisfaction() {
    let p = SatisfactionParams::default();
    let mut s = sim();
    let area = rect(-300.0, -300.0, 300.0, 300.0);
    let before = s.satisfaction(0, None, &p);
    s.submit(Command::PlantTrees {
        area: area.clone(),
        canopy: None,
    });
    s.step(0);
    let trees = s.satisfaction(0, None, &p);
    assert!(
        area_mean(&s, &trees, &area) > area_mean(&s, &before, &area) + 1.0,
        "가로수 블록 만족도 상승: {} → {}",
        area_mean(&s, &before, &area),
        area_mean(&s, &trees, &area)
    );
    s.submit(Command::SetTaxRate {
        property_tax_rate: 0.004,
    });
    s.step(0);
    let taxed = s.satisfaction(0, None, &p);
    assert!(taxed.mean < trees.mean, "세율 두 배 → 만족도 하락");
    assert!(taxed.factor_mean[4] < 1.0);
}

#[test]
fn deep_flood_lowers_satisfaction() {
    let p = SatisfactionParams::default();
    let s = sim();
    let n = (s.world.zones.rows * s.world.zones.cols) as usize;
    let dry = s.satisfaction(0, None, &p);
    let wet = s.satisfaction(0, Some(&vec![0.3; n]), &p);
    assert!((dry.factor_mean[3] - 100.0).abs() < 1e-9);
    assert!(wet.factor_mean[3] < 1e-9);
    assert!(wet.mean < dry.mean);
}
