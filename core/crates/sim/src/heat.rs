//! 폭염 격자 모델 (2단계 #39). 설계: docs/design/climate.md "폭염 모델".
//!
//! 셀 기온 = 그날 최고기온 + 열섬 가산(불투수 비율) − 냉각(수관·공원·수면) → 이웃 셀로 일부 확산.
//! 노출: 셀 기온이 기준(33 °C) 이상인 셀의 거주자, 고령자는 가중.
//!
//! 근거 (research-log.md#heat-grid):
//! - 냉각 값은 climate.md 표(Kumar et al. 2024, Coutts et al. — research-log.md#heat-trees)의 보수적 값.
//! - 열섬 가산 1.0 °C(불투수 100%): Ziter et al. 2019(PNAS)는 낮 기온이 불투수 비율에 선형으로 오르지만
//!   그 폭이 수관 냉각보다 작다고 보고 → 수관 냉각(1.5 °C)보다 작게 둠. 정확한 계수는 가정.
//! - 확산 3×3(90 m): 같은 논문에서 냉각 효과가 반경 60~90 m(한 블록)에서 가장 큼.
//! - 고령자 비율은 행정안전부 2026-10-31 행정동 연령별 인구, 원평동·통복동 65세 이상 4,295 / 18,934.
//! - 고령자 가중 2.0, 노출 기준 33 °C(폭염 특보 기준 일 최고)는 가정.

use dongne_world::land_use::{activity, LandUseParams};
use dongne_world::{World, Zone};

#[derive(Debug, Clone, PartialEq)]
pub struct HeatParams {
    /// 불투수 100% 셀의 열섬 가산 (°C, 가정 — 수관 냉각보다 작게, Ziter et al. 2019)
    pub uhi_full_impervious_c: f64,
    /// 셀이 100% 나무 수관일 때 냉각 (°C) — climate.md: 가로수 주간 최대 1.5 °C (Coutts et al.)
    pub tree_cooling_c: f64,
    /// 공원 구역 셀 냉각 (°C) — climate.md 공원·녹지 −1.0
    pub park_cooling_c: f64,
    /// 셀이 100% 수면일 때 냉각 (°C) — climate.md 수변 −1.5
    pub water_cooling_c: f64,
    /// 확산: 셀 기온을 3×3 이웃 평균 쪽으로 섞는 비율 (가정)
    pub diffusion: f64,
    /// 폭염 노출 기준 (°C, 일 최고기온) — schema/climate의 폭염일 정의와 같음
    pub threshold_c: f64,
    /// 65세 이상 비율 — 행정안전부 2026-10 원평동+통복동 4,295 / 18,934
    pub elderly_share: f64,
    /// 고령자 위험 가중 (가정)
    pub elderly_weight: f64,
}

impl Default for HeatParams {
    fn default() -> Self {
        Self {
            uhi_full_impervious_c: 1.0,
            tree_cooling_c: 1.5,
            park_cooling_c: 1.0,
            water_cooling_c: 1.5,
            diffusion: 0.5,
            threshold_c: 33.0,
            elderly_share: 0.2268,
            elderly_weight: 2.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HeatReport {
    pub tmax_c: f64,
    pub rows: u32,
    pub cols: u32,
    /// 셀 기온 (°C), 행 0 = 북쪽
    pub cell_c: Vec<f64>,
    pub mean_c: f64,
    pub max_c: f64,
    pub cells_over_threshold: u32,
    /// 기준 이상 셀의 거주자
    pub exposed_residents: f64,
    /// 고령자 가중 노출 (거주자 × (1 + 고령자 비율 × (가중 − 1)))
    pub weighted_exposure: f64,
    /// 열 부담 (명·°C): Σ 가중 거주자 × max(0, 셀 기온 − 기준). 기준 근처에서도 냉각 효과가 보이게
    pub heat_burden: f64,
}

impl HeatReport {
    /// 셀 기온을 뺀 요약 JSON.
    pub fn summary_json(&self) -> serde_json::Value {
        serde_json::json!({
            "tmax_c": self.tmax_c, "mean_c": self.mean_c, "max_c": self.max_c,
            "cells_over_threshold": self.cells_over_threshold,
            "exposed_residents": self.exposed_residents,
            "weighted_exposure": self.weighted_exposure, "heat_burden": self.heat_burden,
            "hottest_cells": crate::flood::cells_json(&crate::flood::top_cells(&self.cell_c, self.cols, 5)),
        })
    }
}

/// 그날 최고기온 `tmax_c`에서 셀 기온과 폭염 노출을 계산한다. 토지 피복이 없으면 불투수·수관·수면 0.
pub fn heat(world: &World, tmax_c: f64, p: &HeatParams) -> HeatReport {
    let z = &world.zones;
    let (rows, cols) = (z.rows, z.cols);
    let n = (rows * cols) as usize;
    let lc = world
        .landcover
        .as_ref()
        .filter(|l| l.impervious.rows == rows && l.impervious.cols == cols);
    let mut t = vec![tmax_c; n];
    for r in 0..rows {
        for c in 0..cols {
            let i = (r * cols + c) as usize;
            // 투수성 포장도 열섬에는 포장으로 셈 (냉각 효과를 과장하지 않게, research-log.md#climate-policy)
            let (imp, can, wat) = lc.map_or((0.0, 0.0, 0.0), |l| {
                (
                    (l.impervious.get(r, c) + l.permeable.get(r, c)) as f64,
                    l.canopy.get(r, c) as f64,
                    l.water.get(r, c) as f64,
                )
            });
            let park = if z.get(r, c) == Some(Zone::Park) {
                1.0
            } else {
                0.0
            };
            t[i] += p.uhi_full_impervious_c * imp
                - p.tree_cooling_c * can.min(1.0)
                - p.park_cooling_c * park
                - p.water_cooling_c * wat.min(1.0);
        }
    }
    // 확산: 3×3 이웃 평균과 섞기 (한 번)
    let src = t.clone();
    for r in 0..rows {
        for c in 0..cols {
            let (mut sum, mut k) = (0.0, 0.0);
            for dr in -1i64..=1 {
                for dc in -1i64..=1 {
                    let (rr, cc) = (r as i64 + dr, c as i64 + dc);
                    if rr >= 0 && cc >= 0 && (rr as u32) < rows && (cc as u32) < cols {
                        sum += src[(rr as u32 * cols + cc as u32) as usize];
                        k += 1.0;
                    }
                }
            }
            let i = (r * cols + c) as usize;
            t[i] = (1.0 - p.diffusion) * src[i] + p.diffusion * sum / k;
        }
    }
    // 거주자 격자 (건물 무게중심 셀)
    let mut res = vec![0.0f64; n];
    let lp = LandUseParams::default();
    for b in &world.buildings {
        let a = activity(b, &lp);
        if let Some((r, c)) = z.cell_at(a.centroid.0, a.centroid.1) {
            res[(r * cols + c) as usize] += a.residents;
        }
    }
    let mut rep = HeatReport {
        tmax_c,
        rows,
        cols,
        mean_c: t.iter().sum::<f64>() / n.max(1) as f64,
        max_c: t.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        cells_over_threshold: 0,
        exposed_residents: 0.0,
        weighted_exposure: 0.0,
        heat_burden: 0.0,
        cell_c: Vec::new(),
    };
    let weight = 1.0 + p.elderly_share * (p.elderly_weight - 1.0);
    for i in 0..n {
        if t[i] >= p.threshold_c {
            rep.cells_over_threshold += 1;
            rep.exposed_residents += res[i];
            rep.weighted_exposure += res[i] * weight;
            rep.heat_burden += res[i] * weight * (t[i] - p.threshold_c);
        }
    }
    rep.cell_c = t;
    rep
}
