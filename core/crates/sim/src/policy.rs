//! 기후 정책 명령 (2단계 #41): 가로수·포켓 공원·투수성 포장. 정책 카드: schema/policies/climate.json
//!
//! 명령은 토지 피복·구역을 바꾸고, 폭염(heat.rs)·침수(flood.rs) 모델이 그 값을 읽는다.
//! 비용은 `Simulation::policy_cost_pending`에 쌓였다가 다음 계절 예산에서 빠진다.
//! 근거와 가정: docs/design/research-log.md#climate-policy

use dongne_api::ZoneArea;
use dongne_world::rasters::LandCover;
use dongne_world::{World, Zone};

use crate::economy::{land_values, EconomyParams};
use crate::flood::vehicle_road_cells;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PolicyParams {
    /// 가로수 한 번에 늘리는 셀 수관 비율 (정책 카드 예시 +0.3, 가정)
    pub tree_canopy: f64,
    /// 셀당 가로수 그루 수 — 30 m 셀, 양쪽 보도, 간격 8 m (research-log.md#streetscape) → 2 × 30 / 8
    pub trees_per_cell: f64,
    /// 가로수 한 그루 식재비 (원, 가정)
    pub tree_cost: f64,
    /// 포켓 공원 셀에 남는 불투수 비율 — Iowa DOT 4A-5 공원 불투수 8%
    pub park_impervious: f64,
    /// 포켓 공원 조성비 (원/㎡, 가정). 땅값(경제 모델 토지가치)은 따로 더함
    pub park_build_cost_per_m2: f64,
    /// 투수성 포장으로 바꾸는 포장 비율 (가정)
    pub paving_share: f64,
    /// 투수성 포장 공사비 (원/㎡, 가정)
    pub paving_cost_per_m2: f64,
}

impl Default for PolicyParams {
    fn default() -> Self {
        Self {
            tree_canopy: 0.3,
            trees_per_cell: 7.5,
            tree_cost: 500_000.0,
            park_impervious: 0.08,
            park_build_cost_per_m2: 200_000.0,
            paving_share: 0.5,
            paving_cost_per_m2: 100_000.0,
        }
    }
}

fn landcover(world: &mut World) -> &mut LandCover {
    let (rows, cols) = (world.zones.rows, world.zones.cols);
    let ok = world
        .landcover
        .as_ref()
        .is_some_and(|l| l.impervious.rows == rows && l.impervious.cols == cols);
    if !ok {
        world.landcover = Some(LandCover::empty(rows, cols));
    }
    world.landcover.as_mut().expect("방금 채움")
}

fn fraction(v: Option<f64>, default: f64, name: &str) -> Result<f64, String> {
    let v = v.unwrap_or(default);
    if !(v.is_finite() && v > 0.0 && v <= 1.0) {
        return Err(format!("{name}는 0보다 크고 1 이하여야 함 ({v})"));
    }
    Ok(v)
}

/// 범위 안 셀 중 `keep`을 만족하는 셀 (없으면 거부 사유).
fn targets(
    world: &World,
    area: &ZoneArea,
    keep: impl Fn(usize) -> bool,
    what: &str,
) -> Result<Vec<(u32, u32)>, String> {
    let cols = world.zones.cols;
    let cells: Vec<(u32, u32)> = world
        .zones
        .resolve(area)?
        .into_iter()
        .filter(|&(r, c)| keep((r * cols + c) as usize))
        .collect();
    if cells.is_empty() {
        return Err(format!("범위 안에 {what} 셀이 없음"));
    }
    Ok(cells)
}

/// 가로수: 차량 도로가 지나는 셀의 수관을 올린다 (수면을 뺀 나머지까지). (바뀐 셀 수, 비용)
pub fn plant_trees(
    world: &mut World,
    area: &ZoneArea,
    canopy: Option<f64>,
    p: &PolicyParams,
) -> Result<(u32, f64), String> {
    let add = fraction(canopy, p.tree_canopy, "canopy")?;
    let road = vehicle_road_cells(world);
    let cells = targets(world, area, |i| road[i], "차량 도로가 지나는")?;
    let lc = landcover(world);
    let mut cost = 0.0;
    for &(r, c) in &cells {
        let room = (1.0 - lc.water.get(r, c) - lc.canopy.get(r, c)).max(0.0) as f64;
        let d = add.min(room);
        lc.canopy.set(r, c, (lc.canopy.get(r, c) as f64 + d) as f32);
        cost += p.trees_per_cell * p.tree_cost * d / p.tree_canopy;
    }
    Ok((cells.len() as u32, cost))
}

/// 포켓 공원: 차량 도로도 하천도 없는 셀을 공원 구역으로, 불투수를 공원 수준으로 낮춘다.
/// 비용 = (바꾸기 전 토지가치 + 조성비) × 면적.
pub fn pocket_park(
    world: &mut World,
    area: &ZoneArea,
    p: &PolicyParams,
    economy: &EconomyParams,
) -> Result<(u32, f64), String> {
    let road = vehicle_road_cells(world);
    let water: Vec<bool> = match &world.landcover {
        Some(l) if l.water.values.len() == road.len() => {
            l.water.values.iter().map(|&w| w >= 0.5).collect()
        }
        _ => vec![false; road.len()],
    };
    let cells = targets(
        world,
        area,
        |i| !road[i] && !water[i],
        "차량 도로·하천이 없는",
    )?;
    let lv = land_values(world, economy);
    let cell_area = world.zones.resolution_m * world.zones.resolution_m;
    let cols = world.zones.cols;
    let cost: f64 = cells
        .iter()
        .map(|&(r, c)| (lv[(r * cols + c) as usize] + p.park_build_cost_per_m2) * cell_area)
        .sum();
    world.zones.set(&cells, Some(Zone::Park));
    let lc = landcover(world);
    for &(r, c) in &cells {
        let imp = lc.impervious.get(r, c).min(p.park_impervious as f32);
        lc.impervious.set(r, c, imp);
        lc.permeable.set(r, c, 0.0);
    }
    Ok((cells.len() as u32, cost))
}

/// 투수성 포장: 차량 도로가 지나는 셀 포장(불투수)의 `share`를 투수성 포장으로 바꾼다.
pub fn permeable_paving(
    world: &mut World,
    area: &ZoneArea,
    share: Option<f64>,
    p: &PolicyParams,
) -> Result<(u32, f64), String> {
    let share = fraction(share, p.paving_share, "share")?;
    let road = vehicle_road_cells(world);
    let cells = targets(world, area, |i| road[i], "차량 도로가 지나는")?;
    let cell_area = world.zones.resolution_m * world.zones.resolution_m;
    let lc = landcover(world);
    let mut cost = 0.0;
    for &(r, c) in &cells {
        let imp = lc.impervious.get(r, c) as f64;
        let moved = imp * share;
        lc.impervious.set(r, c, (imp - moved) as f32);
        lc.permeable
            .set(r, c, (lc.permeable.get(r, c) as f64 + moved) as f32);
        cost += moved * cell_area * p.paving_cost_per_m2;
    }
    Ok((cells.len() as u32, cost))
}
