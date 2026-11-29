//! 탄소 배출 추정 (3단계 #80, 정보용 지표). 근거: research-log.md#carbon
//!
//! - 교통 = 그날 출발한 차량이 지나간 도로 길이 합(차량·km) × 승용차 배출계수
//! - 건물 = Σ 건물 연면적 × 용도별 연간 에너지 원단위 ÷ 365 × 에너지 배출계수
//!
//! 동네 정책으로 바뀌는 것은 주로 교통(도로·통행 길이)이다. 건물 쪽은 건물이 늘거나 줄 때만 바뀐다.

use dongne_world::land_use::{activity, LandUseParams};

use crate::demand::DAY_MS;
use crate::Simulation;

#[derive(Debug, Clone, PartialEq)]
pub struct CarbonParams {
    /// 승용차 실주행 배출계수 (kg CO2/km, 가정 — 2024년 신차 평균 기준 92 g/km보다 높게, 도심 정체 포함)
    pub car_kg_per_km: f64,
    /// 주거 건물 연간 에너지 원단위 (kWh/㎡·년) — 국토부 통계 보도: 노후 215 ~ 최근 166의 중간
    pub residential_kwh_m2_y: f64,
    /// 비주거 건물 연간 에너지 원단위 (kWh/㎡·년) — 같은 보도: 노후 225 ~ 최근 144의 중간
    pub nonresidential_kwh_m2_y: f64,
    /// 건물 에너지 배출계수 (kg CO2/kWh, 가정) — 전력 0.4173(2023 국가 전력배출계수)과
    /// 도시가스 약 0.20(IPCC 2006 천연가스 56.1 t/TJ)을 반반 섞은 값
    pub energy_kg_per_kwh: f64,
}

impl Default for CarbonParams {
    fn default() -> Self {
        Self {
            car_kg_per_km: 0.15,
            residential_kwh_m2_y: 190.0,
            nonresidential_kwh_m2_y: 185.0,
            energy_kg_per_kwh: 0.31,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct CarbonReport {
    /// 그날 출발한 차량의 주행 거리 합 (km, 지금까지 지나간 차선 기준)
    pub vehicle_km: f64,
    /// 하루 배출 (t CO2)
    pub traffic_t: f64,
    pub building_t: f64,
    pub total_t: f64,
}

impl CarbonReport {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "vehicle_km": self.vehicle_km, "traffic_t": self.traffic_t,
            "building_t": self.building_t, "total_t": self.total_t,
        })
    }

    /// `days`일로 늘린 값 (계절 = 대표일 × 일수).
    pub fn scaled(&self, days: f64) -> Self {
        Self {
            vehicle_km: self.vehicle_km * days,
            traffic_t: self.traffic_t * days,
            building_t: self.building_t * days,
            total_t: self.total_t * days,
        }
    }
}

impl Simulation {
    /// `day`(0부터) 하루의 탄소 배출 추정.
    pub fn carbon(&self, day: u32, p: &CarbonParams) -> CarbonReport {
        let g = &self.world.road_graph;
        let (start, end) = (day as u64 * DAY_MS, (day as u64 + 1) * DAY_MS);
        let mut m = 0.0;
        for v in &self.traffic.vehicles {
            if v.depart_ms < start || v.depart_ms >= end {
                continue;
            }
            for &l in &v.trace {
                m += g.edges[g.lanes[l as usize].edge as usize].length_m;
            }
        }
        let lp = LandUseParams::default();
        let mut kwh_y = 0.0;
        for b in &self.world.buildings {
            let a = activity(b, &lp);
            let k = if a.residents > 0.0 {
                p.residential_kwh_m2_y
            } else {
                p.nonresidential_kwh_m2_y
            };
            kwh_y += a.floor_area_m2 * k;
        }
        let vehicle_km = m / 1000.0;
        let traffic_t = vehicle_km * p.car_kg_per_km / 1000.0;
        let building_t = kwh_y / 365.0 * p.energy_kg_per_kwh / 1000.0;
        CarbonReport {
            vehicle_km,
            traffic_t,
            building_t,
            total_t: traffic_t + building_t,
        }
    }
}
