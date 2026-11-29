//! 저장·불러오기(3단계 #84)의 전제: 같은 틱까지 진행하면 한 번에 가든 잘게 가든 상태가 같다.

use std::path::PathBuf;

use dongne_sim_core::demand::DemandParams;
use dongne_sim_core::Simulation;
use dongne_world::land_use::LandUseParams;
use dongne_world::load_map;

fn sim() -> Simulation {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    let mut s = Simulation::new(load_map(&dir).unwrap());
    s.add_building_demand_at(&LandUseParams::default(), &DemandParams::default(), 1, 0);
    s
}

#[test]
fn chunked_and_single_steps_reach_same_state() {
    let end = 10 * 36_000; // 10시
    let mut a = sim();
    a.step(end);
    let mut b = sim();
    while b.tick() < end {
        b.step(5);
    }
    assert_eq!(a.tick(), b.tick());
    assert_eq!(a.state_hash_hex(), b.state_hash_hex());
}

#[test]
fn chunks_after_big_step_match_game_pattern() {
    let mk = || {
        let dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
        let mut s = Simulation::new(load_map(&dir).unwrap());
        s.building_demand = true;
        s.add_building_demand_at(&LandUseParams::default(), &DemandParams::default(), 2026, 0);
        s.step(234_000);
        s
    };
    let end = 306_000;
    let mut a = mk();
    a.step(end - a.tick());
    let mut b = mk();
    while b.tick() < end {
        b.step(5);
    }
    assert_eq!(a.state_hash_hex(), b.state_hash_hex());
}

#[test]
fn chunks_with_climate_match() {
    let mk = || {
        let dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
        let mut s = Simulation::new(load_map(&dir).unwrap());
        let sc = std::fs::read_to_string(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../schema/climate/examples/synthetic.json"),
        )
        .unwrap();
        s.climate = Some(serde_json::from_str(&sc).unwrap());
        s.building_demand = true;
        s.add_building_demand_at(&LandUseParams::default(), &DemandParams::default(), 2026, 0);
        s.step(234_000);
        s
    };
    let end = 306_000;
    let mut a = mk();
    a.step(end - a.tick());
    let mut b = mk();
    while b.tick() < end {
        b.step(5);
    }
    println!("{} {}", a.state_hash_hex(), b.state_hash_hex());
    assert_eq!(a.state_hash_hex(), b.state_hash_hex());
}
