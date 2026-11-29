//! 시뮬레이션 틱 루프. 고정 틱, 결정론적.

use std::cmp::Reverse;

pub use dongne_api::{Command, CommandOutcome, CommandResult, RoadEnd};
use dongne_world::road_graph::is_vehicle_road;
use dongne_world::World;

pub mod building_demand;
pub mod carbon;
pub mod climate;
pub mod demand;
pub mod economy;
pub mod flood;
pub mod hash;
pub mod heat;
pub mod inspect;
pub mod policy;
pub mod satisfaction;
pub mod save;
pub mod season;
pub mod snapshot;
pub mod traffic;
pub use demand::{Commuter, DemandParams, DemandSummary};
pub use traffic::{Rng, Traffic, TrafficStats, Vehicle, VehicleState};

/// `add_commute` 결과.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CommuteReport {
    pub demand: DemandSummary,
    /// 예약한 차량 통행 수 (출근 + 퇴근)
    pub trips: u32,
    /// 집과 일터가 같은 노드라 차량 통행이 없는 통근자 수
    pub same_node: u32,
    /// 경로를 못 찾은 통행 수
    pub unroutable: u32,
}

/// 틱 하나의 시뮬레이션 시간 (ms, 가정). 교통 이벤트는 틱 경계까지 처리된다.
pub const TICK_MS: u64 = 100;
/// 도로 추가 명령의 좌표 끝을 기존 노드에 붙이는 반경 (m, 가정).
pub const ROAD_SNAP_RADIUS_M: f64 = 5.0;
/// 재산세 실효 세율 상한 (연, 가정 — 지방세법 제111조 토지 재산세율 0.2~0.5%보다 넉넉히 둔 입력 검사용).
pub const MAX_PROPERTY_TAX_RATE: f64 = 0.05;
/// 보상금 한 번의 상한 (원, 입력 검사용).
pub const MAX_GRANT: f64 = 10_000_000_000.0;
/// 새 도로의 최소 길이 (m, 가정).
pub const MIN_ROAD_LENGTH_M: f64 = 1.0;

/// 정책 미리 보기 결과 (`Simulation::preview`).
#[derive(Debug, Clone, PartialEq)]
pub struct PolicyPreview {
    /// 바뀔 셀 수
    pub cells: u32,
    /// 비용 (원, 다음 계절 예산에서 빠짐)
    pub cost: f64,
    /// 계절 재산세 변화 (원): 세율이나 토지가치(공원 등)가 바뀌어서
    pub property_tax_change: f64,
}

/// 시뮬레이션 상태.
#[derive(Debug)]
pub struct Simulation {
    pub world: World,
    pub traffic: Traffic,
    tick: u64,
    pending: Vec<(u64, Command)>,
    next_command: u64,
    /// 처리한 명령의 결과 (처리 순서)
    pub outcomes: Vec<CommandOutcome>,
    /// 하루·계절 경계 기록 (ADR 0007). 2단계 모델은 이 경계에서 갱신된다.
    pub calendar: season::Calendar,
    /// 기후 시나리오 (#38). 있으면 계절 경계에서 폭염·침수 지표를 계산한다
    pub climate: Option<climate::ClimateScenario>,
    /// 0번 계절(봄)의 연도
    pub start_year: u32,
    /// 아직 예산에 반영하지 않은 정책 비용 (원). 다음 계절 예산에서 빠진다
    pub policy_cost_pending: f64,
    /// 기후 정책 계수 (#41)
    pub policy: policy::PolicyParams,
    /// 받은 보상금 합 (원, `grant` 명령, 3단계 #85). 예산 잔액에 더해진다
    pub grants: f64,
    /// true면 하루 수요(`add_day_demand_at`)에 건물 기반 출퇴근·방문 통행(#36)을 더한다.
    /// 게임 클라이언트가 켠다 (3단계 #77). 기본값 false는 1·2단계 시나리오와 같은 결과를 낸다
    pub building_demand: bool,
    /// 경제 계수 (#37). 세율은 `set_tax_rate` 명령으로 바뀐다
    pub economy: economy::EconomyParams,
}

impl Simulation {
    pub fn new(world: World) -> Self {
        let traffic = Traffic::new(&world.road_graph);
        Self {
            world,
            traffic,
            tick: 0,
            pending: Vec::new(),
            next_command: 0,
            outcomes: Vec::new(),
            calendar: season::Calendar::default(),
            climate: None,
            start_year: season::DEFAULT_START_YEAR,
            policy_cost_pending: 0.0,
            building_demand: false,
            grants: 0.0,
            policy: policy::PolicyParams::default(),
            economy: economy::EconomyParams::default(),
        }
    }

    /// 지금까지 진행한 틱 수.
    /// 지금 쓸 수 있는 예산 잔액 (원): 시작 자금 + 지난 계절 수지 합 − 아직 계절에 반영하지 않은 공사·정책 비용.
    /// 음수면 빚이다 (3단계 #78).
    pub fn cash(&self) -> f64 {
        self.economy.starting_cash
            + self
                .calendar
                .seasons
                .iter()
                .map(|s| s.budget.balance)
                .sum::<f64>()
            - self.policy_cost_pending
            + self.grants
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    /// 명령을 넣는다. 다음 `step`이 시작될 때(지금 틱 경계에서) 넣은 순서대로 적용되고,
    /// 결과는 `outcomes`에 남는다. 돌려주는 번호는 결과의 `id`와 같다.
    pub fn submit(&mut self, command: Command) -> u64 {
        let id = self.next_command;
        self.next_command += 1;
        self.pending.push((id, command));
        id
    }

    /// n틱 진행한다. 먼저 쌓인 명령을 적용하고, 그 시각까지의 교통 이벤트를 처리한다.
    pub fn step(&mut self, n_ticks: u64) {
        for (id, command) in std::mem::take(&mut self.pending) {
            let result = self.apply(&command);
            self.outcomes.push(CommandOutcome {
                id,
                tick: self.tick,
                result,
            });
        }
        self.tick += n_ticks;
        self.traffic.run_until(self.tick * TICK_MS);
    }

    fn apply(&mut self, command: &Command) -> CommandResult {
        match self.try_apply(command) {
            Ok(r) => r,
            Err(reason) => CommandResult::Rejected { reason },
        }
    }

    fn try_apply(&mut self, command: &Command) -> Result<CommandResult, String> {
        match command {
            Command::AddRoad {
                from,
                to,
                highway,
                lanes,
                oneway,
            } => {
                if !is_vehicle_road(highway) {
                    return Err(format!("차량 도로 유형이 아님: {highway}"));
                }
                if *lanes == Some(0) {
                    return Err("차선 수는 1 이상이어야 함".into());
                }
                let a = self.resolve_end(from)?;
                let b = self.resolve_end(to)?;
                let length = dongne_world::road_graph::dist(a.1, b.1);
                if a.0.is_some() && a.0 == b.0 || length < MIN_ROAD_LENGTH_M {
                    return Err(format!(
                        "두 끝이 너무 가까움 ({length:.2} m < {MIN_ROAD_LENGTH_M} m)"
                    ));
                }
                let g = &mut self.world.road_graph;
                let mut new_nodes = Vec::new();
                let mut node = |end: (Option<u32>, (f64, f64)), g: &mut dongne_world::RoadGraph| {
                    end.0.unwrap_or_else(|| {
                        let id = g.add_node(end.1 .0, end.1 .1);
                        new_nodes.push(id);
                        id
                    })
                };
                let na = node(a, g);
                let nb = node(b, g);
                let edge = g.add_edge(na, nb, highway, *lanes, *oneway);
                let e = &g.edges[edge as usize];
                let lanes_total = (e.lanes_forward + e.lanes_backward) as f64;
                // 건설비는 정책 비용처럼 다음 계절 예산에서 빠진다 (가정, 3단계 #78)
                let cost = length / 1000.0 * lanes_total * self.economy.road_build_cost_per_lane_km;
                self.policy_cost_pending += cost;
                self.traffic.sync(&self.world.road_graph);
                let rerouted = self.traffic.reroute(None);
                Ok(CommandResult::Applied {
                    edge: Some(edge),
                    new_nodes,
                    cells: 0,
                    rerouted,
                    cost,
                })
            }
            Command::RemoveRoad { edge } => {
                if !self.world.road_graph.remove_edge(*edge) {
                    return Err(format!("없거나 이미 없앤 엣지: {edge}"));
                }
                self.traffic.remove_edge(*edge);
                let rerouted = self.traffic.reroute(Some(&[edge * 2, edge * 2 + 1]));
                Ok(CommandResult::Applied {
                    edge: Some(*edge),
                    new_nodes: Vec::new(),
                    cells: 0,
                    rerouted,
                    cost: 0.0,
                })
            }
            Command::PlantTrees { area, canopy } => {
                let (cells, cost) =
                    policy::plant_trees(&mut self.world, area, *canopy, &self.policy)?;
                Ok(self.policy_applied(cells, cost))
            }
            Command::SetTaxRate { property_tax_rate } => {
                let r = *property_tax_rate;
                if !(r.is_finite() && (0.0..=MAX_PROPERTY_TAX_RATE).contains(&r)) {
                    return Err(format!(
                        "재산세율은 0 이상 {MAX_PROPERTY_TAX_RATE} 이하여야 함 ({r})"
                    ));
                }
                self.economy.property_tax_rate = r;
                Ok(self.policy_applied(0, 0.0))
            }
            Command::PocketPark { area } => {
                let (cells, cost) =
                    policy::pocket_park(&mut self.world, area, &self.policy, &self.economy)?;
                Ok(self.policy_applied(cells, cost))
            }
            Command::PermeablePaving { area, share } => {
                let (cells, cost) =
                    policy::permeable_paving(&mut self.world, area, *share, &self.policy)?;
                Ok(self.policy_applied(cells, cost))
            }
            Command::Grant { amount, reason } => {
                let a = *amount;
                if !(a.is_finite() && a > 0.0 && a <= MAX_GRANT) {
                    return Err(format!("보상금은 0보다 크고 {MAX_GRANT} 이하여야 함 ({a})"));
                }
                if reason.trim().is_empty() {
                    return Err("보상금에는 이유가 있어야 함".into());
                }
                self.grants += a;
                Ok(CommandResult::Applied {
                    edge: None,
                    new_nodes: Vec::new(),
                    cells: 0,
                    rerouted: 0,
                    cost: 0.0,
                })
            }
            Command::SetZone { area, zone } => {
                let cells = self.world.zones.resolve(area)?;
                self.world.zones.set(&cells, *zone);
                Ok(CommandResult::Applied {
                    edge: None,
                    new_nodes: Vec::new(),
                    cells: cells.len() as u32,
                    rerouted: 0,
                    cost: 0.0,
                })
            }
        }
    }

    /// 정책 명령을 적용하지 않고 결과만 미리 본다 (3단계 #82 정책 메뉴의 비용 미리 보기).
    /// 세계를 복사해 같은 정책 함수를 부르므로 실제 적용과 셀 수·비용이 같다.
    pub fn preview(&self, command: &Command) -> Result<PolicyPreview, String> {
        let mut w = self.world.clone();
        let (cells, cost) = match command {
            Command::PlantTrees { area, canopy } => {
                policy::plant_trees(&mut w, area, *canopy, &self.policy)?
            }
            Command::PocketPark { area } => {
                policy::pocket_park(&mut w, area, &self.policy, &self.economy)?
            }
            Command::PermeablePaving { area, share } => {
                policy::permeable_paving(&mut w, area, *share, &self.policy)?
            }
            Command::SetTaxRate { property_tax_rate } => {
                let r = *property_tax_rate;
                if !(r.is_finite() && (0.0..=MAX_PROPERTY_TAX_RATE).contains(&r)) {
                    return Err(format!(
                        "재산세율은 0 이상 {MAX_PROPERTY_TAX_RATE} 이하여야 함 ({r})"
                    ));
                }
                (0, 0.0)
            }
            _ => return Err("미리 보기를 지원하지 않는 명령".into()),
        };
        let mut econ = self.economy.clone();
        if let Command::SetTaxRate { property_tax_rate } = command {
            econ.property_tax_rate = *property_tax_rate;
        }
        let before = economy::season_budget(&self.world, &self.economy, 0.0, 0.0).property_tax;
        let after = economy::season_budget(&w, &econ, 0.0, 0.0).property_tax;
        Ok(PolicyPreview {
            cells,
            cost,
            property_tax_change: after - before,
        })
    }

    fn policy_applied(&mut self, cells: u32, cost: f64) -> CommandResult {
        self.policy_cost_pending += cost;
        CommandResult::Applied {
            edge: None,
            new_nodes: Vec::new(),
            cells,
            rerouted: 0,
            cost,
        }
    }

    /// 도로 끝을 (기존 노드, 좌표)로 바꾼다. 좌표가 기존 노드 가까이면 그 노드를 쓴다.
    fn resolve_end(&self, end: &RoadEnd) -> Result<(Option<u32>, (f64, f64)), String> {
        let g = &self.world.road_graph;
        match *end {
            RoadEnd::Node(id) => {
                let n = g
                    .nodes
                    .get(id as usize)
                    .ok_or_else(|| format!("없는 노드: {id}"))?;
                Ok((Some(id), (n.x, n.y)))
            }
            RoadEnd::Point(p) => {
                let e = &self.world.manifest.extent_m;
                if !p.x.is_finite()
                    || !p.y.is_finite()
                    || p.x.abs() > e.width / 2.0
                    || p.y.abs() > e.height / 2.0
                {
                    return Err(format!("좌표 ({}, {})가 맵 범위 밖", p.x, p.y));
                }
                match g.nearest_node(p.x, p.y, ROAD_SNAP_RADIUS_M) {
                    Some(id) => {
                        let n = &g.nodes[id as usize];
                        Ok((Some(id), (n.x, n.y)))
                    }
                    None => Ok((None, (p.x, p.y))),
                }
            }
        }
    }

    /// 지금 구역 맵에서 통근자를 만들고 출근(집 → 일터)·퇴근(일터 → 집) 차량 통행을 예약한다.
    /// 출발 시각은 첫째 날(시각 0 = 자정) 기준이다. 다른 날은 `add_commute_at`.
    pub fn add_commute(&mut self, params: &DemandParams, seed: u64) -> CommuteReport {
        self.add_commute_at(params, seed, 0)
    }

    /// `day_start_ms`(그날 자정)에 시작하는 하루의 출퇴근 통행을 예약한다.
    pub fn add_commute_at(
        &mut self,
        params: &DemandParams,
        seed: u64,
        day_start_ms: u64,
    ) -> CommuteReport {
        let (commuters, demand) =
            demand::generate_commuters(&self.world.zones, &self.world.road_graph, params, seed);
        let mut report = CommuteReport {
            demand,
            ..Default::default()
        };
        for c in &commuters {
            if c.home_node == c.work_node {
                report.same_node += 1;
                continue;
            }
            for (o, d, t) in [
                (c.home_node, c.work_node, c.leave_home_ms),
                (c.work_node, c.home_node, c.leave_work_ms),
            ] {
                if self.traffic.add_trip(o, d, day_start_ms + t).is_some() {
                    report.trips += 1;
                } else {
                    report.unroutable += 1;
                }
            }
        }
        report
    }

    /// 계절 대표일·사건일의 하루 수요: 칠한 구역의 출퇴근 + (`building_demand`가 켜져 있으면)
    /// 건물 기반 출퇴근·방문 통행. 예약한 통행 수.
    pub fn add_day_demand_at(
        &mut self,
        params: &DemandParams,
        seed: u64,
        day_start_ms: u64,
    ) -> u32 {
        let mut trips = self.add_commute_at(params, seed, day_start_ms).trips;
        if self.building_demand {
            let lp = dongne_world::land_use::LandUseParams::default();
            trips += self
                .add_building_demand_at(&lp, params, seed, day_start_ms)
                .trips;
        }
        trips
    }

    /// 가장 큰 강연결 요소 안에서 무작위 출발·도착 노드로 차량 `n`대를 예약한다.
    /// 출발 시각은 `[0, depart_window_ms)`에서 고르게 뽑는다. 같은 시드면 같은 차량이 나온다.
    /// 예약한 차량 수를 돌려준다 (경로를 못 찾는 쌍은 다시 뽑고, 시도 횟수를 넘으면 그만둔다).
    /// 엣지별로 실제로 지나간 차량 수 (같은 차량은 한 번만). 많은 순, 동률이면 엣지 번호 순.
    pub fn edge_usage(&self) -> Vec<(u32, u32)> {
        let lanes = &self.world.road_graph.lanes;
        let mut count = std::collections::BTreeMap::<u32, u32>::new();
        for v in &self.traffic.vehicles {
            let mut edges: Vec<u32> = v.trace.iter().map(|&l| lanes[l as usize].edge).collect();
            edges.sort_unstable();
            edges.dedup();
            for e in edges {
                *count.entry(e).or_insert(0) += 1;
            }
        }
        let mut out: Vec<(u32, u32)> = count.into_iter().collect();
        out.sort_by_key(|&(e, n)| (Reverse(n), e));
        out
    }

    pub fn add_random_trips(&mut self, n: usize, seed: u64, depart_window_ms: u64) -> usize {
        let comps = self.world.road_graph.strongly_connected_components();
        let Some(nodes) = comps.iter().max_by_key(|c| (c.len(), Reverse(c[0]))) else {
            return 0;
        };
        if nodes.len() < 2 {
            return 0;
        }
        let mut rng = Rng::new(seed);
        let mut added = 0;
        let mut attempts = 0;
        while added < n && attempts < n * 20 {
            attempts += 1;
            let o = nodes[rng.below(nodes.len() as u64) as usize];
            let d = nodes[rng.below(nodes.len() as u64) as usize];
            let t = rng.below(depart_window_ms.max(1));
            if o != d && self.traffic.add_trip(o, d, t).is_some() {
                added += 1;
            }
        }
        added
    }
}
