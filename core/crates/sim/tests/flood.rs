//! 내수 침수 격자 (#40): 저지대에 물이 모임, 하수·공원·피복 효과, 도로 차단과 우회, 평택역 맵.

use std::path::PathBuf;

use dongne_api::{Command, Point, ZoneArea};
use dongne_sim_core::climate::ClimateScenario;
use dongne_sim_core::flood::{flood, FloodParams};
use dongne_sim_core::{DemandParams, Simulation, VehicleState};
use dongne_world::rasters::{Grid, LandCover};
use dongne_world::{load_map, parse_manifest, RoadGraph, World, Zone, ZoneMap};

const W: f64 = 630.0; // 21 × 21 셀

fn road(osm_id: i64, pts: &[(f64, f64)]) -> String {
    let coords: Vec<String> = pts.iter().map(|(x, y)| format!("[{x},{y}]")).collect();
    format!(
        r#"{{"type":"Feature","properties":{{"osm_id":{osm_id},"highway":"residential","name":null,"lanes":2,"oneway":false}},"geometry":{{"type":"LineString","coordinates":[{}]}}}}"#,
        coords.join(",")
    )
}

/// 가운데가 움푹한 그릇 지형(중심 5 m, 1 m 멀어질 때마다 +2 cm), 전부 포장.
/// 도로: 가운데를 지나는 직선 A(−150,0) → B(150,0)과 북쪽 우회로 A → (−150,240) → (150,240) → B.
fn bowl(impervious: f32) -> World {
    let manifest = parse_manifest(
        r#"{"format_version":0,"name":"t","origin":{"lat":0,"lon":0},"crs":"local-meters",
        "extent_m":{"width":630,"height":630},
        "terrain":{"file":"terrain.png","resolution_m":30,"min_elevation_m":0,"max_elevation_m":20},
        "attribution":["test"]}"#,
    )
    .unwrap();
    let zones = ZoneMap::new(W, W, 30.0);
    let n = (zones.rows * zones.cols) as usize;
    let ground: Vec<f32> = (0..n)
        .map(|i| {
            let (x, y) = zones.cell_center(i as u32 / zones.cols, i as u32 % zones.cols);
            (5.0 + 0.02 * (x * x + y * y).sqrt()) as f32
        })
        .collect();
    let grid = |v: f32| Grid {
        rows: zones.rows,
        cols: zones.cols,
        values: vec![v; n],
    };
    let json = format!(
        r#"{{"type":"FeatureCollection","features":[{},{}]}}"#,
        road(1, &[(-150.0, 0.0), (150.0, 0.0)]),
        road(
            2,
            &[(-150.0, 0.0), (-150.0, 240.0), (150.0, 240.0), (150.0, 0.0)]
        ),
    );
    World {
        road_graph: RoadGraph::from_geojson(&json, W, W).unwrap(),
        terrain: Some(Grid {
            rows: zones.rows,
            cols: zones.cols,
            values: ground,
        }),
        landcover: Some(LandCover {
            impervious: grid(impervious),
            canopy: grid(0.0),
            permeable: grid(0.0),
            water: grid(0.0),
        }),
        zones,
        manifest,
        buildings: vec![],
    }
}

/// 8시·9시에 시간당 100 mm, 나머지 0.
fn storm() -> Vec<f64> {
    (0..24)
        .map(|h| if h == 8 || h == 9 { 100.0 } else { 0.0 })
        .collect()
}

#[test]
fn water_collects_in_the_low_cell_and_closes_the_road() {
    let w = bowl(1.0);
    let p = FloodParams::default();
    let f = flood(&w, &storm(), &p);
    let centre = (10 * 21 + 10) as usize;
    let deepest = (0..f.max_depth_m.len())
        .max_by(|&a, &b| f.max_depth_m[a].total_cmp(&f.max_depth_m[b]))
        .unwrap();
    assert_eq!(deepest, centre, "가장 낮은 셀에 가장 깊게 고임");
    assert!(f.max_depth > p.road_closure_depth_m, "{}", f.max_depth);
    // 직선 도로(엣지 0)는 막히고, 높은 우회로(엣지 1)는 열려 있음
    let closed: Vec<u32> = f.closed_edges_by_hour.iter().flatten().copied().collect();
    assert!(closed.contains(&0) && !closed.contains(&1));
    // 비가 그친 뒤 물이 빠지면 다시 열림 (가장자리 배수 + 하수)
    assert!(f.closed_edges_by_hour[23].is_empty() || f.peak_depth_by_hour[23] < f.max_depth);
    assert_eq!(f, flood(&w, &storm(), &p), "결정론");
}

#[test]
fn sewer_capacity_pervious_cover_and_parks_reduce_depth() {
    let w = bowl(1.0);
    let base = flood(&w, &storm(), &FloodParams::default()).max_depth;
    let big_sewer = flood(
        &w,
        &storm(),
        &FloodParams {
            sewer_design_mm_per_h: 100.0,
            ..FloodParams::default()
        },
    );
    // 하수관은 도로 주변 셀만 받으므로 도로가 없는 비탈의 물은 그대로 내려온다
    assert!(
        big_sewer.max_depth < base,
        "하수 용량을 늘리면 덜 고임 ({} < {base})",
        big_sewer.max_depth
    );
    let half = flood(&bowl(0.5), &storm(), &FloodParams::default()).max_depth;
    assert!(half < base, "투수 면적이 많으면 덜 고임 ({half} < {base})");
    let mut park = bowl(1.0);
    let cells: Vec<(u32, u32)> = (8..13).flat_map(|r| (8..13).map(move |c| (r, c))).collect();
    park.zones.set(&cells, Some(Zone::Park));
    let parked = flood(&park, &storm(), &FloodParams::default()).max_depth;
    assert!(parked < base, "공원 구역 ({parked} < {base})");
}

#[test]
fn flooded_road_is_closed_and_vehicles_detour() {
    let w = bowl(1.0);
    let f = flood(&w, &storm(), &FloodParams::default());
    let first_closed = f
        .closed_edges_by_hour
        .iter()
        .position(|e| e.contains(&0))
        .expect("직선 도로가 막히는 시간");
    let mut sim = Simulation::new(w);
    let g = &sim.world.road_graph;
    let a = g.nearest_node(-150.0, 0.0, 1.0).unwrap();
    let b = g.nearest_node(150.0, 0.0, 1.0).unwrap();
    // 막힌 시간 한가운데 출발하는 차량 20대
    let t0 = (first_closed as u64) * 3_600_000 + 600_000;
    for k in 0..20 {
        sim.traffic.add_trip(a, b, t0 + k * 10_000).unwrap();
    }
    let no_people = DemandParams {
        residents_per_cell: 0,
        ..DemandParams::default()
    };
    let (day, edge_hours, _) = sim.run_flood_day(&f, &no_people, 1);
    assert!(edge_hours >= 1);
    assert_eq!(day.trips, 20);
    assert_eq!(day.arrived, 20, "우회로로 모두 도착");
    let lanes = sim.world.road_graph.lanes.clone();
    for v in &sim.traffic.vehicles {
        assert_eq!(v.state, VehicleState::Arrived);
        assert!(
            v.trace.iter().all(|&l| lanes[l as usize].edge == 1),
            "막힌 직선 도로를 쓰지 않음"
        );
    }
    // 하루가 끝나면 모든 차선이 다시 열려 직선으로 감
    let late = sim.now_ms() + 60_000;
    let id = sim.traffic.add_trip(a, b, late).unwrap();
    sim.step(36_000);
    let v = &sim.traffic.vehicles[id as usize];
    assert!(v.trace.iter().all(|&l| lanes[l as usize].edge == 0));
}

#[test]
fn pyeongtaek_storm_floods_tongbok_lowland() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    let scenario: ClimateScenario = serde_json::from_str(include_str!(
        "../../../../schema/climate/examples/synthetic.json"
    ))
    .unwrap();
    let w = load_map(&dir).unwrap();
    let rain = scenario
        .events
        .iter()
        .find(|e| !e.rain_mm_per_h.is_empty())
        .unwrap()
        .rain_mm_per_h
        .clone();
    let f = flood(&w, &rain, &FloodParams::default());
    let t = w.terrain.as_ref().unwrap();
    let mean = t.values.iter().map(|&v| v as f64).sum::<f64>() / t.values.len() as f64;
    // 물이 고인 셀(10 cm 이상)의 지면 평균이 맵 평균보다 낮음 — 통복천 저지대
    let wet: Vec<usize> = (0..f.max_depth_m.len())
        .filter(|&i| f.max_depth_m[i] >= 0.1)
        .collect();
    let wet_mean = wet.iter().map(|&i| t.values[i] as f64).sum::<f64>() / wet.len() as f64;
    println!(
        "비 {:.1} mm (최대 시간당 54.5): 최대 수심 {:.2} m, 10 cm 이상 {}셀(지면 평균 {wet_mean:.1} m, 맵 평균 {mean:.1} m), 30 cm 이상 {}셀, 막힌 엣지 {}",
        f.rain_total_mm, f.max_depth, f.cells_over_10cm, f.cells_over_closure, f.closed_edges
    );
    assert!(!wet.is_empty() && wet_mean < mean - 2.0);
    // 시간당 강수 1.5배(최대 82 mm)면 훨씬 넓게 잠김
    let heavy: Vec<f64> = rain.iter().map(|r| r * 1.5).collect();
    let fh = flood(&w, &heavy, &FloodParams::default());
    assert!(fh.cells_over_10cm > f.cells_over_10cm * 3 && fh.closed_edges > f.closed_edges);

    // 계절 진행: 여름에 사건일 침수가 교통에 반영됨
    let mut sim = Simulation::new(w);
    sim.climate = Some(scenario);
    // 남서쪽 주거, 역 앞 업무, 동쪽 상업 (tests/scenarios/scenario.py와 같은 구역)
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
        ZoneArea::Polygon(vec![
            Point { x: x0, y: y0 },
            Point { x: x1, y: y0 },
            Point { x: x1, y: y1 },
            Point { x: x0, y: y1 },
        ])
    };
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
    let p = DemandParams::default();
    sim.run_season(&p, 7);
    let summer = sim.run_season(&p, 7);
    let c = summer.climate.unwrap();
    let ev = &c.flood_events[0];
    println!(
        "여름 대표일 평균 통행 {:.1} s, 집중호우일 {:.1} s (도착 {}/{}), 막힌 엣지·시간 {}, 재경로 {}",
        summer.representative.mean_travel_s,
        ev.day.mean_travel_s,
        ev.day.arrived,
        ev.day.trips,
        ev.closed_edge_hours,
        ev.rerouted
    );
    assert!(ev.day.trips > 0);
    assert_eq!(ev.day.trips, summer.representative.trips);
    assert!(ev.closed_edge_hours > 0);
    assert_eq!(sim.day(), summer.first_day + 90);
    assert_eq!(
        summer.total_trips,
        summer.representative.trips as u64 * 89 + ev.day.trips as u64
    );
}
