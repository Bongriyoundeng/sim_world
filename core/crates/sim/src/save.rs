//! 저장 파일용 상태 스냅샷 (3단계 #94). 이진 형식(bincode 1) + deflate 압축(flate2). 둘 다 MIT/Apache-2.0.
//!
//! 바뀌지 않는 것(맵 매니페스트·건물·지형)은 저장하지 않고, 맵을 다시 읽은 `Simulation`에 바뀌는 상태
//! (도로 그래프·구역·토지 피복·교통·시계·명령·달력·경제·정책)를 덮어쓴다. f64를 비트 그대로 저장하므로
//! 복원한 뒤의 상태 해시와 이후 진행이 저장 전과 같다 (`tests/save.rs`).

use serde::{Deserialize, Serialize};

use dongne_api::{Command, CommandOutcome};
use dongne_world::rasters::LandCover;
use dongne_world::road_graph::RoadGraph;
use dongne_world::zones::ZoneMap;

use crate::traffic::Traffic;
use crate::{climate, economy, policy, season, Simulation};

/// 형식이 바뀌면 올린다. 다른 버전 파일은 읽지 않는다.
pub const SAVE_VERSION: u32 = 1;
const MAGIC: &[u8; 8] = b"DONGNE\0\x02";

#[derive(Serialize, Deserialize)]
struct Snapshot {
    version: u32,
    map_name: String,
    road_graph: RoadGraph,
    zones: ZoneMap,
    landcover: Option<LandCover>,
    traffic: Traffic,
    tick: u64,
    /// 명령·결과·기후 시나리오는 태그 붙은 JSON 형식이라(bincode가 못 읽음) JSON 문자열로 넣는다
    pending: String,
    next_command: u64,
    outcomes: String,
    calendar: season::Calendar,
    climate: Option<String>,
    start_year: u32,
    policy_cost_pending: f64,
    policy: policy::PolicyParams,
    grants: f64,
    building_demand: bool,
    economy: economy::EconomyParams,
}

impl Simulation {
    /// 지금 상태를 저장용 바이트로.
    pub fn save_bytes(&self) -> Vec<u8> {
        let s = Snapshot {
            version: SAVE_VERSION,
            map_name: self.world.manifest.name.clone(),
            road_graph: self.world.road_graph.clone(),
            zones: self.world.zones.clone(),
            landcover: self.world.landcover.clone(),
            traffic: self.traffic.clone(),
            tick: self.tick,
            pending: serde_json::to_string(&self.pending).expect("직렬화 가능"),
            next_command: self.next_command,
            outcomes: serde_json::to_string(&self.outcomes).expect("직렬화 가능"),
            calendar: self.calendar.clone(),
            climate: self
                .climate
                .as_ref()
                .map(|c| serde_json::to_string(c).expect("직렬화 가능")),
            start_year: self.start_year,
            policy_cost_pending: self.policy_cost_pending,
            policy: self.policy.clone(),
            grants: self.grants,
            building_demand: self.building_demand,
            economy: self.economy.clone(),
        };
        let raw = bincode::serialize(&s).expect("직렬화 가능");
        let mut enc =
            flate2::write::DeflateEncoder::new(MAGIC.to_vec(), flate2::Compression::fast());
        std::io::Write::write_all(&mut enc, &raw).expect("메모리 쓰기");
        enc.finish().expect("메모리 쓰기")
    }

    /// 같은 맵을 읽은 시뮬레이션에 저장 바이트를 덮어쓴다. 실패하면 상태를 바꾸지 않는다.
    pub fn load_bytes(&mut self, bytes: &[u8]) -> Result<(), String> {
        let body = bytes
            .strip_prefix(MAGIC.as_slice())
            .ok_or("저장 파일 형식이 아님")?;
        let mut raw = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::DeflateDecoder::new(body), &mut raw)
            .map_err(|e| format!("저장 파일 압축 풀기: {e}"))?;
        let s: Snapshot = bincode::deserialize(&raw).map_err(|e| format!("저장 파일 읽기: {e}"))?;
        if s.version != SAVE_VERSION {
            return Err(format!(
                "저장 파일 버전 {} (지원 {SAVE_VERSION})",
                s.version
            ));
        }
        if s.map_name != self.world.manifest.name {
            return Err(format!(
                "다른 맵의 저장 파일: {} (지금 {})",
                s.map_name, self.world.manifest.name
            ));
        }
        let json_err = |e: serde_json::Error| format!("저장 파일 읽기: {e}");
        let pending: Vec<(u64, Command)> = serde_json::from_str(&s.pending).map_err(json_err)?;
        let outcomes: Vec<CommandOutcome> = serde_json::from_str(&s.outcomes).map_err(json_err)?;
        let climate: Option<climate::ClimateScenario> = match &s.climate {
            Some(c) => Some(serde_json::from_str(c).map_err(json_err)?),
            None => None,
        };
        self.world.road_graph = s.road_graph;
        self.world.zones = s.zones;
        self.world.landcover = s.landcover;
        self.traffic = s.traffic;
        self.tick = s.tick;
        self.pending = pending;
        self.next_command = s.next_command;
        self.outcomes = outcomes;
        self.calendar = s.calendar;
        self.climate = climate;
        self.start_year = s.start_year;
        self.policy_cost_pending = s.policy_cost_pending;
        self.policy = s.policy;
        self.grants = s.grants;
        self.building_demand = s.building_demand;
        self.economy = s.economy;
        Ok(())
    }
}
