//! 맵의 거주자·종사자 합계 (인구 보정 확인용): `cargo run --release -p dongne-sim-core --example pop_breakdown -- pyeongtaek-city`
use dongne_world::land_use::{activity, LandUseParams};
use std::path::PathBuf;
fn main() {
    let name = std::env::args().nth(1).unwrap_or("pyeongtaek-city".into());
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../maps")
        .join(&name);
    let w = dongne_world::load_map(&dir).unwrap();
    let lp = LandUseParams::default();
    let (mut apt, mut res, mut wk) = (0.0, 0.0, 0.0);
    for b in &w.buildings {
        let a = activity(b, &lp);
        res += a.residents;
        wk += a.workers;
        if b.kind == "apartments" {
            apt += a.residents;
        }
    }
    println!("{name}: 거주자 {res:.0} (아파트 {apt:.0}), 종사자 {wk:.0}");
}
