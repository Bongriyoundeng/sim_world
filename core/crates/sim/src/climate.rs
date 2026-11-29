//! 계절 경계의 기후 지표 (2단계 #39 폭염, #40 침수). 기후 시나리오(schema/climate)에서
//! 그 계절의 기온·사건을 읽어 격자 모델을 돌린다. 동네 정책은 시나리오를 바꾸지 못한다 (ADR 0003).

pub use dongne_api::climate::{ClimateScenario, SUMMER};

use crate::demand::{DemandParams, DAY_MS, HOUR_MS};
use crate::flood::{flood, FloodParams, FloodReport};
use crate::heat::{heat, HeatParams, HeatReport};
use crate::season::DayReport;
use crate::{Simulation, TICK_MS};
use dongne_world::World;

/// 계절 기후 결과.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct SeasonClimate {
    pub year: u32,
    /// 0 봄, 1 여름, 2 가을, 3 겨울
    pub season_of_year: u32,
    /// 여름: 시나리오 평균 일 최고기온 날의 폭염 격자
    pub heat_typical: Option<HeatReport>,
    /// 여름: 시나리오 폭염일수 (연 폭염일은 모두 여름에 있다고 봄 — 가정)
    pub heatwave_days: u32,
    /// 기온이 있는 사건일의 폭염 격자 (사건 이름, 결과)
    pub heat_events: Vec<(String, HeatReport)>,
    /// 강우가 있는 사건일: 침수 격자와 그날 교통 (대표일과 같은 통근 수요, 침수 도로 차단)
    pub flood_events: Vec<FloodEvent>,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct FloodEvent {
    pub name: String,
    pub flood: FloodReport,
    pub day: DayReport,
    /// 막힌 (엣지, 시간) 수
    pub closed_edge_hours: u32,
    /// 차단 때문에 경로를 다시 찾은 차량 수 (합계)
    pub rerouted: u32,
}

impl SeasonClimate {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "year": self.year, "season_of_year": self.season_of_year,
            "heatwave_days": self.heatwave_days,
            "heat_typical": self.heat_typical.as_ref().map(HeatReport::summary_json),
            "heat_events": self.heat_events.iter()
                .map(|(n, h)| serde_json::json!({"name": n, "heat": h.summary_json()}))
                .collect::<Vec<_>>(),
            "flood_events": self.flood_events.iter().map(|f| serde_json::json!({
                "name": f.name, "flood": f.flood.summary_json(), "day": f.day.to_json(),
                "closed_edge_hours": f.closed_edge_hours, "rerouted": f.rerouted,
            })).collect::<Vec<_>>(),
        })
    }
}

impl Simulation {
    /// 침수가 있는 하루를 진행한다. 자정에서 불러야 한다(아니면 다음 자정까지 먼저 진행).
    /// 그날 출퇴근을 `params`·`seed`로 만들고, 매시 정각에 그 시간 통행 불가 엣지의 모든 차선을
    /// 막고(물이 빠진 엣지는 연다) 그 엣지를 지나려던 차량의 경로를 다시 찾는다. 끝나면 모두 연다.
    pub fn run_flood_day(
        &mut self,
        f: &FloodReport,
        params: &DemandParams,
        seed: u64,
    ) -> (DayReport, u32, u32) {
        if !self.now_ms().is_multiple_of(DAY_MS) {
            self.run_day();
        }
        self.step(0);
        let day = self.day();
        self.add_day_demand_at(params, seed, day as u64 * DAY_MS);
        let g = &self.world.road_graph;
        let mut lanes_of: Vec<Vec<u32>> = vec![Vec::new(); g.edges.len()];
        for l in &g.lanes {
            lanes_of[l.edge as usize].push(l.id);
        }
        let mut blocked = std::collections::BTreeSet::<u32>::new();
        let (mut edge_hours, mut rerouted) = (0u32, 0u32);
        self.calendar
            .log
            .push(crate::season::CalendarEvent::DayStart { day });
        for h in 0..24usize {
            let want: std::collections::BTreeSet<u32> = f
                .closed_edges_by_hour
                .get(h)
                .map(|v| v.iter().copied().collect())
                .unwrap_or_default();
            for &e in blocked.difference(&want) {
                for &l in &lanes_of[e as usize] {
                    self.traffic.set_lane_blocked(l, false);
                }
            }
            let new: Vec<u32> = want.difference(&blocked).copied().collect();
            for &e in &new {
                for &l in &lanes_of[e as usize] {
                    self.traffic.set_lane_blocked(l, true);
                }
            }
            if !new.is_empty() {
                let arcs: Vec<u32> = new.iter().flat_map(|&e| [e * 2, e * 2 + 1]).collect();
                rerouted += self.traffic.reroute(Some(&arcs));
            }
            edge_hours += want.len() as u32;
            blocked = want;
            self.step(HOUR_MS / TICK_MS);
        }
        for &e in &blocked {
            for &l in &lanes_of[e as usize] {
                self.traffic.set_lane_blocked(l, false);
            }
        }
        self.calendar
            .log
            .push(crate::season::CalendarEvent::DayEnd { day });
        (self.day_report(day), edge_hours, rerouted)
    }
}

/// 계절의 강우 사건일을 차례로 진행한다 (대표일 다음 날부터). `run_season`이 부른다.
pub(crate) fn run_flood_events(
    sim: &mut Simulation,
    year: u32,
    season_of_year: u32,
    params: &DemandParams,
    seed: u64,
    fp: &FloodParams,
) -> Vec<FloodEvent> {
    let Some(sc) = sim.climate.clone() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in sc.events_in(year, season_of_year) {
        if e.rain_mm_per_h.iter().all(|&r| r <= 0.0) {
            continue;
        }
        let fl = flood(&sim.world, &e.rain_mm_per_h, fp);
        let (day, closed_edge_hours, rerouted) = sim.run_flood_day(&fl, params, seed);
        out.push(FloodEvent {
            name: e.name.clone(),
            flood: fl,
            day,
            closed_edge_hours,
            rerouted,
        });
    }
    out
}

/// `year`·`season_of_year`의 기후 지표를 계산한다.
pub fn season_climate(
    world: &World,
    scenario: &ClimateScenario,
    year: u32,
    season_of_year: u32,
    heat_params: &HeatParams,
) -> SeasonClimate {
    let mut out = SeasonClimate {
        year,
        season_of_year,
        ..Default::default()
    };
    if season_of_year == SUMMER {
        let y = scenario.year(year);
        out.heat_typical = Some(heat(world, y.summer_tmax_mean_c, heat_params));
        out.heatwave_days = y.heatwave_days;
    }
    for e in scenario.events_in(year, season_of_year) {
        if let Some(t) = e.tmax_c {
            out.heat_events
                .push((e.name.clone(), heat(world, t, heat_params)));
        }
    }
    out
}
