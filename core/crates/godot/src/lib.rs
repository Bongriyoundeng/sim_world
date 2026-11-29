//! Godot 바인딩. 클라이언트(GDScript)는 `DongneWorld`로 맵 패키지를 읽고 시뮬레이션을 진행한다.
//!
//! 좌표는 맵 패키지와 같은 로컬 미터(x 동쪽, y 북쪽). Godot 3D로 옮길 때는 (x, 높이, -y)로 쓴다.

use godot::prelude::*;

use dongne_sim_core::demand::DemandParams;
use dongne_sim_core::{Command, Simulation, TICK_MS};
use dongne_world::Zone;

struct DongneExtension;

#[gdextension]
unsafe impl ExtensionLibrary for DongneExtension {}

/// 맵 패키지 하나와 그 시뮬레이션.
#[derive(GodotClass)]
#[class(base = RefCounted, init)]
pub struct DongneWorld {
    sim: Option<Simulation>,
    error: String,
    base: Base<RefCounted>,
}

fn v2(p: (f64, f64)) -> Vector2 {
    Vector2::new(p.0 as f32, p.1 as f32)
}

impl DongneWorld {
    fn sim(&self) -> Option<&Simulation> {
        self.sim.as_ref()
    }
}

#[godot_api]
impl DongneWorld {
    /// 맵 패키지 폴더(절대 경로)를 읽는다. 실패하면 false, 이유는 `last_error()`.
    #[func]
    fn load_map(&mut self, path: GString) -> bool {
        let dir = std::path::PathBuf::from(path.to_string());
        match dongne_world::load_map(&dir) {
            Ok(world) => {
                self.sim = Some(Simulation::new(world));
                self.error.clear();
                true
            }
            Err(e) => {
                self.sim = None;
                self.error = format!("{}: {e}", dir.display());
                false
            }
        }
    }

    #[func]
    fn last_error(&self) -> GString {
        GString::from(self.error.as_str())
    }

    #[func]
    fn is_loaded(&self) -> bool {
        self.sim.is_some()
    }

    #[func]
    fn map_name(&self) -> GString {
        self.sim()
            .map(|s| GString::from(s.world.manifest.name.as_str()))
            .unwrap_or_default()
    }

    /// 맵 범위 (m): (가로, 세로). origin이 가운데.
    #[func]
    fn extent(&self) -> Vector2 {
        self.sim()
            .map(|s| {
                v2((
                    s.world.manifest.extent_m.width,
                    s.world.manifest.extent_m.height,
                ))
            })
            .unwrap_or_default()
    }

    /// 높이맵 파일 이름 (맵 폴더 기준).
    #[func]
    fn terrain_file(&self) -> GString {
        self.sim()
            .map(|s| GString::from(s.world.manifest.terrain.file.as_str()))
            .unwrap_or_default()
    }

    /// 높이맵 고도 범위 (m): (최저, 최고). 픽셀 0 → 최저, 최댓값 → 최고.
    #[func]
    fn terrain_range(&self) -> Vector2 {
        self.sim()
            .map(|s| {
                let t = &s.world.manifest.terrain;
                v2((t.min_elevation_m, t.max_elevation_m))
            })
            .unwrap_or_default()
    }

    #[func]
    fn terrain_resolution(&self) -> f64 {
        self.sim()
            .map(|s| s.world.manifest.terrain.resolution_m)
            .unwrap_or(0.0)
    }

    /// 도로 엣지 수 (없앤 도로 포함, `road_removed`로 확인).
    #[func]
    fn road_count(&self) -> i64 {
        self.sim()
            .map(|s| s.world.road_graph.edges.len() as i64)
            .unwrap_or(0)
    }

    /// 도로 엣지의 선 (로컬 미터).
    #[func]
    fn road_points(&self, edge: i64) -> PackedVector2Array {
        let mut out = PackedVector2Array::new();
        if let Some(e) = self
            .sim()
            .and_then(|s| s.world.road_graph.edges.get(edge as usize))
        {
            for &p in &e.points {
                out.push(v2(p));
            }
        }
        out
    }

    /// 도로 유형 (OSM highway).
    #[func]
    fn road_highway(&self, edge: i64) -> GString {
        self.sim()
            .and_then(|s| s.world.road_graph.edges.get(edge as usize))
            .map(|e| GString::from(e.highway.as_str()))
            .unwrap_or_default()
    }

    /// 양방향 합계 차선 수.
    #[func]
    fn road_lanes(&self, edge: i64) -> i64 {
        self.sim()
            .and_then(|s| s.world.road_graph.edges.get(edge as usize))
            .map(|e| (e.lanes_forward + e.lanes_backward) as i64)
            .unwrap_or(0)
    }

    #[func]
    fn road_removed(&self, edge: i64) -> bool {
        self.sim()
            .and_then(|s| s.world.road_graph.edges.get(edge as usize))
            .is_none_or(|e| e.removed)
    }

    #[func]
    fn building_count(&self) -> i64 {
        self.sim()
            .map(|s| s.world.buildings.len() as i64)
            .unwrap_or(0)
    }

    /// 건물 바닥 다각형 (로컬 미터, 닫는 점 없음).
    #[func]
    fn building_footprint(&self, i: i64) -> PackedVector2Array {
        let mut out = PackedVector2Array::new();
        if let Some(b) = self.sim().and_then(|s| s.world.buildings.get(i as usize)) {
            for &p in &b.footprint {
                out.push(v2(p));
            }
        }
        out
    }

    /// 건물 표시 높이 (m). 태그가 없으면 유형별 기본값(가정).
    #[func]
    fn building_height(&self, i: i64) -> f64 {
        self.sim()
            .and_then(|s| s.world.buildings.get(i as usize))
            .map(|b| b.height_m)
            .unwrap_or(0.0)
    }

    /// 건물 OSM `building` 값 (yes, apartments, school, …). 표시 분류에 쓴다.
    #[func]
    fn building_kind(&self, i: i64) -> GString {
        self.sim()
            .and_then(|s| s.world.buildings.get(i as usize))
            .map(|b| GString::from(b.kind.as_str()))
            .unwrap_or_default()
    }

    /// 건물 OSM id. 표시 변형(색 고르기 등)을 건물마다 고정하는 씨앗으로 쓴다.
    #[func]
    fn building_osm_id(&self, i: i64) -> i64 {
        self.sim()
            .and_then(|s| s.world.buildings.get(i as usize))
            .map(|b| b.osm_id)
            .unwrap_or(0)
    }

    /// n틱(1틱 = 100 ms) 진행.
    #[func]
    fn step(&mut self, n_ticks: i64) {
        if let Some(s) = self.sim.as_mut() {
            s.step(n_ticks.max(0) as u64);
        }
    }

    #[func]
    fn tick(&self) -> i64 {
        self.sim().map(|s| s.tick() as i64).unwrap_or(0)
    }

    /// 시뮬레이션 시각 (초, 자정 = 0).
    #[func]
    fn time_s(&self) -> f64 {
        self.sim()
            .map(|s| (s.tick() * TICK_MS) as f64 / 1000.0)
            .unwrap_or(0.0)
    }

    /// 도로 위 차량: [id, x, y, 진행 방향(라디안), …] (로컬 미터, 4개씩).
    #[func]
    fn vehicle_positions(&self) -> PackedFloat32Array {
        let mut out = PackedFloat32Array::new();
        let Some(s) = self.sim() else {
            return out;
        };
        let g = &s.world.road_graph;
        for (v, lane, d) in s.traffic.lane_positions(g) {
            let l = &g.lanes[lane as usize];
            if let Some((x, y, h)) = g.lane_point(l.edge, l.forward, l.index, d, LANE_WIDTH_M) {
                for f in [v as f32, x as f32, y as f32, h as f32] {
                    out.push(f);
                }
            }
        }
        out
    }

    /// 명령(JSON 문자열, schema/commands 형식)을 넣고 번호를 돌려준다. 형식이 틀리면 -1.
    /// 다음 step에서 적용되고, 결과는 `outcomes_json()`.
    #[func]
    fn submit(&mut self, command_json: GString) -> i64 {
        let Some(s) = self.sim.as_mut() else {
            return -1;
        };
        match serde_json::from_str::<Command>(&command_json.to_string()) {
            Ok(c) => s.submit(c) as i64,
            Err(e) => {
                self.error = format!("명령 형식 오류: {e}");
                -1
            }
        }
    }

    /// 정책 명령(JSON)을 적용하지 않고 미리 본다 (3단계 #82).
    /// {"ok": true, "cells", "cost", "property_tax_change"} 또는 {"ok": false, "reason"}.
    #[func]
    fn preview(&self, command_json: GString) -> GString {
        let Some(s) = self.sim() else {
            return GString::new();
        };
        let j = match serde_json::from_str::<Command>(&command_json.to_string())
            .map_err(|e| format!("명령 형식 오류: {e}"))
            .and_then(|c| s.preview(&c))
        {
            Ok(p) => serde_json::json!({
                "ok": true, "cells": p.cells, "cost": p.cost,
                "property_tax_change": p.property_tax_change,
            }),
            Err(reason) => serde_json::json!({"ok": false, "reason": reason}),
        };
        GString::from(j.to_string().as_str())
    }

    /// 지금 재산세율 (연, 실효).
    #[func]
    fn tax_rate(&self) -> f64 {
        self.sim()
            .map(|s| s.economy.property_tax_rate)
            .unwrap_or(0.0)
    }

    /// 지금까지 처리한 명령 결과 (JSON 배열).
    #[func]
    fn outcomes_json(&self) -> GString {
        self.sim()
            .map(|s| {
                GString::from(
                    serde_json::to_string(&s.outcomes)
                        .unwrap_or_default()
                        .as_str(),
                )
            })
            .unwrap_or_default()
    }

    /// 구역 셀: [행, 열, 구역(0 주거, 1 상업, 2 업무, 3 공원), …] (3개씩).
    #[func]
    fn zone_cells(&self) -> PackedInt32Array {
        let mut out = PackedInt32Array::new();
        if let Some(s) = self.sim() {
            for (r, c, z) in s.world.zones.zoned() {
                let zi = match z {
                    Zone::Residential => 0,
                    Zone::Commercial => 1,
                    Zone::Office => 2,
                    Zone::Park => 3,
                };
                for v in [r as i32, c as i32, zi] {
                    out.push(v);
                }
            }
        }
        out
    }

    /// 좌표가 들어 있는 구역 셀 (행, 열). 맵 밖이면 (-1, -1).
    #[func]
    fn cell_at(&self, p: Vector2) -> Vector2i {
        self.sim()
            .and_then(|s| s.world.zones.cell_at(p.x as f64, p.y as f64))
            .map(|(r, c)| Vector2i::new(r as i32, c as i32))
            .unwrap_or(Vector2i::new(-1, -1))
    }

    /// 좌표에서 `max_m` 안의 가장 가까운 도로 엣지. 없으면 -1.
    #[func]
    fn nearest_edge(&self, p: Vector2, max_m: f64) -> i64 {
        self.sim()
            .and_then(|s| {
                s.world
                    .road_graph
                    .nearest_edge(p.x as f64, p.y as f64, max_m)
            })
            .map_or(-1, |e| e as i64)
    }

    /// 무작위 통행 n개 예약 (출발은 지금부터 `window_s`초 안). 예약한 수.
    #[func]
    fn add_random_trips(&mut self, n: i64, seed: i64, window_s: f64) -> i64 {
        let Some(s) = self.sim.as_mut() else {
            return 0;
        };
        let start = s.tick() * TICK_MS;
        let before = s.traffic.vehicles.len();
        let added = s.add_random_trips(n.max(0) as usize, seed as u64, (window_s * 1000.0) as u64);
        // 출발 시각을 지금 이후로 옮긴다 (add_random_trips는 0 ms 기준)
        for v in &mut s.traffic.vehicles[before..] {
            v.depart_ms += start;
        }
        added as i64
    }

    /// 지금 구역 맵에서 출퇴근 통행을 만든다. 요약 JSON.
    #[func]
    fn add_commute(&mut self, seed: i64) -> GString {
        let Some(s) = self.sim.as_mut() else {
            return GString::new();
        };
        let r = s.add_commute(&DemandParams::default(), seed as u64);
        GString::from(
            format!(
                r#"{{"commuters":{},"trips":{},"same_node":{},"unroutable":{}}}"#,
                r.demand.commuters, r.trips, r.same_node, r.unroutable
            )
            .as_str(),
        )
    }

    /// 계절 진행·사건일 수요에 건물 기반 통행(#36)을 더할지 (3단계 #77, 게임은 켠다).
    #[func]
    fn set_building_demand(&mut self, on: bool) {
        if let Some(s) = self.sim.as_mut() {
            s.building_demand = on;
        }
    }

    /// 건물 용도·연면적으로 오늘(지금 날짜 자정 기준) 하루의 출퇴근·방문 차량 통행을 만든다 (#36).
    /// 자정에 부르는 것을 전제로 한다 (그보다 늦으면 지난 출발 통행은 지금 바로 출발한다).
    /// 요약 JSON: 거주자·종사자·통행 수.
    #[func]
    fn add_building_demand(&mut self, seed: i64) -> GString {
        let Some(s) = self.sim.as_mut() else {
            return GString::new();
        };
        let day_start = s.day() as u64 * dongne_sim_core::demand::DAY_MS;
        let r = s.add_building_demand_at(
            &dongne_world::land_use::LandUseParams::default(),
            &DemandParams::default(),
            seed as u64,
            day_start,
        );
        GString::from(
            serde_json::json!({
                "residents": r.residents, "workers": r.workers,
                "car_commuters": r.car_commuters, "visit_trips": r.visit_trips,
                "trips": r.trips, "buildings_used": r.buildings_used,
            })
            .to_string()
            .as_str(),
        )
    }

    /// 한 계절 진행 (ADR 0007 대표일 방식). 보고서 JSON.
    #[func]
    fn run_season(&mut self, seed: i64) -> GString {
        let Some(s) = self.sim.as_mut() else {
            return GString::new();
        };
        let r = s.run_season(&DemandParams::default(), seed as u64);
        GString::from(r.to_json().to_string().as_str())
    }

    /// 기후 시나리오 JSON(schema/climate)을 넣는다. 이후 계절 보고서에 `climate`가 붙는다. 실패하면 false.
    #[func]
    fn set_climate_json(&mut self, json: GString) -> bool {
        let Some(s) = self.sim.as_mut() else {
            return false;
        };
        match serde_json::from_str::<dongne_sim_core::climate::ClimateScenario>(&json.to_string())
            .map_err(|e| e.to_string())
            .and_then(|c| c.validate().map(|_| c))
        {
            Ok(c) => {
                s.climate = Some(c);
                true
            }
            Err(e) => {
                self.error = format!("기후 시나리오: {e}");
                false
            }
        }
    }

    /// 격자 크기 (행, 열). 셀 값 배열은 행 우선, 행 0 = 북쪽.
    #[func]
    fn grid_size(&self) -> Vector2i {
        self.sim()
            .map(|s| Vector2i::new(s.world.zones.rows as i32, s.world.zones.cols as i32))
            .unwrap_or_default()
    }

    /// 그날 최고기온 `tmax_c`의 셀 기온 (°C, 폭염 격자 #39).
    #[func]
    fn heat_cells(&self, tmax_c: f64) -> PackedFloat32Array {
        self.sim()
            .map(|s| {
                let h = dongne_sim_core::heat::heat(
                    &s.world,
                    tmax_c,
                    &dongne_sim_core::heat::HeatParams::default(),
                );
                h.cell_c.iter().map(|&v| v as f32).collect()
            })
            .unwrap_or_default()
    }

    /// 시간별 강수량 24개(mm/h)의 셀 최대 수심 (m, 침수 격자 #40).
    #[func]
    fn flood_depths(&self, rain_mm_per_h: PackedFloat32Array) -> PackedFloat32Array {
        self.sim()
            .map(|s| {
                let rain: Vec<f64> = rain_mm_per_h.as_slice().iter().map(|&v| v as f64).collect();
                let f = dongne_sim_core::flood::flood(
                    &s.world,
                    &rain,
                    &dongne_sim_core::flood::FloodParams::default(),
                );
                f.max_depth_m.iter().map(|&v| v as f32).collect()
            })
            .unwrap_or_default()
    }

    /// 엣지별 지금 혼잡도: 그 엣지 차선의 차량 수 ÷ 차선 용량 합 (0 = 빈 도로, 1 = 꽉 참).
    #[func]
    fn edge_load(&self) -> PackedFloat32Array {
        self.sim()
            .map(|s| {
                let g = &s.world.road_graph;
                let mut load = vec![(0.0f32, 0.0f32); g.edges.len()];
                for l in &g.lanes {
                    let e = &mut load[l.edge as usize];
                    e.0 += s.traffic.lane_occupancy(l.id) as f32;
                    e.1 += s.traffic.lane_capacity(l.id) as f32;
                }
                load.iter()
                    .map(|&(n, c)| if c > 0.0 { (n / c).min(1.0) } else { 0.0 })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 결정론 상태 해시 (16자리 16진수).
    #[func]
    fn state_hash(&self) -> GString {
        self.sim()
            .map(|s| GString::from(s.state_hash_hex().as_str()))
            .unwrap_or_default()
    }

    /// 시민 만족도 (3단계 #79). `day`에 출발한 통행으로 통근 점수를, 시간별 강수량 24개
    /// `rain_mm_per_h`(비어 있거나 모두 0이면 침수 없음)로 침수 점수를 매긴다.
    /// JSON: mean·factors·trips_used·residents, cells(셀 만족도, 행 우선, 주민 없으면 -1).
    #[func]
    fn satisfaction(&self, day: i64, rain_mm_per_h: PackedFloat32Array) -> GString {
        let Some(s) = self.sim() else {
            return GString::new();
        };
        let rain: Vec<f64> = rain_mm_per_h.as_slice().iter().map(|&v| v as f64).collect();
        let depths = rain.iter().any(|&r| r > 0.0).then(|| {
            dongne_sim_core::flood::flood(
                &s.world,
                &rain,
                &dongne_sim_core::flood::FloodParams::default(),
            )
            .max_depth_m
        });
        let r = s.satisfaction(
            day.max(0) as u32,
            depths.as_deref(),
            &dongne_sim_core::satisfaction::SatisfactionParams::default(),
        );
        let mut j = r.summary_json();
        j["cells"] = serde_json::json!(r
            .cell_score
            .iter()
            .map(|&v| (v * 10.0).round() / 10.0)
            .collect::<Vec<_>>());
        GString::from(j.to_string().as_str())
    }

    /// 지금 상태를 저장용 바이트로 (3단계 #94, 압축된 스냅샷).
    #[func]
    fn save_bytes(&self) -> PackedByteArray {
        self.sim()
            .map(|s| PackedByteArray::from(s.save_bytes().as_slice()))
            .unwrap_or_default()
    }

    /// 같은 맵을 읽은 상태에 저장 바이트를 덮어쓴다. 실패하면 false, 이유는 `last_error()`.
    #[func]
    fn load_bytes(&mut self, bytes: PackedByteArray) -> bool {
        let Some(s) = self.sim.as_mut() else {
            return false;
        };
        match s.load_bytes(bytes.as_slice()) {
            Ok(()) => true,
            Err(e) => {
                self.error = e;
                false
            }
        }
    }

    /// 토지 피복 셀 값 (행 우선, 행 0 = 북쪽): `kind` = "canopy"·"permeable"·"impervious"·"water".
    /// 정책 표시(3단계 #83)에 쓴다. 토지 피복이 없으면 빈 배열.
    #[func]
    fn landcover_cells(&self, kind: GString) -> PackedFloat32Array {
        self.sim()
            .and_then(|s| s.world.landcover.as_ref())
            .map(|l| {
                let g = match kind.to_string().as_str() {
                    "canopy" => &l.canopy,
                    "permeable" => &l.permeable,
                    "impervious" => &l.impervious,
                    "water" => &l.water,
                    _ => return PackedFloat32Array::new(),
                };
                g.values.iter().copied().collect()
            })
            .unwrap_or_default()
    }

    /// 좌표의 건물 번호 (바닥 안, 없으면 `max_m` 안 가장 가까운 무게중심). 없으면 -1 (3단계 #86).
    #[func]
    fn building_at(&self, p: Vector2, max_m: f64) -> i64 {
        self.sim()
            .and_then(|s| s.building_at(p.x as f64, p.y as f64, max_m))
            .map_or(-1, |i| i as i64)
    }

    /// 건물 정보 JSON (용도·연면적·주민·일자리·방문, 그 셀 만족도와 항목별 점수). `rain_mm_per_h`는
    /// `satisfaction`과 같음 (3단계 #86).
    #[func]
    fn building_info(&self, i: i64, day: i64, rain_mm_per_h: PackedFloat32Array) -> GString {
        let Some(s) = self.sim() else {
            return GString::new();
        };
        let rain: Vec<f64> = rain_mm_per_h.as_slice().iter().map(|&v| v as f64).collect();
        let depths = rain.iter().any(|&r| r > 0.0).then(|| {
            dongne_sim_core::flood::flood(
                &s.world,
                &rain,
                &dongne_sim_core::flood::FloodParams::default(),
            )
            .max_depth_m
        });
        s.building_info(i.max(0) as usize, day.max(0) as u32, depths.as_deref())
            .map(|j| GString::from(j.to_string().as_str()))
            .unwrap_or_default()
    }

    /// `day`(0부터) 하루의 탄소 배출 추정 JSON: vehicle_km·traffic_t·building_t·total_t (3단계 #80).
    #[func]
    fn carbon_json(&self, day: i64) -> GString {
        self.sim()
            .map(|s| {
                let r = s.carbon(
                    day.max(0) as u32,
                    &dongne_sim_core::carbon::CarbonParams::default(),
                );
                GString::from(r.to_json().to_string().as_str())
            })
            .unwrap_or_default()
    }

    /// 예산 잔액 (원). 시작 자금 + 계절 수지 합 − 아직 반영 안 한 공사·정책 비용 (3단계 #78).
    #[func]
    fn cash(&self) -> f64 {
        self.sim().map(|s| s.cash()).unwrap_or(0.0)
    }

    /// 지금 날짜 (0부터).
    #[func]
    fn day(&self) -> i64 {
        self.sim().map(|s| s.day() as i64).unwrap_or(0)
    }

    /// 교통 통계 JSON: 차량 수, 도착 수, 평균·최장 이동 시간(초).
    #[func]
    fn traffic_json(&self) -> GString {
        self.sim()
            .map(|s| {
                let t = s.traffic.stats();
                GString::from(
                    format!(
                        r#"{{"vehicles":{},"arrived":{},"mean_travel_s":{:.1},"max_travel_s":{:.1}}}"#,
                        t.vehicles, t.arrived, t.mean_travel_s, t.max_travel_s
                    )
                    .as_str(),
                )
            })
            .unwrap_or_default()
    }
}

/// 표시용 차로 폭 (m). docs/design/research-log.md#road-width
const LANE_WIDTH_M: f64 = 3.0;
