//! 건물 정보 창 (3단계 #86): 건물 고르기와 정보.

use std::path::PathBuf;

use dongne_sim_core::Simulation;
use dongne_world::land_use::{activity, LandUseParams};
use dongne_world::load_map;

#[test]
fn pick_building_and_report_residents_and_reasons() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    let s = Simulation::new(load_map(&dir).unwrap());
    let lp = LandUseParams::default();
    // 주민이 사는 건물 하나를 그 무게중심으로 고른다
    let (i, b) = s
        .world
        .buildings
        .iter()
        .enumerate()
        .find(|(_, b)| activity(b, &lp).residents > 10.0)
        .unwrap();
    let c = activity(b, &lp).centroid;
    assert_eq!(s.building_at(c.0, c.1, 5.0), Some(i));
    assert_eq!(s.building_at(10_000.0, 10_000.0, 30.0), None);
    let j = s.building_info(i, 0, None).unwrap();
    assert!(j["residents"].as_f64().unwrap() > 10.0);
    let sat = &j["satisfaction"];
    assert!(sat["score"].as_f64().unwrap() > 0.0);
    assert_eq!(sat["factors"].as_object().unwrap().len(), 5);
    assert!(s.building_info(usize::MAX, 0, None).is_none());
}
