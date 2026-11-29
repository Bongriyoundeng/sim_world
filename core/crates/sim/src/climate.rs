//! 계절 경계의 기후 지표 (2단계 #39 폭염, #40 침수). 기후 시나리오(schema/climate)에서
//! 그 계절의 기온·사건을 읽어 격자 모델을 돌린다. 동네 정책은 시나리오를 바꾸지 못한다 (ADR 0003).

pub use dongne_api::climate::{ClimateScenario, SUMMER};

use crate::heat::{heat, HeatParams, HeatReport};
use dongne_world::World;

/// 계절 기후 결과.
#[derive(Debug, Clone, PartialEq, Default)]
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
        })
    }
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
