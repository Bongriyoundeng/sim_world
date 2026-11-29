//! 경제 모델 (#37): 밀도 → 승용차 분담률, 토지가치(접근성·녹지), 재산세·예산, 도로 추가 효과.

use dongne_api::{Command, Point, RoadEnd, Zone, ZoneArea};
use dongne_sim_core::demand::DemandParams;
use dongne_sim_core::economy::{car_share_for_density, land_values, season_budget, EconomyParams};
use dongne_sim_core::Simulation;
use dongne_world::buildings::Building;
use dongne_world::land_use::LandUseParams;
use dongne_world::{parse_manifest, RoadGraph, World, ZoneMap};

fn feature(osm_id: i64, highway: &str, pts: &[(f64, f64)]) -> String {
    let coords: Vec<String> = pts.iter().map(|(x, y)| format!("[{x},{y}]")).collect();
    format!(
        r#"{{"type":"Feature","properties":{{"osm_id":{osm_id},"highway":"{highway}","name":null,"lanes":2,"oneway":false}},"geometry":{{"type":"LineString","coordinates":[{}]}}}}"#,
        coords.join(",")
    )
}

fn square(id: i64, kind: &str, x: f64, y: f64, side: f64, levels: f64) -> Building {
    Building {
        osm_id: id,
        kind: kind.into(),
        levels: Some(levels),
        height_m: levels * 3.0,
        footprint: vec![(x, y), (x + side, y), (x + side, y + side), (x, y + side)],
    }
}

/// 600 m × 600 m. 동서 간선(tertiary) y=0, 이면도로(residential) y=-240.
/// 아파트(서쪽, 층수 `levels`)와 사무(동쪽).
fn world(levels: f64) -> World {
    let manifest = parse_manifest(
        r#"{"format_version":0,"name":"t","origin":{"lat":0,"lon":0},"crs":"local-meters",
        "extent_m":{"width":600,"height":600},
        "terrain":{"file":"terrain.png","resolution_m":30,"min_elevation_m":0,"max_elevation_m":1},
        "attribution":["test"]}"#,
    )
    .unwrap();
    let json = format!(
        r#"{{"type":"FeatureCollection","features":[{},{},{},{}]}}"#,
        feature(1, "tertiary", &[(-300.0, 0.0), (0.0, 0.0)]),
        feature(2, "tertiary", &[(0.0, 0.0), (300.0, 0.0)]),
        feature(3, "residential", &[(-300.0, -240.0), (300.0, -240.0)]),
        feature(4, "residential", &[(-300.0, 0.0), (-300.0, -240.0)]),
    );
    World {
        road_graph: RoadGraph::from_geojson(&json, 600.0, 600.0).unwrap(),
        zones: ZoneMap::new(600.0, 600.0, 30.0),
        manifest,
        landcover: None,
        terrain: None,
        buildings: vec![
            square(1, "apartments", -290.0, 10.0, 30.0, levels),
            square(2, "office", 260.0, 10.0, 30.0, 10.0),
        ],
    }
}

#[test]
fn car_share_falls_with_density() {
    let p = EconomyParams::default();
    let shares: Vec<f64> = [0.0, 5_000.0, 15_000.0, 50_000.0, 1e7]
        .iter()
        .map(|&d| car_share_for_density(d, &p))
        .collect();
    assert_eq!(shares[0], p.car_share_max);
    assert!(shares.windows(2).all(|w| w[1] < w[0]));
    assert!((shares[2] - (p.car_share_min + p.car_share_max) / 2.0).abs() < 1e-12);
    assert!(shares[4] - p.car_share_min < 0.01);

    // 같은 아파트라도 층수가 높아 밀도가 크면 차 통근 비율이 낮다
    let dp = DemandParams {
        max_access_m: 100.0,
        ..DemandParams::default()
    };
    let run = |levels| {
        let mut s = Simulation::new(world(levels));
        s.add_building_demand_at(&LandUseParams::default(), &dp, 1, 0)
    };
    let (low, high) = (run(2.0), run(30.0));
    assert!(high.mean_car_share < low.mean_car_share);
}

#[test]
fn land_value_rises_near_major_roads_and_parks() {
    let mut w = world(5.0);
    let p = EconomyParams::default();
    let lv = land_values(&w, &p);
    let z = w.zones.clone();
    let at = |lv: &Vec<f64>, x: f64, y: f64| {
        let (r, c) = z.cell_at(x, y).unwrap();
        lv[(r * z.cols + c) as usize]
    };
    let near = at(&lv, 0.0, 10.0);
    let far = at(&lv, 0.0, -280.0);
    assert!(near > far, "간선 옆이 더 비쌈: {near} vs {far}");

    let cell = z.cell_at(0.0, -280.0).unwrap();
    w.zones.set(&[cell], Some(Zone::Park));
    let with_park = at(&land_values(&w, &p), 0.0, -280.0);
    assert!((with_park / far - (1.0 + p.green_weight)).abs() < 1e-9);
}

#[test]
fn new_major_road_raises_nearby_land_value() {
    let p = EconomyParams::default();
    let mut s = Simulation::new(world(5.0));
    let before = land_values(&s.world, &p);
    s.submit(Command::AddRoad {
        from: RoadEnd::Point(Point {
            x: -300.0,
            y: -240.0,
        }),
        to: RoadEnd::Point(Point {
            x: 300.0,
            y: -240.0,
        }),
        highway: "tertiary".into(),
        lanes: Some(2),
        oneway: false,
    });
    s.step(0);
    let after = land_values(&s.world, &p);
    let z = &s.world.zones;
    let (r, c) = z.cell_at(0.0, -255.0).unwrap();
    let i = (r * z.cols + c) as usize;
    assert!(after[i] > before[i]);
    assert!(after.iter().zip(&before).all(|(a, b)| a >= b));
}

#[test]
fn budget_responds_to_tax_rate_and_roads() {
    let w = world(5.0);
    let p = EconomyParams::default();
    let base = season_budget(&w, &p, 0.0, 0.0);
    assert!(base.property_tax > 0.0 && base.road_upkeep > 0.0);
    let double = season_budget(
        &w,
        &EconomyParams {
            property_tax_rate: p.property_tax_rate * 2.0,
            ..p.clone()
        },
        0.0,
        0.0,
    );
    // 세율 두 배: 토지가치는 자본화로 (r + t) / (r + 2t)배, 세수는 그만큼 덜 늘어남 (r = 0.05, t = 0.002)
    let cap = (0.05 + 0.002) / (0.05 + 0.004);
    assert!((double.mean_land_value / base.mean_land_value - cap).abs() < 1e-9);
    assert!((double.property_tax / base.property_tax - 2.0 * cap).abs() < 1e-9);
    assert!(
        double.property_tax > base.property_tax && double.mean_land_value < base.mean_land_value
    );
    // 정책 비용이 세수보다 크면 적자가 부채로 쌓인다
    let costly = season_budget(&w, &p, base.property_tax * 10.0, 100.0);
    assert!(costly.balance < 0.0 && costly.debt_after > 100.0);
    let _ = ZoneArea::Cells(vec![]);
}

/// 칸 나누기로 찾은 가장 가까운 간선 거리가 모든 선분을 다 본 값과 같은지 (평택역 맵, ADR 0009).
#[test]
fn land_values_match_brute_force_on_pyeongtaek() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../maps/pyeongtaek-station");
    let w = dongne_world::load_map(&dir).unwrap();
    let p = EconomyParams::default();
    let fast = land_values(&w, &p);
    let segs: Vec<((f64, f64), (f64, f64))> = w
        .road_graph
        .edges
        .iter()
        .filter(|e| !e.removed && dongne_sim_core::traffic::is_major_road(&e.highway))
        .flat_map(|e| e.points.windows(2).map(|s| (s[0], s[1])))
        .collect();
    let cap = (p.capitalization_discount + p.reference_tax_rate)
        / (p.capitalization_discount + p.property_tax_rate);
    let z = &w.zones;
    for r in 0..z.rows {
        for c in 0..z.cols {
            let (x, y) = z.cell_center(r, c);
            let d = segs
                .iter()
                .map(|&(a, b)| {
                    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
                    let l2 = vx * vx + vy * vy;
                    let t = if l2 > 0.0 {
                        (((x - a.0) * vx + (y - a.1) * vy) / l2).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    dongne_world::road_graph::norm(a.0 + vx * t - x, a.1 + vy * t - y)
                })
                .fold(f64::INFINITY, f64::min);
            let want =
                p.base_land_value * (1.0 + p.access_weight / (1.0 + d / p.access_distance_m)) * cap;
            assert_eq!(fast[(r * z.cols + c) as usize], want, "셀 ({r}, {c})");
        }
    }
}

/// 3단계 #78: 도로를 놓으면 건설비만큼 잔액이 바로 줄고, 계절이 지나면 수지가 잔액에 더해진다.
#[test]
fn cash_drops_with_new_road_and_follows_season_balance() {
    let mut s = Simulation::new(world(5.0));
    let start = s.cash();
    assert_eq!(start, EconomyParams::default().starting_cash);
    s.submit(Command::AddRoad {
        from: RoadEnd::Point(Point {
            x: -300.0,
            y: -240.0,
        }),
        to: RoadEnd::Point(Point {
            x: 300.0,
            y: -240.0,
        }),
        highway: "residential".into(),
        lanes: Some(2),
        oneway: false,
    });
    s.step(0);
    // 600 m × 2차선 = 1.2 차선 km
    let cost = 1.2 * EconomyParams::default().road_build_cost_per_lane_km;
    assert!(
        (start - s.cash() - cost).abs() < 1.0,
        "잔액 {} → {}",
        start,
        s.cash()
    );
    let r = s.run_season(&dongne_sim_core::demand::DemandParams::default(), 1);
    assert!((r.budget.policy_cost - cost).abs() < 1.0);
    assert!((s.cash() - (start + r.budget.balance)).abs() < 1.0);
}

/// 3단계 #85: 보상금은 잔액에 바로 더해지고, 잘못된 금액·빈 이유는 거부된다.
#[test]
fn grant_adds_cash_and_rejects_bad_input() {
    let mut s = Simulation::new(world(5.0));
    let start = s.cash();
    for (amount, reason) in [
        (5e8, "목표 달성"),
        (-1.0, "음수"),
        (2e10, "너무 큼"),
        (1e8, " "),
    ] {
        s.submit(Command::Grant {
            amount,
            reason: reason.into(),
        });
    }
    s.step(0);
    assert!((s.cash() - start - 5e8).abs() < 1.0);
    let rejected = s
        .outcomes
        .iter()
        .filter(|o| matches!(o.result, dongne_api::CommandResult::Rejected { .. }))
        .count();
    assert_eq!(rejected, 3);
}
