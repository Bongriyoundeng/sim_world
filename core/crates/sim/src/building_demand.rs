//! 건물 → 통행 수요 (2단계 #36).
//!
//! - 주거 건물: 거주자 × 취업자 비율 × 승용차 비율 = 차로 출근하는 사람 (집 자리)
//! - 비주거 건물: 종사자 × 승용차 비율 = 차로 오는 종사자 (일자리 자리)
//! - 출근하는 사람은 남은 일자리 자리에 비례해 일터 건물을 고른다 (시드 고정)
//! - 방문: 비주거 건물의 하루 방문 통행(연면적 × 용도별 원단위)마다, 거주자 수에 비례해 출발 주거 건물을 고른다
//! - 시각: 출근 08:00·퇴근 18:00 (±30분, `DemandParams`), 방문 도착 14:00 ±3시간(08~21시), 머무는 시간 1시간 (가정)
//!
//! 근거와 가정: docs/design/research-log.md#land-use

use std::cmp::Reverse;
use std::collections::BTreeMap;

use dongne_world::land_use::{activity, BuildingActivity, BuildingUse, LandUseParams};
use dongne_world::road_graph::norm;

use crate::demand::{DemandParams, HOUR_MS};
use crate::economy::{car_share_for_density, EconomyParams};
use crate::traffic::Rng;
use crate::Simulation;

/// 방문 도착 시각 분포 (가정)
pub const VISIT_MEAN_MS: u64 = 14 * HOUR_MS;
pub const VISIT_SPREAD_MS: u64 = 3 * HOUR_MS;
pub const VISIT_EARLIEST_MS: u64 = 8 * HOUR_MS;
pub const VISIT_LATEST_MS: u64 = 21 * HOUR_MS;
pub const VISIT_DWELL_MS: u64 = HOUR_MS;

/// 표본 없이 돌릴 하루 통행 수 상한 (추정). 평택역 1.5 km 맵(통행 4만)은 그대로 돌린다 (ADR 0009)
pub const FULL_DEMAND_MAX_TRIPS: f64 = 60_000.0;
/// 표본을 쓸 때 하루 차량 통행 목표. 평택시 전체에서 하루 진행이 약 100 s(release)인 수준 (ADR 0009)
pub const SAMPLED_TARGET_TRIPS: f64 = 10_000.0;
/// 거주자 1명당 하루 차량 통행 (평택시 맵 측정, 인구 보정 후: 표본 2.01%에서 통행 15,436 ÷ 거주자 621,062 ÷ 0.0201 ≈ 1.24)
pub const TRIPS_PER_RESIDENT: f64 = 1.2;

/// 용도별 합계.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UseTotals {
    pub buildings: u32,
    pub floor_area_m2: f64,
    pub residents: f64,
    pub workers: f64,
    /// 이 용도 건물에서 출발한 차량 통행
    pub trips_from: u32,
    /// 이 용도 건물로 도착한 차량 통행
    pub trips_to: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BuildingDemandReport {
    pub buildings_used: u32,
    pub buildings_without_road: u32,
    pub residents: f64,
    pub workers: f64,
    pub car_commuters: u32,
    pub visit_trips: u32,
    /// 예약한 차량 통행 (출근·퇴근·방문·귀가)
    pub trips: u32,
    pub same_node: u32,
    pub unroutable: u32,
    /// 차 통근 자리 계산에 쓴 승용차 분담률의 거주자 가중 평균
    pub mean_car_share: f64,
    pub by_use: BTreeMap<BuildingUse, UseTotals>,
}

/// 실수 기댓값을 정수로 (소수 부분은 확률로 반올림, 결정론).
fn stochastic_round(x: f64, rng: &mut Rng) -> u64 {
    let f = x.max(0.0).floor();
    let frac = x - f;
    let u = (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
    f as u64 + u64::from(u < frac)
}

/// 정규분포 근사 (균등분포 12개 합 − 6).
fn normal(rng: &mut Rng) -> f64 {
    (0..12)
        .map(|_| (rng.next_u64() >> 11) as f64 / (1u64 << 53) as f64)
        .sum::<f64>()
        - 6.0
}

fn sample(rng: &mut Rng, mean: u64, spread: u64, lo: u64, hi: u64) -> u64 {
    (mean as f64 + normal(rng) * spread as f64).clamp(lo as f64, hi as f64) as u64
}

/// 남은 자리 `slots`에 비례해 하나를 고르고 그 자리를 하나 줄인다.
fn pick(slots: &mut [u64], total: &mut u64, rng: &mut Rng) -> Option<usize> {
    if *total == 0 {
        return None;
    }
    let mut r = rng.below(*total);
    for (i, s) in slots.iter_mut().enumerate() {
        if r < *s {
            *s -= 1;
            *total -= 1;
            return Some(i);
        }
        r -= *s;
    }
    None
}

struct Site {
    act: BuildingActivity,
    node: u32,
}

impl Simulation {
    /// 맵 크기에 맞는 표본 비율을 정해 교통에 적용하고 돌려준다.
    /// 추정 하루 통행(거주자 × `TRIPS_PER_RESIDENT`)이 `FULL_DEMAND_MAX_TRIPS` 이하면 1(표본 없음),
    /// 넘으면 하루 차량 통행이 `SAMPLED_TARGET_TRIPS` 정도가 되게 줄인다.
    pub fn auto_demand_sample(&mut self, lp: &LandUseParams) -> f64 {
        let residents: f64 = self
            .world
            .buildings
            .iter()
            .map(|b| activity(b, lp).residents)
            .sum();
        let est = residents * TRIPS_PER_RESIDENT;
        let s = if est <= FULL_DEMAND_MAX_TRIPS {
            1.0
        } else {
            SAMPLED_TARGET_TRIPS / est
        };
        self.traffic.set_sample(s);
        self.traffic.sample()
    }

    /// 건물 용도·연면적으로 `day_start_ms` 하루의 차량 통행(출퇴근·방문)을 예약한다.
    pub fn add_building_demand_at(
        &mut self,
        lp: &LandUseParams,
        dp: &DemandParams,
        seed: u64,
        day_start_ms: u64,
    ) -> BuildingDemandReport {
        let g = &self.world.road_graph;
        let comps = g.strongly_connected_components();
        let mut rep = BuildingDemandReport::default();
        let Some(reach) = comps.iter().max_by_key(|c| (c.len(), Reverse(c[0]))) else {
            return rep;
        };

        // 표본 비율 (ADR 0009): 시 전체 맵에서는 차량 한 대가 여러 사람을 대신한다. 1이면 예전과 같다
        let share = self.traffic.sample();
        // 건물 → 활동량, 가까운 도로 노드. 노드를 100 m 칸에 담아 건물 둘레 칸만 본다
        // (시 전체: 건물 4.7만 × 노드 4.4만을 다 비교하지 않게). 고르는 규칙(거리, 같으면 번호)은 그대로
        const NODE_BUCKET_M: f64 = 100.0;
        let mut node_grid: std::collections::HashMap<(i64, i64), Vec<u32>> =
            std::collections::HashMap::new();
        for &id in reach {
            let n = &g.nodes[id as usize];
            node_grid
                .entry((
                    (n.x / NODE_BUCKET_M).floor() as i64,
                    (n.y / NODE_BUCKET_M).floor() as i64,
                ))
                .or_default()
                .push(id);
        }
        let reach_r = (dp.max_access_m / NODE_BUCKET_M).ceil() as i64;
        let mut sites: Vec<Site> = Vec::new();
        for b in &self.world.buildings {
            let act = activity(b, lp);
            let u = act.use_.expect("분류됨");
            let t = rep.by_use.entry(u).or_default();
            t.buildings += 1;
            t.floor_area_m2 += act.floor_area_m2;
            t.residents += act.residents;
            t.workers += act.workers;
            rep.residents += act.residents;
            rep.workers += act.workers;
            if act.residents == 0.0 && act.workers == 0.0 && act.visit_trips == 0.0 {
                continue;
            }
            let (x, y) = act.centroid;
            let (bx, by) = (
                (x / NODE_BUCKET_M).floor() as i64,
                (y / NODE_BUCKET_M).floor() as i64,
            );
            let node = (bx - reach_r..=bx + reach_r)
                .flat_map(|gx| (by - reach_r..=by + reach_r).map(move |gy| (gx, gy)))
                .filter_map(|k| node_grid.get(&k))
                .flatten()
                .map(|&id| {
                    let n = &g.nodes[id as usize];
                    (norm(n.x - x, n.y - y), id)
                })
                .filter(|&(d, _)| d <= dp.max_access_m)
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            match node {
                Some((_, node)) => sites.push(Site { act, node }),
                None => rep.buildings_without_road += 1,
            }
        }
        rep.buildings_used = sites.len() as u32;

        // 건물 주변(3×3 셀) 거주 밀도 → 승용차 분담률 (#37)
        let ep = EconomyParams::default();
        let z = &self.world.zones;
        let mut res_grid = vec![0.0f64; (z.rows * z.cols) as usize];
        for s in &sites {
            if let Some((r, c)) = z.cell_at(s.act.centroid.0, s.act.centroid.1) {
                res_grid[(r * z.cols + c) as usize] += s.act.residents;
            }
        }
        let car_share: Vec<f64> = sites
            .iter()
            .map(|s| {
                if !lp.car_share_from_density {
                    return lp.car_share;
                }
                let Some((r, c)) = z.cell_at(s.act.centroid.0, s.act.centroid.1) else {
                    return lp.car_share;
                };
                let (mut people, mut cells) = (0.0, 0.0);
                for dr in -1i64..=1 {
                    for dc in -1i64..=1 {
                        let (rr, cc) = (r as i64 + dr, c as i64 + dc);
                        if rr >= 0 && cc >= 0 && (rr as u32) < z.rows && (cc as u32) < z.cols {
                            people += res_grid[(rr as u32 * z.cols + cc as u32) as usize];
                            cells += 1.0;
                        }
                    }
                }
                let density = people / (cells * z.resolution_m * z.resolution_m) * 1e6;
                car_share_for_density(density, &ep)
            })
            .collect();
        let res_sum: f64 = sites.iter().map(|s| s.act.residents).sum();
        if res_sum > 0.0 {
            rep.mean_car_share = sites
                .iter()
                .zip(&car_share)
                .map(|(s, c)| s.act.residents * c)
                .sum::<f64>()
                / res_sum;
        }

        let mut rng = Rng::new(seed);
        // 집 자리·일자리 자리 (승용차)
        let homes: Vec<u64> = sites
            .iter()
            .zip(&car_share)
            .map(|(s, cs)| {
                stochastic_round(s.act.residents * lp.employed_share * cs * share, &mut rng)
            })
            .collect();
        let mut jobs: Vec<u64> = sites
            .iter()
            .zip(&car_share)
            .map(|(s, cs)| stochastic_round(s.act.workers * cs * share, &mut rng))
            .collect();
        let mut jobs_left: u64 = jobs.iter().sum();

        // (출발 건물, 도착 건물, 출발 시각)
        let mut trips: Vec<(usize, usize, u64)> = Vec::new();
        'homes: for (h, &n) in homes.iter().enumerate() {
            for _ in 0..n {
                let Some(w) = pick(&mut jobs, &mut jobs_left, &mut rng) else {
                    break 'homes;
                };
                rep.car_commuters += 1;
                let leave = sample(
                    &mut rng,
                    dp.morning_mean_ms,
                    dp.spread_ms,
                    0,
                    crate::demand::DAY_MS - 1,
                );
                let back = sample(
                    &mut rng,
                    dp.evening_mean_ms,
                    dp.spread_ms,
                    leave + 1,
                    crate::demand::DAY_MS - 1,
                );
                trips.push((h, w, leave));
                trips.push((w, h, back));
            }
        }

        // 방문: 거주자 수에 비례해 출발 집을 고른다 (거주자 10명 = 1 가중치 단위)
        let res_weight: Vec<u64> = sites
            .iter()
            .map(|s| (s.act.residents * 10.0).round() as u64)
            .collect();
        let res_total: u64 = res_weight.iter().sum();
        // 누적 가중치: r이 속한 첫 집 = 누적합이 r보다 큰 첫 자리 (앞에서부터 빼 나가는 것과 같은 결과)
        let res_cum: Vec<u64> = res_weight
            .iter()
            .scan(0u64, |acc, &w| {
                *acc += w;
                Some(*acc)
            })
            .collect();
        for (d, s) in sites.iter().enumerate() {
            let n = stochastic_round(s.act.visit_trips * share, &mut rng);
            for _ in 0..n {
                if res_total == 0 {
                    break;
                }
                let r = rng.below(res_total);
                let o = res_cum.partition_point(|&c| c <= r);
                let arrive = sample(
                    &mut rng,
                    VISIT_MEAN_MS,
                    VISIT_SPREAD_MS,
                    VISIT_EARLIEST_MS,
                    VISIT_LATEST_MS,
                );
                rep.visit_trips += 1;
                trips.push((o, d, arrive));
                trips.push((d, o, arrive + VISIT_DWELL_MS));
            }
        }

        for (o, d, t) in trips {
            let (so, sd) = (&sites[o], &sites[d]);
            if so.node == sd.node {
                rep.same_node += 1;
                continue;
            }
            // 표본을 쓰는 큰 맵은 경로를 출발할 때 찾는다 (건물 노드는 모두 가장 큰 강연결 요소 안)
            let added = if share < 1.0 {
                self.traffic
                    .add_trip_deferred(so.node, sd.node, day_start_ms + t);
                true
            } else {
                self.traffic
                    .add_trip(so.node, sd.node, day_start_ms + t)
                    .is_some()
            };
            if added {
                rep.trips += 1;
                rep.by_use
                    .entry(so.act.use_.expect("분류됨"))
                    .or_default()
                    .trips_from += 1;
                rep.by_use
                    .entry(sd.act.use_.expect("분류됨"))
                    .or_default()
                    .trips_to += 1;
            } else {
                rep.unroutable += 1;
            }
        }
        rep
    }
}
