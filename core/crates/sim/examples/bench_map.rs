//! 맵 패키지 규모별 코어 성능 측정 (ADR 0009 근거).
//!
//!     cargo run --release -p dongne-sim-core --example bench_map -- ../maps/pyeongtaek-city [차량 수] [no-building-demand]
//!
//! 재는 것: 맵 읽기, 교통 상태 만들기, 무작위 차량 n대 경로 찾기·예약, 하루(24시간) 진행,
//! 건물 기반 하루 수요 예약, 폭염·침수(24시간 강우) 격자 한 번.

use std::path::PathBuf;
use std::time::Instant;

use dongne_sim_core::building_demand::*;
use dongne_sim_core::{flood, heat, DemandParams, Simulation, TICK_MS};
use dongne_world::land_use::LandUseParams;
use dongne_world::load_map;

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(args.next().expect("맵 폴더"));
    let n: usize = args.next().map(|s| s.parse().unwrap()).unwrap_or(2000);

    let t = Instant::now();
    let world = load_map(&dir).expect("맵 읽기");
    let st = world.road_graph.stats();
    println!(
        "load_map {:.2}s  nodes {} edges {} lanes {} buildings {} grid {}x{}",
        t.elapsed().as_secs_f64(),
        world.road_graph.nodes.len(),
        world.road_graph.edges.len(),
        world.road_graph.lanes.len(),
        world.buildings.len(),
        world.zones.cols,
        world.zones.rows,
    );
    println!("graph {st:?}");

    let t = Instant::now();
    let mut sim = Simulation::new(world);
    println!("Simulation::new {:.2}s", t.elapsed().as_secs_f64());

    let t = Instant::now();
    let added = sim.add_random_trips(n, 7, 3_600_000);
    let route_s = t.elapsed().as_secs_f64();
    println!(
        "random trips {added}/{n} {:.2}s ({:.2} ms/trip)",
        route_s,
        route_s * 1000.0 / added.max(1) as f64
    );
    let t = Instant::now();
    let day_ticks = 24 * 3_600_000 / TICK_MS;
    sim.step(day_ticks);
    let s = sim.traffic.stats();
    println!(
        "run 24h {:.2}s  arrived {} mean travel {:.0}s",
        t.elapsed().as_secs_f64(),
        s.arrived,
        s.mean_travel_s
    );

    // 세 번째 인자 "no-building-demand": 건물 기반 하루 수요(시 전체면 수십만 통행)를 건너뜀
    if args.next().as_deref() != Some("no-building-demand") {
        let t = Instant::now();
        let mut sim2 = Simulation::new(sim.world.clone());
        // BENCH_SAMPLE=0.05: 표본 비율 (차량 한 대 = 1/비율 명)
        if let Ok(v) = std::env::var("BENCH_SAMPLE") {
            sim2.traffic.set_sample(v.parse().expect("BENCH_SAMPLE"));
        }
        let r: BuildingDemandReport = sim2.add_building_demand_at(
            &LandUseParams::default(),
            &DemandParams::default(),
            2026,
            0,
        );
        println!(
            "building demand {:.2}s  residents {:.0} workers {:.0} trips {} (no road {})",
            t.elapsed().as_secs_f64(),
            r.residents,
            r.workers,
            r.trips,
            r.buildings_without_road
        );
        let t = Instant::now();
        sim2.step(day_ticks);
        let s = sim2.traffic.stats();
        println!(
            "building demand 24h {:.2}s  arrived {} mean travel {:.0}s",
            t.elapsed().as_secs_f64(),
            s.arrived,
            s.mean_travel_s
        );
    }

    let t = Instant::now();
    let h = heat::heat(&sim.world, 35.0, &heat::HeatParams::default());
    println!(
        "heat {:.2}s ({} cells)",
        t.elapsed().as_secs_f64(),
        h.cell_c.len()
    );
    let t = Instant::now();
    let rain: Vec<f64> = (0..24)
        .map(|i| if (8..12).contains(&i) { 50.0 } else { 5.0 })
        .collect();
    let f = flood::flood(&sim.world, &rain, &flood::FloodParams::default());
    println!(
        "flood 24h {:.2}s  closed edges {}",
        t.elapsed().as_secs_f64(),
        f.closed_edge_ids().len()
    );

    // 게임의 "계절 진행"(N): 기후 시나리오를 넣고 봄·여름 두 계절 (구역 없음 = 통근 없음)
    let scenario = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../../schema/climate/examples/synthetic.json"),
    )
    .expect("기후 시나리오");
    let mut sim3 = Simulation::new(sim.world.clone());
    sim3.climate = Some(serde_json::from_str(&scenario).expect("기후 시나리오 형식"));
    for season in ["spring", "summer"] {
        let t = Instant::now();
        let r = sim3.run_season(&DemandParams::default(), 2026);
        println!(
            "run_season {season} {:.2}s  trips {}",
            t.elapsed().as_secs_f64(),
            r.total_trips
        );
    }
}
