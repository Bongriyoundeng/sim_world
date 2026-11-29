//! 탄소 배출 추정 (3단계 #80): 통행이 없으면 건물만, 통행이 늘면 교통 배출이 늘고, 도로를 막아 우회하면 늘어난다.

use std::path::PathBuf;

use dongne_api::Command;
use dongne_sim_core::carbon::CarbonParams;
use dongne_sim_core::demand::{DemandParams, DAY_MS};
use dongne_sim_core::{Simulation, TICK_MS};
use dongne_world::land_use::LandUseParams;
use dongne_world::load_map;

fn sim() -> Simulation {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    Simulation::new(load_map(&dir).unwrap())
}

#[test]
fn carbon_counts_buildings_and_traffic() {
    let p = CarbonParams::default();
    let mut s = sim();
    let empty = s.carbon(0, &p);
    assert_eq!(empty.traffic_t, 0.0);
    assert!(empty.building_t > 1.0, "건물 배출 {}", empty.building_t);

    s.add_building_demand_at(&LandUseParams::default(), &DemandParams::default(), 1, 0);
    s.step(DAY_MS / TICK_MS);
    let day = s.carbon(0, &p);
    println!("{}", day.to_json());
    assert!(day.vehicle_km > 1000.0);
    assert!((day.traffic_t - day.vehicle_km * p.car_kg_per_km / 1000.0).abs() < 1e-9);
    assert_eq!(day.building_t, empty.building_t);
    assert_eq!(day, s.carbon(0, &p), "결정론");
}

#[test]
fn closing_busy_road_adds_vehicle_km() {
    let p = CarbonParams::default();
    let mut open_sim = sim();
    open_sim.add_building_demand_at(&LandUseParams::default(), &DemandParams::default(), 1, 0);
    open_sim.step(DAY_MS / TICK_MS);
    let open = open_sim.carbon(0, &p);
    // 가장 많이 쓰인 엣지 가운데 하나를 처음부터 막고 같은 수요를 돌린다
    let edge = open_sim.edge_usage()[5].0;
    let mut s = sim();
    s.submit(Command::RemoveRoad { edge });
    s.step(0);
    s.add_building_demand_at(&LandUseParams::default(), &DemandParams::default(), 1, 0);
    s.step(DAY_MS / TICK_MS);
    let closed = s.carbon(0, &p);
    assert!(
        closed.vehicle_km > open.vehicle_km,
        "우회로 주행 거리 증가: {} → {}",
        open.vehicle_km,
        closed.vehicle_km
    );
}
