//! 시민 만족도 (3단계 #79). 설계: docs/design/phase3-backlog.md P3-3, 근거: research-log.md#satisfaction
//!
//! 주민이 사는 셀(30 m)마다 다섯 항목을 0~1 점수로 매기고 가중 합 × 100 을 만족도로 쓴다.
//! 동네 만족도는 셀 만족도의 거주자 가중 평균이다.
//!
//! | 항목 | 계산 | 1점 → 0점 |
//! | --- | --- | --- |
//! | 통근 | 그 셀에서 가장 가까운 도로 노드에서 출발한 그날 통행의 평균 이동 시간 | 3분 → 12분 |
//! | 녹지 | 5×5 셀(150 m) 안 수관 + 공원 구역 + 수면 비율 | 30% 이상 → 0% |
//! | 더위 | 여름 기준일(최고 33 °C) 셀 기온 − 최고기온 | −1.5 °C → +1 °C |
//! | 침수 | 최근 강우 사건의 셀 최대 수심 (없으면 1점) | 0 → 30 cm(통행 불가) |
//! | 세금 | 재산세율 ÷ 기준 세율 | 1배 이하 → 2배 |
//!
//! 항목과 방향은 도시 만족도 조사에서 흔히 묻는 교통·녹지·환경·안전·비용을 따랐고, 범위와 가중치는 가정이다.

use dongne_world::land_use::{activity, LandUseParams};
use dongne_world::road_graph::norm;
use dongne_world::Zone;

use crate::demand::DAY_MS;
use crate::Simulation;

pub const FACTORS: [&str; 5] = ["commute", "green", "heat", "flood", "tax"];

#[derive(Debug, Clone, PartialEq)]
pub struct SatisfactionParams {
    /// 항목 가중치 (통근, 녹지, 더위, 침수, 세금), 합 1 (가정)
    pub weights: [f64; 5],
    pub commute_best_s: f64,
    pub commute_worst_s: f64,
    pub green_target: f64,
    /// 녹지를 볼 반경 (셀, 2 → 5×5)
    pub green_radius: i64,
    /// 더위 기준 일 최고기온 (°C)
    pub heat_ref_tmax_c: f64,
    pub heat_best_dt_c: f64,
    pub heat_worst_dt_c: f64,
    pub flood_worst_m: f64,
    /// 세율이 기준의 이 배수면 세금 점수 0
    pub tax_worst_ratio: f64,
}

impl Default for SatisfactionParams {
    fn default() -> Self {
        Self {
            weights: [0.3, 0.2, 0.2, 0.15, 0.15],
            commute_best_s: 180.0,
            commute_worst_s: 720.0,
            green_target: 0.3,
            green_radius: 2,
            heat_ref_tmax_c: 33.0,
            heat_best_dt_c: -1.5,
            heat_worst_dt_c: 1.0,
            flood_worst_m: 0.3,
            tax_worst_ratio: 2.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct SatisfactionReport {
    pub rows: u32,
    pub cols: u32,
    /// 셀 만족도 0~100, 주민이 없는 셀은 -1
    pub cell_score: Vec<f64>,
    /// 셀 거주자
    pub residents: Vec<f64>,
    /// 셀 항목별 점수 0~100 (`FACTORS` 순서, 주민 없는 셀은 0) — 건물 정보 창(#86)에서 이유를 보인다
    pub cell_factors: Vec<[f64; 5]>,
    /// 셀 통근 점수에 쓴 평균 이동 시간 (초)
    pub cell_commute_s: Vec<f64>,
    /// 동네 만족도 (거주자 가중 평균, 0~100)
    pub mean: f64,
    /// 항목별 거주자 가중 평균 점수 (0~100, `FACTORS` 순서)
    pub factor_mean: [f64; 5],
    /// 통근 점수에 쓴 통행 수
    pub trips_used: u32,
}

impl SatisfactionReport {
    pub fn summary_json(&self) -> serde_json::Value {
        let factors: serde_json::Map<String, serde_json::Value> = FACTORS
            .iter()
            .zip(self.factor_mean)
            .map(|(k, v)| (k.to_string(), serde_json::json!(v)))
            .collect();
        serde_json::json!({
            "mean": self.mean, "factors": factors, "trips_used": self.trips_used,
            "residents": self.residents.iter().sum::<f64>(),
        })
    }
}

/// 1 → 0 선형 (best에서 1, worst에서 0, 밖은 잘림).
fn ramp(v: f64, best: f64, worst: f64) -> f64 {
    ((worst - v) / (worst - best)).clamp(0.0, 1.0)
}

impl Simulation {
    /// `day`(0부터)에 출발해 도착한 통행으로 통근 점수를 매긴 만족도. `flood_depths`는 셀 최대 수심(m).
    pub fn satisfaction(
        &self,
        day: u32,
        flood_depths: Option<&[f64]>,
        p: &SatisfactionParams,
    ) -> SatisfactionReport {
        let w = &self.world;
        let z = &w.zones;
        let (rows, cols) = (z.rows, z.cols);
        let n = (rows * cols) as usize;
        let mut rep = SatisfactionReport {
            rows,
            cols,
            cell_score: vec![-1.0; n],
            residents: vec![0.0; n],
            cell_factors: vec![[0.0; 5]; n],
            cell_commute_s: vec![0.0; n],
            ..Default::default()
        };

        // 셀 거주자
        let lp = LandUseParams::default();
        for b in &w.buildings {
            let a = activity(b, &lp);
            if a.residents > 0.0 {
                if let Some((r, c)) = z.cell_at(a.centroid.0, a.centroid.1) {
                    rep.residents[(r * cols + c) as usize] += a.residents;
                }
            }
        }
        let total: f64 = rep.residents.iter().sum();
        if total <= 0.0 {
            return rep;
        }

        // 출발 노드별 그날 평균 이동 시간
        let g = &w.road_graph;
        let (start, end) = (day as u64 * DAY_MS, (day as u64 + 1) * DAY_MS);
        let mut by_node = vec![(0.0f64, 0u32); g.nodes.len()];
        let (mut sum_all, mut n_all) = (0.0, 0u32);
        for v in &self.traffic.vehicles {
            if v.depart_ms < start || v.depart_ms >= end {
                continue;
            }
            if let Some(a) = v.arrive_ms {
                let t = (a - v.depart_ms) as f64 / 1000.0;
                let e = &mut by_node[v.origin as usize];
                e.0 += t;
                e.1 += 1;
                sum_all += t;
                n_all += 1;
            }
        }
        rep.trips_used = n_all;
        let city_mean = if n_all > 0 {
            sum_all / n_all as f64
        } else {
            p.commute_best_s
        };
        let nodes_with_trips: Vec<(f64, f64, f64)> = g
            .nodes
            .iter()
            .zip(&by_node)
            .filter(|(_, e)| e.1 > 0)
            .map(|(nd, e)| (nd.x, nd.y, e.0 / e.1 as f64))
            .collect();

        let heat = crate::heat::heat(w, p.heat_ref_tmax_c, &crate::heat::HeatParams::default());
        let lc = w
            .landcover
            .as_ref()
            .filter(|l| l.canopy.rows == rows && l.canopy.cols == cols);
        let green_at = |r: u32, c: u32| -> f64 {
            let park = if z.get(r, c) == Some(Zone::Park) {
                1.0
            } else {
                0.0
            };
            let (can, wat) = lc.map_or((0.0, 0.0), |l| {
                (l.canopy.get(r, c) as f64, l.water.get(r, c) as f64)
            });
            (can + wat + park).min(1.0)
        };
        let tax = ramp(
            self.economy.property_tax_rate / self.economy.reference_tax_rate,
            1.0,
            p.tax_worst_ratio,
        );

        let mut wsum = [0.0f64; 5];
        let mut mean = 0.0;
        for r in 0..rows {
            for c in 0..cols {
                let i = (r * cols + c) as usize;
                let res = rep.residents[i];
                if res <= 0.0 {
                    continue;
                }
                let (x, y) = z.cell_center(r, c);
                let commute_s = nodes_with_trips
                    .iter()
                    .min_by(|a, b| norm(a.0 - x, a.1 - y).total_cmp(&norm(b.0 - x, b.1 - y)))
                    .map_or(city_mean, |nd| nd.2);
                let (mut gsum, mut gk) = (0.0, 0.0);
                for dr in -p.green_radius..=p.green_radius {
                    for dc in -p.green_radius..=p.green_radius {
                        let (rr, cc) = (r as i64 + dr, c as i64 + dc);
                        if rr >= 0 && cc >= 0 && (rr as u32) < rows && (cc as u32) < cols {
                            gsum += green_at(rr as u32, cc as u32);
                            gk += 1.0;
                        }
                    }
                }
                let depth = flood_depths.and_then(|f| f.get(i).copied()).unwrap_or(0.0);
                let s = [
                    ramp(commute_s, p.commute_best_s, p.commute_worst_s),
                    (gsum / gk / p.green_target).min(1.0),
                    ramp(
                        heat.cell_c[i] - p.heat_ref_tmax_c,
                        p.heat_best_dt_c,
                        p.heat_worst_dt_c,
                    ),
                    ramp(depth, 0.0, p.flood_worst_m),
                    tax,
                ];
                let score = 100.0 * s.iter().zip(p.weights).map(|(a, b)| a * b).sum::<f64>();
                rep.cell_score[i] = score;
                rep.cell_factors[i] = s.map(|v| v * 100.0);
                rep.cell_commute_s[i] = commute_s;
                mean += score * res;
                for k in 0..5 {
                    wsum[k] += s[k] * res;
                }
            }
        }
        rep.mean = mean / total;
        for k in 0..5 {
            rep.factor_mean[k] = 100.0 * wsum[k] / total;
        }
        rep
    }
}
