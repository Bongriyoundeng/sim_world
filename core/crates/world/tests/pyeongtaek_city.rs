//! 평택시 전체 맵 패키지 maps/pyeongtaek-city (ADR 0009)를 읽는 통합 테스트.

use std::path::PathBuf;

use dongne_world::load_map;

fn map_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../maps/pyeongtaek-city")
}

/// 2026-11-28 Geofabrik 추출본 기준 측정값은 건물 47,270개·노드 44,464개·SCC 0.976 (ADR 0009).
/// OSM이 갱신돼 맵을 다시 만들어도 깨지지 않게 하한만 둔다.
#[test]
fn loads_whole_city() {
    let world = load_map(&map_dir()).expect("평택시 맵 패키지를 읽을 수 있어야 함");
    let s = world.road_graph.stats();
    println!("{s:?}");
    assert_eq!(world.manifest.extent_m.width, 35200.0);
    assert_eq!(world.manifest.extent_m.height, 27500.0);
    assert!(s.nodes > 30_000, "시 전체 도로 노드 {}", s.nodes);
    assert!(
        world.buildings.len() > 40_000,
        "건물 {}",
        world.buildings.len()
    );
    assert!(
        s.largest_scc_ratio >= 0.8,
        "최대 강연결 요소 비율 {}",
        s.largest_scc_ratio
    );
    let z = &world.zones;
    assert_eq!((z.cols, z.rows), (1174, 917));
    let lc = world.landcover.as_ref().expect("토지 피복");
    assert_eq!((lc.impervious.cols, lc.impervious.rows), (1174, 917));
    assert_eq!(world.terrain.as_ref().expect("지형").cols, 1174);
}
