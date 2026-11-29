//! 내수 침수 격자 모델 (2단계 #40). 설계: docs/design/climate.md "침수 모델".
//!
//! 10분 단계마다:
//! 1. 셀 유출 = C × 강우강도 × 시간 (합리식 Q = CiA를 셀 수심으로). C는 토지 피복에서.
//! 2. 하수: 도로가 지나는 셀과 그 이웃(하수관이 닿는 곳)은 C × 설계 강우강도만큼 빼낸다
//!    (관이 자기 셀 유출을 설계 강우까지 받도록 깔렸다고 봄).
//! 3. 남은 물은 수면(지면 + 수심)이 가장 낮은 이웃(D8)으로 흐른다. 하천 셀은 물을 받아 내보내고,
//!    맵 가장자리는 밖으로 빠진다.
//! 4. 도로가 지나는 셀의 수심이 통행 기준을 넘으면 그 시간 동안 도로 엣지를 막는다.
//!
//! 근거 (research-log.md#flood-grid): 유출계수 Iowa DOT 4A-5(포장 0.94, 잔디 0.22, 공원 0.21),
//! 통행 기준 0.3 m(미국 기상청: 흐르는 물 약 30 cm면 소형차가 떠내려감), 하수 설계 강우 50 mm/h는
//! 2026-07 평택 최대 시간당 54.5 mm에 통복동 도로 침수가 신고된 사례에 맞춘 가정.
//! 결정론: 사칙연산만 쓰고 셀 순서를 고정한다.

use dongne_world::road_graph::is_vehicle_road;
use dongne_world::{World, Zone};

#[derive(Debug, Clone, PartialEq)]
pub struct FloodParams {
    /// 불투수(포장·지붕) 유출계수 — Iowa DOT 4A-5 포장·건물 0.94
    pub c_impervious: f64,
    /// 투수(잔디·나지) 유출계수 — Iowa DOT 잔디(경사 0~2%) 0.22
    pub c_pervious: f64,
    /// 투수성 포장 유출계수 — 맞물림 투수 블록 0.30~0.50 중 위쪽 (research-log.md#climate-policy)
    pub c_permeable: f64,
    /// 공원 구역 셀 유출계수 상한 — Iowa DOT 공원 0.21
    pub c_park: f64,
    /// 하수관 설계 강우강도 (mm/h, 가정 — 평택 2026-07 사례에 맞춤)
    pub sewer_design_mm_per_h: f64,
    /// 도로 통행 불가 수심 (m) — 미국 기상청 "Turn Around Don't Drown" 12인치
    pub road_closure_depth_m: f64,
    /// 고인 물이 투수 면적으로 스며드는 속도 (mm/h) — NRCS NEH 630 7장 수문학적 토양군 C의
    /// 포화투수계수 하한 1.0 µm/s(= 3.6 mm/h). 도시 토양이 다져졌다고 보고 C군을 택함(가정)
    pub ponded_infiltration_mm_per_h: f64,
    /// 한 시간을 나누는 단계 수
    pub substeps_per_hour: u32,
    /// 단계마다 흐름 반복 횟수 (물이 여러 셀을 건너가게)
    pub flow_sweeps: u32,
}

impl Default for FloodParams {
    fn default() -> Self {
        Self {
            c_impervious: 0.94,
            c_pervious: 0.22,
            c_permeable: 0.5,
            c_park: 0.21,
            sewer_design_mm_per_h: 50.0,
            road_closure_depth_m: 0.3,
            ponded_infiltration_mm_per_h: 3.6,
            substeps_per_hour: 6,
            flow_sweeps: 8,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct FloodReport {
    pub rows: u32,
    pub cols: u32,
    /// 셀 최대 수심 (m), 행 0 = 북쪽
    pub max_depth_m: Vec<f64>,
    /// 시간별(0~23시 끝) 셀 수심의 최댓값 (m)
    pub peak_depth_by_hour: Vec<f64>,
    /// 시간별 통행 불가 엣지 (번호 순)
    pub closed_edges_by_hour: Vec<Vec<u32>>,
    /// 하루 동안 한 번이라도 막힌 엣지 수
    pub closed_edges: u32,
    /// 최대 수심이 0.1 m 이상인 셀 수
    pub cells_over_10cm: u32,
    /// 최대 수심이 통행 기준 이상인 셀 수
    pub cells_over_closure: u32,
    pub max_depth: f64,
    /// 맵 위에 고인 물 부피의 하루 최댓값 (m³)
    pub peak_volume_m3: f64,
    /// 비 총량 (mm)
    pub rain_total_mm: f64,
}

impl FloodReport {
    pub fn summary_json(&self) -> serde_json::Value {
        serde_json::json!({
            "max_depth_m": self.max_depth, "peak_volume_m3": self.peak_volume_m3, "cells_over_10cm": self.cells_over_10cm,
            "cells_over_closure": self.cells_over_closure, "closed_edges": self.closed_edges,
            "rain_total_mm": self.rain_total_mm,
            "peak_depth_by_hour": self.peak_depth_by_hour,
            "closed_edges_by_hour": self.closed_edges_by_hour.iter().map(Vec::len).collect::<Vec<_>>(),
            "closed_edge_ids": self.closed_edge_ids(),
            "deepest_cells": cells_json(&top_cells(&self.max_depth_m, self.cols, 5)),
        })
    }

    /// 하루 동안 한 번이라도 막힌 엣지 (번호 순).
    pub fn closed_edge_ids(&self) -> Vec<u32> {
        let mut v: Vec<u32> = self
            .closed_edges_by_hour
            .iter()
            .flatten()
            .copied()
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

/// 값이 큰 셀 `n`개 `(행, 열, 값)` (동률이면 셀 번호 순). 보좌관 브리핑의 지도 근거.
pub fn top_cells(values: &[f64], cols: u32, n: usize) -> Vec<(u32, u32, f64)> {
    let mut idx: Vec<usize> = (0..values.len()).collect();
    idx.sort_by(|&a, &b| values[b].total_cmp(&values[a]).then(a.cmp(&b)));
    idx.into_iter()
        .take(n)
        .map(|i| (i as u32 / cols, i as u32 % cols, values[i]))
        .collect()
}

/// `top_cells` 결과를 JSON 배열 `[[행, 열, 값], ...]`로.
pub fn cells_json(cells: &[(u32, u32, f64)]) -> serde_json::Value {
    cells
        .iter()
        .map(|&(r, c, v)| serde_json::json!([r, c, v]))
        .collect()
}

/// 셀 유출계수 (토지 피복 + 공원 구역). 하천 셀은 1.
pub fn runoff_coefficients(world: &World, p: &FloodParams) -> Vec<f64> {
    let z = &world.zones;
    let lc = world
        .landcover
        .as_ref()
        .filter(|l| l.impervious.rows == z.rows && l.impervious.cols == z.cols);
    let mut out = Vec::with_capacity((z.rows * z.cols) as usize);
    for r in 0..z.rows {
        for c in 0..z.cols {
            let (imp, wat, perm) = lc.map_or((0.0, 0.0, 0.0), |l| {
                (
                    (l.impervious.get(r, c) as f64).clamp(0.0, 1.0),
                    (l.water.get(r, c) as f64).clamp(0.0, 1.0),
                    (l.permeable.get(r, c) as f64).clamp(0.0, 1.0),
                )
            });
            let open = (1.0 - imp - wat - perm).max(0.0);
            let mut cv = imp * p.c_impervious + wat + perm * p.c_permeable + open * p.c_pervious;
            if z.get(r, c) == Some(Zone::Park) {
                cv = cv.min(p.c_park);
            }
            out.push(cv.min(1.0));
        }
    }
    out
}

/// 셀의 투수 면적 비율 (1 − 불투수 − 수면, 공원 구역은 최소 0.9 — 가정). 토지 피복이 없으면 1.
fn open_fraction(world: &World) -> Vec<f64> {
    let z = &world.zones;
    let lc = world
        .landcover
        .as_ref()
        .filter(|l| l.impervious.rows == z.rows && l.impervious.cols == z.cols);
    let mut out = Vec::with_capacity((z.rows * z.cols) as usize);
    for r in 0..z.rows {
        for c in 0..z.cols {
            let mut o = lc.map_or(1.0, |l| {
                (1.0 - (l.impervious.get(r, c) + l.water.get(r, c) + l.permeable.get(r, c)) as f64)
                    .clamp(0.0, 1.0)
            });
            if z.get(r, c) == Some(Zone::Park) {
                o = o.max(0.9);
            }
            out.push(o);
        }
    }
    out
}

/// 차량 도로(없앤 도로 제외)가 지나는 셀인지 (셀 번호 순 격자).
pub fn vehicle_road_cells(world: &World) -> Vec<bool> {
    let z = &world.zones;
    let mut out = vec![false; (z.rows * z.cols) as usize];
    for (e, cells) in world.road_graph.edges.iter().zip(edge_cells(world)) {
        if !e.removed && is_vehicle_road(&e.highway) {
            for i in cells {
                out[i as usize] = true;
            }
        }
    }
    out
}

/// 엣지마다 지나가는 셀 (5 m 간격 표본, 셀 번호 순).
pub fn edge_cells(world: &World) -> Vec<Vec<u32>> {
    let z = &world.zones;
    world
        .road_graph
        .edges
        .iter()
        .map(|e| {
            let mut cells = Vec::new();
            for w in e.points.windows(2) {
                let (a, b) = (w[0], w[1]);
                let len = dongne_world::road_graph::dist(a, b);
                let n = (len / 5.0).ceil().max(1.0) as u32;
                for k in 0..=n {
                    let t = k as f64 / n as f64;
                    if let Some((r, c)) = z.cell_at(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t) {
                        cells.push(r * z.cols + c);
                    }
                }
            }
            cells.sort_unstable();
            cells.dedup();
            cells
        })
        .collect()
}

/// 하루(0~23시) 시간별 강수량 `rain_mm_per_h`로 침수를 계산한다.
pub fn flood(world: &World, rain_mm_per_h: &[f64], p: &FloodParams) -> FloodReport {
    let zm = &world.zones;
    let (rows, cols) = (zm.rows, zm.cols);
    let n = (rows * cols) as usize;
    let ground: Vec<f64> = match world
        .terrain
        .as_ref()
        .filter(|t| t.rows == rows && t.cols == cols)
    {
        Some(t) => t.values.iter().map(|&v| v as f64).collect(),
        None => vec![0.0; n],
    };
    let water_cell: Vec<bool> = match world.landcover.as_ref() {
        Some(l) if l.water.rows == rows && l.water.cols == cols => {
            l.water.values.iter().map(|&w| w >= 0.5).collect()
        }
        _ => vec![false; n],
    };
    let cv = runoff_coefficients(world, p);
    let open = open_fraction(world);
    let ecells = edge_cells(world);
    // 하수관이 닿는 셀: 차량 도로가 지나는 셀과 그 3×3 이웃
    let road_cell = vehicle_road_cells(world);
    let mut served = vec![false; n];
    for r in 0..rows {
        for c in 0..cols {
            if road_cell[(r * cols + c) as usize] {
                for (rr, cc) in neighbors(r, c, rows, cols) {
                    served[(rr * cols + cc) as usize] = true;
                }
                served[(r * cols + c) as usize] = true;
            }
        }
    }

    let dt_h = 1.0 / p.substeps_per_hour.max(1) as f64;
    let mut depth = vec![0.0f64; n];
    let mut rep = FloodReport {
        rows,
        cols,
        max_depth_m: vec![0.0; n],
        rain_total_mm: rain_mm_per_h.iter().sum(),
        ..Default::default()
    };
    let mut ever_closed = std::collections::BTreeSet::new();
    for h in 0..24 {
        let rain_m = rain_mm_per_h.get(h).copied().unwrap_or(0.0) / 1000.0;
        let mut hour_max = vec![0.0f64; n];
        for _ in 0..p.substeps_per_hour.max(1) {
            for i in 0..n {
                depth[i] += cv[i] * rain_m * dt_h;
                let mut out = open[i] * p.ponded_infiltration_mm_per_h / 1000.0 * dt_h;
                if served[i] {
                    out += cv[i] * p.sewer_design_mm_per_h / 1000.0 * dt_h;
                }
                depth[i] = (depth[i] - out).max(0.0);
            }
            for _ in 0..p.flow_sweeps {
                route(&mut depth, &ground, &water_cell, rows, cols);
            }
            for i in 0..n {
                hour_max[i] = hour_max[i].max(depth[i]);
            }
            let vol = depth.iter().sum::<f64>() * zm.resolution_m * zm.resolution_m;
            rep.peak_volume_m3 = rep.peak_volume_m3.max(vol);
        }
        let mut closed = Vec::new();
        for (e, cells) in world.road_graph.edges.iter().zip(&ecells) {
            if e.removed || !is_vehicle_road(&e.highway) {
                continue;
            }
            if cells
                .iter()
                .any(|&i| hour_max[i as usize] >= p.road_closure_depth_m)
            {
                closed.push(e.id);
                ever_closed.insert(e.id);
            }
        }
        rep.closed_edges_by_hour.push(closed);
        rep.peak_depth_by_hour
            .push(hour_max.iter().copied().fold(0.0, f64::max));
        for i in 0..n {
            rep.max_depth_m[i] = rep.max_depth_m[i].max(hour_max[i]);
        }
    }
    rep.closed_edges = ever_closed.len() as u32;
    rep.max_depth = rep.max_depth_m.iter().copied().fold(0.0, f64::max);
    rep.cells_over_10cm = rep.max_depth_m.iter().filter(|&&d| d >= 0.1).count() as u32;
    rep.cells_over_closure = rep
        .max_depth_m
        .iter()
        .filter(|&&d| d >= p.road_closure_depth_m)
        .count() as u32;
    rep
}

fn neighbors(r: u32, c: u32, rows: u32, cols: u32) -> impl Iterator<Item = (u32, u32)> {
    (-1i64..=1)
        .flat_map(|dr| (-1i64..=1).map(move |dc| (dr, dc)))
        .filter(|&d| d != (0, 0))
        .map(move |(dr, dc)| (r as i64 + dr, c as i64 + dc))
        .filter(move |&(rr, cc)| rr >= 0 && cc >= 0 && rr < rows as i64 && cc < cols as i64)
        .map(|(rr, cc)| (rr as u32, cc as u32))
}

/// 흐름 한 번: 셀마다 수면이 가장 낮은 이웃(D8, 동률이면 번호가 작은 쪽)으로 수면 차이의 절반까지 보낸다.
/// 하천 셀에 들어간 물과 가장자리 밖으로 나간 물은 사라진다.
fn route(depth: &mut [f64], ground: &[f64], water_cell: &[bool], rows: u32, cols: u32) {
    for r in 0..rows {
        for c in 0..cols {
            let i = (r * cols + c) as usize;
            if water_cell[i] {
                depth[i] = 0.0;
                continue;
            }
            if depth[i] <= 0.0 {
                continue;
            }
            let surface = ground[i] + depth[i];
            let edge = r == 0 || c == 0 || r == rows - 1 || c == cols - 1;
            let mut best: Option<(f64, usize)> = None;
            for (rr, cc) in neighbors(r, c, rows, cols) {
                let j = (rr * cols + cc) as usize;
                let s = if water_cell[j] {
                    ground[j]
                } else {
                    ground[j] + depth[j]
                };
                if best.is_none_or(|(bs, _)| s < bs) {
                    best = Some((s, j));
                }
            }
            match best {
                Some((s, j)) if s < surface => {
                    let mv = depth[i].min((surface - s) / 2.0);
                    depth[i] -= mv;
                    if !water_cell[j] {
                        depth[j] += mv;
                    }
                }
                // 이웃이 모두 높거나 같은 가장자리 셀: 밖으로 빠짐 (지면 경사를 모르므로 수심의 절반)
                _ if edge => depth[i] /= 2.0,
                _ => {}
            }
        }
    }
}
