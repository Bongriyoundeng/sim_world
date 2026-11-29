//! 가까운 신호 교차로 묶기 (#50): 신호가 있는 두 노드 사이 20 m 미만 연결로는 끝 노드 신호가 제어하지 않고,
//! 평택역 맵에서 통복로(엣지 422)를 막아도 퇴근 통행이 모두 하루 안에 도착한다.

use std::path::PathBuf;

use dongne_api::{Command, Point, Zone, ZoneArea};
use dongne_sim_core::traffic::TLS_JOIN_DIST_M;
use dongne_sim_core::{DemandParams, Simulation};
use dongne_world::load_map;

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> ZoneArea {
    ZoneArea::Polygon(vec![
        Point { x: x0, y: y0 },
        Point { x: x1, y: y0 },
        Point { x: x1, y: y1 },
        Point { x: x0, y: y1 },
    ])
}

/// tests/scenarios/scenario.py와 같은 구역·시드로 출퇴근 하루, `closed`는 출발 전에 막음.
fn commute_day(closed: &[u32]) -> Simulation {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    let mut sim = Simulation::new(load_map(&dir).unwrap());
    for (area, zone) in [
        (rect(-700.0, -700.0, -300.0, -300.0), Zone::Residential),
        (rect(-250.0, -400.0, 50.0, -100.0), Zone::Office),
        (rect(200.0, 0.0, 500.0, 300.0), Zone::Commercial),
    ] {
        sim.submit(Command::SetZone {
            area,
            zone: Some(zone),
        });
    }
    sim.step(1);
    sim.add_commute(&DemandParams::default(), 2026);
    for &e in closed {
        sim.submit(Command::RemoveRoad { edge: e });
    }
    for _ in 0..24 {
        sim.step(36_000);
    }
    sim
}

#[test]
fn short_links_between_signals_are_not_controlled() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    let sim = Simulation::new(load_map(&dir).unwrap());
    let g = &sim.world.road_graph;
    let mut checked = 0;
    for e in g.edges.iter().filter(|e| e.length_m < TLS_JOIN_DIST_M) {
        for (arc, tail, head) in [(e.id * 2, e.from, e.to), (e.id * 2 + 1, e.to, e.from)] {
            if let (Some(_), Some(sig)) = (sim.traffic.signal(tail), sim.traffic.signal(head)) {
                assert!(
                    sig.phase_of.iter().all(|&(a, _)| a != arc),
                    "엣지 {} ({:.0} m)의 arc {arc}가 노드 {head} 신호에 묶여 있음",
                    e.id,
                    e.length_m
                );
                checked += 1;
            }
        }
    }
    // 평택역 맵: 통복3로 분리 차로 사이 13 m 연결로(엣지 1088)가 그런 경우
    assert!(checked > 0);
    assert!(sim
        .traffic
        .signal(60)
        .unwrap()
        .phase_of
        .iter()
        .all(|&(a, _)| a != 1088 * 2 + 1));
}

#[test]
fn closing_tongbok_ro_still_lets_everyone_home() {
    let s = commute_day(&[422]).traffic.stats();
    println!(
        "통복로(422) 차단: 도착 {}/{}, 평균 {:.1}초, 최장 {:.0}초, 교착 해소 {}, 포기 {}",
        s.arrived, s.vehicles, s.mean_travel_s, s.max_travel_s, s.jam_relief, s.cancelled
    );
    assert_eq!(s.cancelled, 0);
    assert_eq!(s.arrived, s.vehicles, "모든 통행이 하루 안에 도착");
}
