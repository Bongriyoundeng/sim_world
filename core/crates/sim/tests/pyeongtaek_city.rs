//! 평택시 전체 맵(ADR 0009)에서 시 끝에서 끝까지 가는 차량도 도착하고, 폭염 격자가 시 전체를 덮는지.

use std::path::PathBuf;

use dongne_sim_core::{heat, Simulation, TICK_MS};
use dongne_world::load_map;

#[test]
fn city_wide_trips_arrive() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-city");
    let mut sim = Simulation::new(load_map(&dir).unwrap());
    assert_eq!(sim.add_random_trips(30, 42, 300_000), 30);
    while sim.traffic.stats().arrived < 30 && sim.tick() * TICK_MS < 4 * 3_600_000 {
        sim.step(600);
    }
    let s = sim.traffic.stats();
    println!("{s:?}");
    assert_eq!(s.arrived, 30, "모든 차량이 4시간 안에 도착해야 함");

    let h = heat::heat(&sim.world, 35.0, &heat::HeatParams::default());
    assert_eq!(h.cell_c.len(), 1174 * 917);
    assert!(h.exposed_residents > 0.0);
}

/// 시 전체 맵은 표본으로(차 1대 = 여러 명), 평택역 맵은 그대로 돈다 (ADR 0009).
#[test]
fn living_demand_is_sampled_on_city_map() {
    let lp = dongne_world::land_use::LandUseParams::default();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps");
    let mut station = Simulation::new(load_map(&root.join("pyeongtaek-station")).unwrap());
    assert_eq!(station.auto_demand_sample(&lp), 1.0);

    let mut city = Simulation::new(load_map(&root.join("pyeongtaek-city")).unwrap());
    let s = city.auto_demand_sample(&lp);
    assert!(s > 0.001 && s < 0.05, "표본 비율 {s}");
    let r = city.add_building_demand_at(&lp, &dongne_sim_core::DemandParams::default(), 2026, 0);
    println!("표본 {s:.4}: 통행 {}", r.trips);
    assert!(
        (5_000..20_000).contains(&r.trips),
        "하루 차량 통행이 목표(약 1만) 근처여야 함: {}",
        r.trips
    );
}

/// 평택시 전체 거주자가 주민등록 인구 약 62만 근처인지 (research-log.md#population-calibration).
#[test]
fn city_population_matches_registration() {
    let lp = dongne_world::land_use::LandUseParams::default();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-city");
    let w = load_map(&dir).unwrap();
    let residents: f64 = w
        .buildings
        .iter()
        .map(|b| dongne_world::land_use::activity(b, &lp).residents)
        .sum();
    println!("거주자 {residents:.0}");
    assert!(
        (580_000.0..660_000.0).contains(&residents),
        "평택시 주민등록 약 62만 ± 6%: {residents:.0}"
    );
}
