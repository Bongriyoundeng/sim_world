"""OSM → 토지 피복 레이어 landcover.png (30m 격자, 8비트 RGB).

채널 (0~255 = 셀 면적 대비 비율 0~1):
- R impervious: 건물 지붕 + 도로(선을 유형별 폭으로 버퍼) + 포장 면적(주차장 등)
- G canopy: 나무·숲·잔디·공원 등 녹지와 나무 수관
- B water: 수면(natural=water 등), 하천 선 버퍼, 바다(natural=coastline 선의 오른쪽 — OSM 규칙)

격자는 terrain.png와 같습니다 (행 0 = 북쪽, 열 0 = 서쪽). 폭·반경 기본값의 근거는
docs/design/research-log.md#road-width 를 보세요. "가정"이라고 적힌 값은 근거 없이 정한 값입니다.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from pathlib import Path

import numpy as np
import shapely
from shapely import STRtree
from shapely.geometry import LineString, Point, Polygon, box
from shapely.geometry.base import BaseGeometry
from shapely.ops import polygonize, unary_union

from .buildings import _relation_polygons
from .osm import OsmData, parse_number
from .project import LocalProjection
from .terrain import grid_shape

# 도로의 구조·시설 기준에 관한 규칙 제10조 ③ 표: 도시지역 차로 최소 폭.
# 설계속도 80 km/h 이상 3.25 m, 80 미만 3.00 m. 원도심 도로는 80 미만으로 보고 3.00 m를 쓴다.
LANE_WIDTH_M = 3.0
LANE_WIDTH_FAST_M = 3.25  # motorway·trunk (설계속도 80 이상으로 가정)
# 같은 규칙 제16조 ③: 보도 유효폭 최소 2 m.
FOOTWAY_WIDTH_M = 2.0

# lanes 태그가 없을 때 차로 수 (가정: 유형별 흔한 값)
DEFAULT_LANES = {
    "motorway": 4, "trunk": 4, "primary": 4, "secondary": 2, "tertiary": 2,
    "motorway_link": 1, "trunk_link": 1, "primary_link": 1, "secondary_link": 1, "tertiary_link": 1,
    "unclassified": 2, "residential": 2, "living_street": 1, "service": 1, "busway": 1, "road": 2,
}
# 차로가 아닌 길의 전체 폭 (m)
PATH_WIDTH_M = {
    "footway": FOOTWAY_WIDTH_M,   # 규칙 제16조 보도 최소 유효폭
    "pedestrian": 4.0,            # 가정: 보행자 전용 거리
    "steps": FOOTWAY_WIDTH_M,     # 가정: 보도와 같게
    "cycleway": 1.5,              # 가정
    "path": 1.5,                  # 가정 (비포장일 수 있으나 포장으로 셈)
    "track": 3.0,                 # 가정
}
# 불투수로 세지 않는 highway 값 (실내 통로, 계획·공사 중)
SKIP_HIGHWAY = {"corridor", "proposed", "construction", "elevator", "platform", "bus_stop"}

TREE_RADIUS_M = 3.0          # 가정: natural=tree 점 하나의 수관 반경
TREE_ROW_WIDTH_M = 6.0       # 가정: natural=tree_row 수관 폭
# 하천 선의 수면 폭 (가정). 수면 폴리곤(natural=water 등)이 있으면 그쪽이 우선 반영된다.
WATERWAY_WIDTH_M = {"river": 20.0, "stream": 8.0, "canal": 8.0, "drain": 2.0, "ditch": 1.5}

GREEN = {
    "natural": {"wood", "tree_row", "scrub"},
    "landuse": {"forest", "grass", "meadow", "park", "village_green", "recreation_ground"},
    "leisure": {"park", "garden"},
}
PAVED_AMENITY = {"parking", "fuel", "marketplace", "bus_station"}


def road_width(tags: dict) -> float | None:
    hw = tags.get("highway")
    if hw is None or hw in SKIP_HIGHWAY:
        return None
    w = parse_number(tags.get("width"))
    if w and 0 < w < 60:
        return float(w)
    if hw in PATH_WIDTH_M:
        return PATH_WIDTH_M[hw]
    lanes = parse_number(tags.get("lanes"))
    n = int(lanes) if lanes and lanes > 0 else DEFAULT_LANES.get(hw, 1)
    lane = LANE_WIDTH_FAST_M if hw.split("_")[0] in ("motorway", "trunk") else LANE_WIDTH_M
    return n * lane


def _is_green(tags: dict) -> bool:
    return any(tags.get(k) in v for k, v in GREEN.items())


def _is_water_area(tags: dict) -> bool:
    return (
        tags.get("natural") == "water"
        or tags.get("waterway") in ("riverbank", "dock")
        or tags.get("landuse") in ("reservoir", "basin")
    )


def _is_paved_area(tags: dict) -> bool:
    return tags.get("amenity") in PAVED_AMENITY or ("highway" in tags and tags.get("area") == "yes")


@dataclass
class Layers:
    impervious: list[BaseGeometry]
    canopy: list[BaseGeometry]
    water: list[BaseGeometry]
    # natural=coastline 선 (방향 유지: 왼쪽 땅, 오른쪽 바다)
    coast: list[LineString] = field(default_factory=list)


def sea_polygons(coast: list[LineString], width_m: float, height_m: float) -> list[BaseGeometry]:
    """해안선으로 맵 사각형을 나눈 조각 중 바다 쪽 조각.

    OSM 해안선은 땅을 왼쪽, 바다를 오른쪽에 두고 그린다(https://wiki.openstreetmap.org/wiki/Tag:natural=coastline).
    해안선 선분마다 가운데에서 오른쪽(바다)·왼쪽(땅)으로 조금 떨어진 점이 어느 조각에 드는지 세어
    바다 표가 많은 조각을 바다로 본다. 해안선이 맵 안에서 끊겨 있으면 그 부근은 틀릴 수 있다.
    """
    area = box(-width_m / 2, -height_m / 2, width_m / 2, height_m / 2)
    clipped = []
    for line in coast:
        c = line.intersection(area)
        clipped += [g for g in getattr(c, "geoms", [c]) if isinstance(g, LineString) and not g.is_empty]
    if not clipped:
        return []
    faces = list(polygonize(unary_union([area.boundary, *clipped])))
    if not faces:
        return []
    pts_sea, pts_land = [], []
    for line in coast:
        xy = np.asarray(line.coords)
        if len(xy) < 2:
            continue
        a, b = xy[:-1], xy[1:]
        d = b - a
        n = np.hypot(d[:, 0], d[:, 1])
        ok = n > 1e-6
        mid = (a[ok] + b[ok]) / 2
        right = np.stack([d[ok, 1], -d[ok, 0]], axis=1) / n[ok, None] * 2.0
        pts_sea.append(mid + right)
        pts_land.append(mid - right)
    if not pts_sea:
        return []
    tree = STRtree(faces)
    votes = np.zeros(len(faces))
    for pts, sign in ((np.concatenate(pts_sea), 1.0), (np.concatenate(pts_land), -1.0)):
        _, fi = tree.query(shapely.points(pts), predicate="within")
        np.add.at(votes, fi, sign)
    return [f for f, v in zip(faces, votes) if v > 0]


def collect(osm: OsmData, proj: LocalProjection) -> Layers:
    imp, green, water, coast = [], [], [], []

    for way in osm.ways.values():
        tags = way.get("tags") or {}
        if not tags:
            continue
        pts = osm.way_coords(way, proj)
        if not pts or len(pts) < 2:
            continue
        closed = len(pts) >= 4 and pts[0] == pts[-1]
        poly = Polygon(pts).buffer(0) if closed else None

        if "building" in tags and poly is not None:
            imp.append(poly)
        if _is_paved_area(tags):
            if poly is not None:
                imp.append(poly)
        elif "highway" in tags:
            w = road_width(tags)
            if w:
                imp.append(LineString(pts).buffer(w / 2, cap_style="flat"))
        if tags.get("natural") == "tree_row":
            green.append(LineString(pts).buffer(TREE_ROW_WIDTH_M / 2))
        elif _is_green(tags) and poly is not None:
            green.append(poly)
        if _is_water_area(tags) and poly is not None:
            water.append(poly)
        elif tags.get("waterway") in WATERWAY_WIDTH_M and tags.get("tunnel") not in ("yes", "culvert"):
            water.append(LineString(pts).buffer(WATERWAY_WIDTH_M[tags["waterway"]] / 2))
        if tags.get("natural") == "coastline":
            coast.append(LineString(pts))

    for rel in osm.relations.values():
        tags = rel.get("tags") or {}
        targets = []
        if "building" in tags or _is_paved_area(tags):
            targets.append(imp)
        if _is_green(tags):
            targets.append(green)
        if _is_water_area(tags):
            targets.append(water)
        if targets:
            polys = [p.buffer(0) for p in _relation_polygons(osm, rel, proj)]
            for t in targets:
                t.extend(polys)

    for node in osm.tagged_nodes.values():
        if (node.get("tags") or {}).get("natural") == "tree":
            green.append(Point(proj.to_local(node["lat"], node["lon"])).buffer(TREE_RADIUS_M))

    return Layers(imp, green, water, coast)


def coverage(geoms: list[BaseGeometry], width_m: float, height_m: float, resolution_m: float) -> np.ndarray:
    """도형 합집합이 각 셀 면적에서 차지하는 비율 (행 0 = 북쪽). 겹친 부분은 한 번만 센다."""
    rows, cols = grid_shape(width_m, height_m, resolution_m)
    out = np.zeros((rows, cols), dtype=np.float64)
    geoms = [g for g in geoms if not g.is_empty]
    if not geoms:
        return out
    area = box(-width_m / 2, -height_m / 2, width_m / 2, height_m / 2)
    union = unary_union(geoms).intersection(area)
    parts = [g for g in getattr(union, "geoms", [union]) if not g.is_empty]
    tree = STRtree(parts)
    parts_arr = np.asarray(parts, dtype=object)
    # 시 단위 격자(100만 셀)를 위해 BLOCK×BLOCK 셀 묶음마다 도형을 먼저 잘라 작게 만든 뒤,
    # 그 안의 셀 상자와 한꺼번에 교차 면적을 잰다. 결과는 셀마다 따로 잰 것과 같다.
    block = 32
    cell_area = resolution_m * resolution_m
    for r0 in range(0, rows, block):
        for c0 in range(0, cols, block):
            r1, c1 = min(rows, r0 + block), min(cols, c0 + block)
            bx0 = -width_m / 2 + c0 * resolution_m
            by1 = height_m / 2 - r0 * resolution_m
            blk = box(bx0, height_m / 2 - r1 * resolution_m, -width_m / 2 + c1 * resolution_m, by1)
            hit = tree.query(blk, predicate="intersects")
            if not len(hit):
                continue
            pieces = shapely.intersection(parts_arr[hit], blk)
            pieces = pieces[~shapely.is_empty(pieces)]
            rr, cc = np.meshgrid(np.arange(r0, r1), np.arange(c0, c1), indexing="ij")
            x0 = -width_m / 2 + cc.ravel() * resolution_m
            y1 = height_m / 2 - rr.ravel() * resolution_m
            cells = shapely.box(x0, y1 - resolution_m, x0 + resolution_m, y1)
            ptree = STRtree(pieces)
            ci, pi = ptree.query(cells, predicate="intersects")
            if not len(ci):
                continue
            areas = shapely.area(shapely.intersection(cells[ci], pieces[pi]))
            acc = np.zeros(len(cells))
            np.add.at(acc, ci, areas)
            out[r0:r1, c0:c1] = np.minimum(1.0, acc / cell_area).reshape(r1 - r0, c1 - c0)
    return out


def to_rgb(impervious: np.ndarray, canopy: np.ndarray, water: np.ndarray) -> np.ndarray:
    stack = np.stack([impervious, canopy, water], axis=-1)
    return np.clip(np.rint(stack * 255), 0, 255).astype(np.uint8)


def write_png_rgb8(path: Path, rgb: np.ndarray) -> None:
    import struct
    import zlib

    rows, cols, _ = rgb.shape
    raw = b"".join(b"\x00" + rgb[r].tobytes() for r in range(rows))

    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    ihdr = struct.pack(">IIBBBBB", cols, rows, 8, 2, 0, 0, 0)
    Path(path).write_bytes(
        b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")
    )


def read_png_rgb8(path: Path) -> np.ndarray:
    import struct
    import zlib

    data = Path(path).read_bytes()
    pos, idat, width = 8, b"", 0
    while pos < len(data):
        (length,) = struct.unpack(">I", data[pos : pos + 4])
        kind, body = data[pos + 4 : pos + 8], data[pos + 8 : pos + 8 + length]
        if kind == b"IHDR":
            width, _, depth, color = struct.unpack(">IIBB", body[:10])
            assert depth == 8 and color == 2
        elif kind == b"IDAT":
            idat += body
        pos += 12 + length
    raw = zlib.decompress(idat)
    stride = 1 + width * 3
    rows = [np.frombuffer(raw[i * stride + 1 : (i + 1) * stride], dtype=np.uint8).reshape(width, 3)
            for i in range(len(raw) // stride)]
    return np.stack(rows)


def build_landcover(
    out: Path, osm: OsmData, proj: LocalProjection, width_m: float, height_m: float, resolution_m: float = 30
) -> dict[str, np.ndarray]:
    layers = collect(osm, proj)
    grids = {
        "impervious": coverage(layers.impervious, width_m, height_m, resolution_m),
        "canopy": coverage(layers.canopy, width_m, height_m, resolution_m),
        "water": coverage(layers.water + sea_polygons(layers.coast, width_m, height_m), width_m, height_m,
                          resolution_m),
    }
    write_png_rgb8(Path(out) / "landcover.png", to_rgb(grids["impervious"], grids["canopy"], grids["water"]))
    return grids


def landcover_info(resolution_m: float = 30) -> dict:
    """manifest.json의 `landcover` 블록."""
    return {
        "file": "landcover.png",
        "resolution_m": resolution_m,
        "channels": {"r": "impervious", "g": "canopy", "b": "water"},
        "scale": 255,
    }
