//! 저장 스냅샷 (3단계 #94): 복원한 상태와 그 뒤 진행이 저장 전과 같다.

use std::path::PathBuf;

use dongne_api::{Command, Point, ZoneArea};
use dongne_sim_core::demand::DemandParams;
use dongne_sim_core::Simulation;
use dongne_world::land_use::LandUseParams;
use dongne_world::load_map;

fn fresh() -> Simulation {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    let mut s = Simulation::new(load_map(&dir).unwrap());
    let sc = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../schema/climate/examples/synthetic.json"),
    )
    .unwrap();
    s.climate = Some(serde_json::from_str(&sc).unwrap());
    s.building_demand = true;
    s
}

fn square(c: f64) -> ZoneArea {
    ZoneArea::Polygon(vec![
        Point { x: -c, y: -c },
        Point { x: c, y: -c },
        Point { x: c, y: c },
        Point { x: -c, y: c },
    ])
}

#[test]
fn snapshot_round_trip_keeps_state_and_future() {
    let mut a = fresh();
    a.add_building_demand_at(&LandUseParams::default(), &DemandParams::default(), 2026, 0);
    a.step(8 * 36_000);
    a.submit(Command::PlantTrees {
        area: square(150.0),
        canopy: None,
    });
    a.submit(Command::SetTaxRate {
        property_tax_rate: 0.0025,
    });
    a.step(2 * 36_000);
    a.run_season(&DemandParams::default(), 2026);
    a.step(3 * 36_000);
    // 명령이 쌓인 채로도 저장되는지
    a.submit(Command::PermeablePaving {
        area: square(100.0),
        share: None,
    });

    let bytes = a.save_bytes();
    let mut b = fresh();
    b.load_bytes(&bytes).unwrap();
    assert_eq!(a.state_hash_hex(), b.state_hash_hex());
    assert_eq!(a.cash(), b.cash());
    assert_eq!(a.world.landcover, b.world.landcover);

    // 복원한 뒤 같이 진행해도 같다
    a.step(5 * 36_000);
    b.step(5 * 36_000);
    assert_eq!(a.state_hash_hex(), b.state_hash_hex());
    println!("save size {} bytes", bytes.len());

    // 잘못된 파일은 거부하고 상태를 바꾸지 않는다
    let h = b.state_hash_hex();
    assert!(b.load_bytes(b"not a save").is_err());
    assert!(b.load_bytes(&bytes[..bytes.len() / 2]).is_err());
    assert_eq!(h, b.state_hash_hex());
}
