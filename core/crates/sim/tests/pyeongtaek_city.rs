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
