//! 건물 정보 창 (3단계 #86): 지도에서 건물을 고르고 그 건물의 주민·일자리·통근·만족도와 이유를 돌려준다.

use dongne_world::land_use::{activity, LandUseParams};

use crate::satisfaction::{SatisfactionParams, FACTORS};
use crate::Simulation;

/// 점이 다각형 안에 있는지 (짝홀 규칙).
fn inside(poly: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut c = false;
    let n = poly.len();
    let mut j = n.wrapping_sub(1);
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            c = !c;
        }
        j = i;
    }
    c
}

impl Simulation {
    /// 좌표의 건물: 바닥 다각형 안이면 그 건물, 아니면 `max_m` 안에서 무게중심이 가장 가까운 건물.
    pub fn building_at(&self, x: f64, y: f64, max_m: f64) -> Option<usize> {
        let b = &self.world.buildings;
        if let Some(i) = b.iter().position(|b| inside(&b.footprint, x, y)) {
            return Some(i);
        }
        let lp = LandUseParams::default();
        b.iter()
            .enumerate()
            .map(|(i, b)| {
                let c = activity(b, &lp).centroid;
                (((c.0 - x).powi(2) + (c.1 - y).powi(2)).sqrt(), i)
            })
            .filter(|&(d, _)| d <= max_m)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, i)| i)
    }

    /// 건물 정보 JSON. `day`의 통행으로 통근을, `flood_depths`로 침수 점수를 매긴다.
    pub fn building_info(
        &self,
        i: usize,
        day: u32,
        flood_depths: Option<&[f64]>,
    ) -> Option<serde_json::Value> {
        let b = self.world.buildings.get(i)?;
        let a = activity(b, &LandUseParams::default());
        let z = &self.world.zones;
        let cell = z.cell_at(a.centroid.0, a.centroid.1);
        let mut j = serde_json::json!({
            "index": i, "osm_id": b.osm_id, "kind": b.kind,
            "use": a.use_.map(|u| format!("{u:?}").to_lowercase()),
            "floors": a.floors, "height_m": b.height_m,
            "footprint_m2": a.footprint_m2, "floor_area_m2": a.floor_area_m2,
            "residents": a.residents, "workers": a.workers, "visit_trips": a.visit_trips,
            "centroid": [a.centroid.0, a.centroid.1],
        });
        if let Some((r, c)) = cell {
            let k = (r * z.cols + c) as usize;
            let s = self.satisfaction(day, flood_depths, &SatisfactionParams::default());
            j["cell"] = serde_json::json!([r, c]);
            if s.cell_score[k] >= 0.0 {
                let f: serde_json::Map<String, serde_json::Value> = FACTORS
                    .iter()
                    .zip(s.cell_factors[k])
                    .map(|(n, v)| (n.to_string(), serde_json::json!(v)))
                    .collect();
                j["satisfaction"] = serde_json::json!({
                    "score": s.cell_score[k], "factors": f,
                    "commute_s": s.cell_commute_s[k], "city_mean": s.mean,
                });
            }
        }
        Some(j)
    }
}
