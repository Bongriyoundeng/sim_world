"""OSM PBF 추출본(예: Geofabrik 대한민국)에서 bbox 안 요소를 Overpass 응답 모양으로 꺼낸다.

공개 Overpass 서버는 시(市) 단위처럼 큰 범위를 받기 어렵다(과부하 시 502, 큰 쿼리는 시간 초과).
그래서 큰 맵은 지역 추출본 파일을 내려받아 여기서 읽는다. 근거: docs/adr/0009-wider-map.md

결과는 `fetch.map_query`가 고르는 것과 같은 요소(도로·건물·토지 피복)이고,
`OsmData.from_overpass`가 그대로 읽을 수 있는 dict다. 웨이가 bbox 밖 노드를 쓰면 그 노드도 넣는다
(Overpass `>;`와 같음 — 도로를 경계에서 자르려면 밖 좌표가 필요하다).

읽는 순서 (PBF는 노드 → 웨이 → 릴레이 순으로 저장돼 있어 여러 번 훑는다):
1. 릴레이: 태그가 맞는 릴레이와 그 멤버 웨이 번호
2. 노드: bbox 안 노드 좌표, 태그가 맞는 점(나무 등)
3. 웨이: 태그가 맞고 bbox 안 노드를 하나라도 쓰는 웨이, 남은 릴레이의 멤버 웨이
4. 노드: 3에서 쓰지만 bbox 밖이라 아직 없는 노드 좌표
"""

from __future__ import annotations

import hashlib
import json
import re
from pathlib import Path

import osmium

from .fetch import DEFAULT_CACHE, BBox

# fetch.map_query와 같은 규칙 (키, 값 정규식 — None이면 값 상관없음)
_RULES: list[tuple[str, re.Pattern | None]] = [
    ("natural", re.compile(r"^(wood|tree_row|tree|scrub|water|coastline)$")),
    ("landuse", re.compile(r"^(forest|grass|meadow|park|village_green|recreation_ground)$")),
    ("leisure", re.compile(r"^(park|garden)$")),
    ("amenity", re.compile(r"^(parking|fuel|marketplace|bus_station)$")),
    ("waterway", None),
]


def _matches(kind: str, tags: dict[str, str]) -> bool:
    if kind == "w" and ("highway" in tags or "building" in tags):
        return True
    if kind == "r" and "building" in tags:
        return True
    for k, pat in _RULES:
        v = tags.get(k)
        if v is not None and (pat is None or pat.match(v)):
            return True
    return False


def _inside(lat: float, lon: float, bbox: BBox) -> bool:
    s, w, n, e = bbox
    return s <= lat <= n and w <= lon <= e


def _tags(obj) -> dict[str, str]:
    return {t.k: t.v for t in obj.tags}


def read_pbf(path: Path, bbox: BBox) -> dict:
    """PBF에서 bbox 안 도로·건물·토지 피복 요소를 Overpass JSON 모양으로 돌려준다."""
    path = Path(path)
    header = osmium.io.Reader(str(path), osmium.osm.osm_entity_bits.NOTHING).header()
    stamp = header.get("osmosis_replication_timestamp") or header.get("timestamp") or None

    # 1. 릴레이
    relations: dict[int, dict] = {}
    member_ways: set[int] = set()
    for r in osmium.FileProcessor(str(path), osmium.osm.RELATION):
        tags = _tags(r)
        if not _matches("r", tags):
            continue
        members = [{"type": {"n": "node", "w": "way", "r": "relation"}[m.type], "ref": m.ref, "role": m.role}
                   for m in r.members]
        relations[r.id] = {"type": "relation", "id": r.id, "members": members, "tags": tags}
        member_ways.update(m["ref"] for m in members if m["type"] == "way")

    # 2. bbox 안 노드
    nodes: dict[int, tuple[float, float]] = {}
    tagged: dict[int, dict] = {}
    for n in osmium.FileProcessor(str(path), osmium.osm.NODE):
        loc = n.location
        if not loc.valid():
            continue
        lat, lon = loc.lat, loc.lon
        if not _inside(lat, lon, bbox):
            continue
        nodes[n.id] = (lat, lon)
        if len(n.tags):
            tags = _tags(n)
            if _matches("n", tags):
                tagged[n.id] = tags

    # 3. 웨이
    ways: dict[int, dict] = {}
    rel_ways: dict[int, dict] = {}
    for w in osmium.FileProcessor(str(path), osmium.osm.WAY):
        refs = [nd.ref for nd in w.nodes]
        if w.id in member_ways:
            rel_ways[w.id] = {"type": "way", "id": w.id, "nodes": refs, "tags": _tags(w)}
            continue
        if not any(r in nodes for r in refs):
            continue
        tags = _tags(w)
        if _matches("w", tags):
            ways[w.id] = {"type": "way", "id": w.id, "nodes": refs, "tags": tags}

    # 릴레이는 멤버 웨이가 하나라도 bbox 안 노드를 쓸 때만 남긴다
    kept_rel = {}
    for rid, rel in relations.items():
        mw = [m["ref"] for m in rel["members"] if m["type"] == "way" and m["ref"] in rel_ways]
        if any(any(n in nodes for n in rel_ways[i]["nodes"]) for i in mw):
            kept_rel[rid] = rel
            for i in mw:
                ways.setdefault(i, rel_ways[i])

    # 4. 웨이가 쓰는 bbox 밖 노드
    missing = {r for w in ways.values() for r in w["nodes"] if r not in nodes}
    if missing:
        for n in osmium.FileProcessor(str(path), osmium.osm.NODE):
            if n.id in missing and n.location.valid():
                nodes[n.id] = (n.location.lat, n.location.lon)

    elements: list[dict] = []
    for nid, (lat, lon) in nodes.items():
        el = {"type": "node", "id": nid, "lat": lat, "lon": lon}
        if nid in tagged:
            el["tags"] = tagged[nid]
        elements.append(el)
    elements += ways.values()
    elements += kept_rel.values()
    return {"osm3s": {"timestamp_osm_base": stamp, "source": path.name}, "elements": elements}


def read_pbf_cached(path: Path, bbox: BBox, cache_dir: Path | None = None, refresh: bool = False) -> dict:
    """`read_pbf` 결과를 data-raw/에 캐시한다 (파일 이름·크기·bbox가 같으면 다시 읽지 않음)."""
    path = Path(path)
    cache_dir = Path(cache_dir) if cache_dir else DEFAULT_CACHE
    key = hashlib.sha256(
        f"{path.name}|{path.stat().st_size}|rules-v2|{','.join(f'{v:.6f}' for v in bbox)}".encode()
    ).hexdigest()[:16]
    out = cache_dir / f"pbf-{key}.json"
    if out.exists() and not refresh:
        return json.loads(out.read_text(encoding="utf-8"))
    data = read_pbf(path, bbox)
    cache_dir.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    return data


def find_boundary_bbox(path: Path, name: str, admin_level: str | None = None) -> BBox | None:
    """행정 경계 릴레이(boundary=administrative, name=…)의 바깥 경계 bbox."""
    path = Path(path)
    ways: set[int] = set()
    for r in osmium.FileProcessor(str(path), osmium.osm.RELATION):
        if r.tags.get("boundary") == "administrative" and r.tags.get("name") == name and (
            admin_level is None or r.tags.get("admin_level") == admin_level
        ):
            ways |= {m.ref for m in r.members if m.type == "w" and m.role in ("outer", "")}
    if not ways:
        return None
    refs: set[int] = set()
    for w in osmium.FileProcessor(str(path), osmium.osm.WAY):
        if w.id in ways:
            refs.update(nd.ref for nd in w.nodes)
    lats, lons = [], []
    for n in osmium.FileProcessor(str(path), osmium.osm.NODE):
        if n.id in refs and n.location.valid():
            lats.append(n.location.lat)
            lons.append(n.location.lon)
    return (min(lats), min(lons), max(lats), max(lons)) if lats else None
