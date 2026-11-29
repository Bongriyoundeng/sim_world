//! 클라이언트·AI → 코어 명령. JSON 예시: `schema/commands/examples/`.
//!
//! JSON 형식은 `{"type": "add_road", ...}`처럼 `type` 필드로 종류를 구분한다.

use serde::{Deserialize, Serialize};

/// 로컬 미터 좌표 (x 동쪽, y 북쪽).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// 새 도로의 끝. 기존 노드 번호나 좌표로 준다.
/// 좌표는 가까운 노드(코어의 스냅 반경 안)에 붙고, 없으면 새 노드가 된다.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoadEnd {
    Node(u32),
    Point(Point),
}

/// 구역 종류.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zone {
    Residential,
    Commercial,
    Office,
    Park,
}

/// 구역을 칠할 범위. 셀은 `[행, 열]` (terrain과 같은 격자, 행 0 = 북쪽).
/// 폴리곤은 셀 중심이 안에 들어가는 셀을 칠한다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneArea {
    Cells(Vec<[u32; 2]>),
    Polygon(Vec<Point>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Command {
    /// 두 끝을 잇는 직선 도로를 놓는다.
    AddRoad {
        from: RoadEnd,
        to: RoadEnd,
        highway: String,
        /// 양방향 합계 차선 수. 없으면 유형별 기본값.
        #[serde(default)]
        lanes: Option<u32>,
        #[serde(default)]
        oneway: bool,
    },
    /// 도로 엣지를 없앤다. 그 위에 있던 차량은 끝까지 빠져나간다.
    RemoveRoad { edge: u32 },
    /// 범위의 셀에 구역을 지정한다. `zone`이 null이면 지정을 지운다.
    SetZone { area: ZoneArea, zone: Option<Zone> },
    /// 가로수 심기 (기후 정책 #41): 범위 안 차량 도로가 지나는 셀의 수관 비율을 `canopy`만큼 올린다.
    PlantTrees {
        area: ZoneArea,
        /// 셀 수관 비율 증가 (0~1, 없으면 코어 기본값)
        #[serde(default)]
        canopy: Option<f64>,
    },
    /// 포켓 공원 (#41): 범위 안 차량 도로가 없는 셀을 공원 구역으로 바꾸고 포장을 걷어 낸다.
    PocketPark { area: ZoneArea },
    /// 재산세 실효 세율을 바꾼다 (연, 0~0.05). 다음 계절 예산과 토지가치(세금 자본화)에 반영된다.
    SetTaxRate { property_tax_rate: f64 },
    /// 투수성 포장 (#41): 범위 안 차량 도로가 지나는 셀 포장의 `share`만큼을 투수성 포장으로 바꾼다.
    PermeablePaving {
        area: ZoneArea,
        /// 바꿀 포장 비율 (0~1, 없으면 코어 기본값)
        #[serde(default)]
        share: Option<f64>,
    },
    /// 보상금 (3단계 #85 계절 목표): 예산 잔액에 `amount`원을 더한다 (0 초과 100억 이하).
    Grant { amount: f64, reason: String },
}

/// 명령 처리 결과. 코어 → 클라이언트·AI 이벤트.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandOutcome {
    /// `submit`이 돌려준 번호
    pub id: u64,
    /// 적용된 틱
    pub tick: u64,
    pub result: CommandResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum CommandResult {
    /// 적용됨. 새로 생긴 엣지·노드, 바뀐 셀 수, 경로를 다시 찾은 차량 수
    Applied {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        edge: Option<u32>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        new_nodes: Vec<u32>,
        #[serde(default, skip_serializing_if = "is_zero")]
        cells: u32,
        #[serde(default, skip_serializing_if = "is_zero")]
        rerouted: u32,
        /// 정책 비용 (원, 다음 계절 예산에서 빠짐)
        #[serde(default, skip_serializing_if = "is_zero_f")]
        cost: f64,
    },
    /// 거부됨. 상태는 바뀌지 않는다.
    Rejected { reason: String },
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

fn is_zero_f(n: &f64) -> bool {
    *n == 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(json: &str) -> Command {
        let c: Command = serde_json::from_str(json).unwrap();
        let back: Command = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert_eq!(c, back);
        c
    }

    #[test]
    fn schema_examples_parse() {
        let add = round_trip(include_str!(
            "../../../../schema/commands/examples/add_road.json"
        ));
        assert!(matches!(add, Command::AddRoad { oneway: false, .. }));
        let remove = round_trip(include_str!(
            "../../../../schema/commands/examples/remove_road.json"
        ));
        assert_eq!(remove, Command::RemoveRoad { edge: 42 });
        let grant = round_trip(include_str!(
            "../../../../schema/commands/examples/grant.json"
        ));
        assert!(matches!(grant, Command::Grant { amount, .. } if amount == 500_000_000.0));
        let cells = round_trip(include_str!(
            "../../../../schema/commands/examples/set_zone_cells.json"
        ));
        assert!(matches!(
            cells,
            Command::SetZone {
                zone: Some(Zone::Residential),
                ..
            }
        ));
        let poly = round_trip(include_str!(
            "../../../../schema/commands/examples/set_zone_polygon.json"
        ));
        assert!(matches!(
            poly,
            Command::SetZone {
                area: ZoneArea::Polygon(_),
                zone: Some(Zone::Commercial)
            }
        ));
    }

    #[test]
    fn climate_policy_examples_parse() {
        let trees = round_trip(include_str!(
            "../../../../schema/commands/examples/plant_trees.json"
        ));
        assert!(matches!(
            trees,
            Command::PlantTrees {
                canopy: Some(c),
                ..
            } if c == 0.3
        ));
        let park = round_trip(include_str!(
            "../../../../schema/commands/examples/pocket_park.json"
        ));
        assert!(matches!(park, Command::PocketPark { .. }));
        let paving = round_trip(include_str!(
            "../../../../schema/commands/examples/permeable_paving.json"
        ));
        assert!(matches!(
            paving,
            Command::PermeablePaving {
                area: ZoneArea::Polygon(_),
                share: Some(_)
            }
        ));
        let tax = round_trip(include_str!(
            "../../../../schema/commands/examples/set_tax_rate.json"
        ));
        assert_eq!(
            tax,
            Command::SetTaxRate {
                property_tax_rate: 0.003
            }
        );
        // 기본값을 쓰는 짧은 형식
        let c: Command =
            serde_json::from_str(r#"{"type":"plant_trees","area":{"cells":[[1,2]]}}"#).unwrap();
        assert_eq!(
            c,
            Command::PlantTrees {
                area: ZoneArea::Cells(vec![[1, 2]]),
                canopy: None
            }
        );
    }

    /// 정책 카드마다 명령이 있고, `evidence`가 research-log.md에 있는 앵커를 가리킨다.
    #[test]
    fn policy_cards_have_commands_and_evidence() {
        let cards: serde_json::Value =
            serde_json::from_str(include_str!("../../../../schema/policies/climate.json")).unwrap();
        let log = include_str!("../../../../docs/design/research-log.md");
        let cards = cards["cards"].as_array().unwrap();
        assert_eq!(cards.len(), 3);
        for card in cards {
            let cmd = card["command"].as_str().unwrap();
            let json = format!(r#"{{"type":"{cmd}","area":{{"cells":[[0,0]]}}}}"#);
            serde_json::from_str::<Command>(&json).unwrap();
            let ev = card["evidence"].as_str().unwrap();
            let anchor = ev.split('#').nth(1).expect("앵커가 있는 근거 링크");
            assert!(
                log.contains(&format!("<a id=\"{anchor}\"></a>")),
                "{ev} 앵커가 research-log.md에 없음"
            );
            assert!(!card["side_effects"].as_array().unwrap().is_empty());
        }
    }

    #[test]
    fn outcome_json_shape() {
        let o = CommandOutcome {
            id: 3,
            tick: 10,
            result: CommandResult::Rejected {
                reason: "없는 엣지".into(),
            },
        };
        let v: serde_json::Value = serde_json::to_value(&o).unwrap();
        assert_eq!(v["result"]["status"], "rejected");
        let a = CommandResult::Applied {
            edge: Some(5),
            new_nodes: vec![],
            cells: 0,
            rerouted: 2,
            cost: 0.0,
        };
        let v = serde_json::to_value(&a).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"status": "applied", "edge": 5, "rerouted": 2})
        );
    }
}
