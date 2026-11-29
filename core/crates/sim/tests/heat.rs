//! 폭염 격자 (#39): 녹지가 불투수보다 시원함, 공원 구역 냉각, 확산, 노출 인구, 평택역 맵.

use std::path::PathBuf;

use dongne_sim_core::climate::ClimateScenario;
use dongne_sim_core::heat::{heat, HeatParams};
use dongne_sim_core::{DemandParams, Simulation};
use dongne_world::rasters::{Grid, LandCover};
use dongne_world::{load_map, parse_manifest, RoadGraph, World, Zone, ZoneMap};

/// 150 m × 150 m (5×5 셀). 서쪽 두 열은 불투수 100%, 동쪽 두 열은 수관 100%, 가운데 열은 반반.
fn world() -> World {
    let manifest = parse_manifest(
        r#"{"format_version":0,"name":"t","origin":{"lat":0,"lon":0},"crs":"local-meters",
        "extent_m":{"width":150,"height":150},
        "terrain":{"file":"terrain.png","resolution_m":30,"min_elevation_m":0,"max_elevation_m":1},
        "attribution":["test"]}"#,
    )
    .unwrap();
    let grid = |f: &dyn Fn(u32) -> f32| Grid {
        rows: 5,
        cols: 5,
        values: (0..25).map(|i| f(i % 5)).collect(),
    };
    World {
        road_graph: RoadGraph::from_geojson(
            r#"{"type":"FeatureCollection","features":[]}"#,
            150.0,
            150.0,
        )
        .unwrap(),
        zones: ZoneMap::new(150.0, 150.0, 30.0),
        manifest,
        buildings: vec![],
        landcover: Some(LandCover {
            impervious: grid(&|c| match c {
                0 | 1 => 1.0,
                2 => 0.5,
                _ => 0.0,
            }),
            canopy: grid(&|c| match c {
                3 | 4 => 1.0,
                2 => 0.5,
                _ => 0.0,
            }),
            water: grid(&|_| 0.0),
            permeable: grid(&|_| 0.0),
        }),
        terrain: None,
    }
}

#[test]
fn green_cells_are_cooler_than_paved() {
    let w = world();
    let p = HeatParams::default();
    let h = heat(&w, 33.0, &p);
    let at = |r: u32, c: u32| h.cell_c[(r * 5 + c) as usize];
    assert!(at(2, 0) > at(2, 2) && at(2, 2) > at(2, 4));
    // 확산 없이 보면 정확히 +1.0 / −1.5
    let no_mix = heat(
        &w,
        33.0,
        &HeatParams {
            diffusion: 0.0,
            ..p.clone()
        },
    );
    assert!((no_mix.cell_c[0] - 34.0).abs() < 1e-9);
    assert!((no_mix.cell_c[4] - 31.5).abs() < 1e-9);
    // 33 °C 기준: 불투수 두 열만 넘음 (반반 열은 33 + 0.5 − 0.75 = 32.75)
    assert_eq!(no_mix.cells_over_threshold, 10);
    // 거주자가 없으니 노출·부담 0
    assert_eq!(no_mix.heat_burden, 0.0);
}

#[test]
fn park_zone_cools_and_diffusion_spreads() {
    let mut w = world();
    let p = HeatParams {
        diffusion: 0.0,
        ..HeatParams::default()
    };
    let before = heat(&w, 33.0, &p).cell_c[0];
    w.zones.set(&[(0, 0)], Some(Zone::Park));
    let after = heat(&w, 33.0, &p).cell_c[0];
    assert!((before - after - p.park_cooling_c).abs() < 1e-9);
    // 확산이 있으면 시원한 공원 셀 옆 셀도 조금 시원해진다
    let mixed = HeatParams::default();
    let mut w2 = world();
    let base = heat(&w2, 33.0, &mixed).cell_c[1];
    w2.zones.set(&[(0, 0)], Some(Zone::Park));
    assert!(heat(&w2, 33.0, &mixed).cell_c[1] < base);
}

#[test]
fn pyeongtaek_heat_exposure() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    let w = load_map(&dir).unwrap();
    assert!(
        w.landcover.is_some() && w.terrain.is_some(),
        "맵 패키지 격자 읽기"
    );
    let p = HeatParams::default();
    for tmax in [31.0, 33.0, 35.0] {
        let h = heat(&w, tmax, &p);
        println!(
            "최고 {tmax} °C → 셀 평균 {:.2} °C, 최고 {:.2} °C, 기준 이상 셀 {} / 2500, 노출 거주자 {:.0}명 (가중 {:.0})",
            h.mean_c, h.max_c, h.cells_over_threshold, h.exposed_residents, h.weighted_exposure
        );
        assert!(
            h.max_c > tmax,
            "불투수가 많은 원도심은 그날 최고보다 더운 셀이 있음"
        );
    }
    let (mild, hot) = (heat(&w, 31.0, &p), heat(&w, 35.0, &p));
    assert!(hot.exposed_residents > mild.exposed_residents);
}

#[test]
fn summer_season_reports_heat_and_park_lowers_burden() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-station");
    let scenario: ClimateScenario = serde_json::from_str(include_str!(
        "../../../../schema/climate/examples/synthetic.json"
    ))
    .unwrap();
    let run = |park: bool| {
        let mut sim = Simulation::new(load_map(&dir).unwrap());
        sim.climate = Some(scenario.clone());
        if park {
            // 원도심 한가운데 10×10 셀(300 m × 300 m)을 공원으로
            let cells: Vec<(u32, u32)> = (20..30)
                .flat_map(|r| (20..30).map(move |c| (r, c)))
                .collect();
            sim.world.zones.set(&cells, Some(Zone::Park));
        }
        let p = DemandParams {
            residents_per_cell: 0,
            ..DemandParams::default()
        };
        let spring = sim.run_season(&p, 1);
        let summer = sim.run_season(&p, 1);
        (spring, summer)
    };
    let (spring, summer) = run(false);
    let c = spring.climate.unwrap();
    assert_eq!((c.year, c.season_of_year), (2026, 0));
    assert!(c.heat_typical.is_none(), "봄에는 폭염 격자 없음");
    let c = summer.climate.unwrap();
    assert_eq!(c.season_of_year, 1);
    assert_eq!(c.heatwave_days, 15);
    let typical = c.heat_typical.unwrap();
    assert!((typical.tmax_c - 31.0).abs() < 1e-9);
    let (name, hot) = &c.heat_events[0];
    println!(
        "{name}: 최고 {:.1} °C, 노출 {:.0}명, 열 부담 {:.0}명·°C",
        hot.tmax_c, hot.exposed_residents, hot.heat_burden
    );
    assert!(hot.heat_burden > 0.0);
    let (_, summer_park) = run(true);
    let park_hot = &summer_park.climate.unwrap().heat_events[0].1;
    println!("공원 10×10 셀 후 열 부담 {:.0}명·°C", park_hot.heat_burden);
    assert!(park_hot.heat_burden < hot.heat_burden);
    assert!(park_hot.mean_c < hot.mean_c);
}
