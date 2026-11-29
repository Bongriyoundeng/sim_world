"""pbf.py: OSM 추출본에서 bbox 안 요소를 Overpass 모양으로 꺼내기 (ADR 0009).

pyosmium은 .osm(XML)도 같은 방식으로 읽으므로 작은 XML 파일로 확인한다.
"""

from __future__ import annotations

from dongne_gis.osm import OsmData
from dongne_gis.pbf import find_boundary_bbox, read_pbf

OSM = """<?xml version='1.0' encoding='UTF-8'?>
<osm version="0.6" generator="test">
  <node id="1" lat="37.000" lon="127.000" version="1"/>
  <node id="2" lat="37.001" lon="127.000" version="1"/>
  <node id="3" lat="37.010" lon="127.000" version="1"/>
  <node id="4" lat="37.000" lon="127.001" version="1"/>
  <node id="5" lat="37.001" lon="127.001" version="1"/>
  <node id="6" lat="38.000" lon="128.000" version="1"/>
  <node id="7" lat="38.001" lon="128.000" version="1"/>
  <node id="8" lat="37.0005" lon="127.0005" version="1"><tag k="natural" v="tree"/></node>
  <node id="9" lat="37.0006" lon="127.0006" version="1"><tag k="shop" v="bakery"/></node>
  <way id="10" version="1"><nd ref="1"/><nd ref="3"/><tag k="highway" v="residential"/></way>
  <way id="11" version="1"><nd ref="1"/><nd ref="2"/><nd ref="5"/><nd ref="4"/><nd ref="1"/><tag k="building" v="yes"/></way>
  <way id="12" version="1"><nd ref="6"/><nd ref="7"/><tag k="highway" v="primary"/></way>
  <way id="13" version="1"><nd ref="1"/><nd ref="4"/><tag k="power" v="line"/></way>
  <way id="14" version="1"><nd ref="2"/><nd ref="5"/></way>
  <relation id="20" version="1">
    <member type="way" ref="14" role="outer"/>
    <tag k="type" v="multipolygon"/><tag k="landuse" v="grass"/>
  </relation>
  <relation id="30" version="1">
    <member type="way" ref="12" role="outer"/>
    <tag k="boundary" v="administrative"/><tag k="name" v="먼곳"/>
  </relation>
</osm>
"""

BBOX = (36.999, 126.999, 37.002, 127.002)


def _write(tmp_path):
    p = tmp_path / "t.osm"
    p.write_text(OSM, encoding="utf-8")
    return p


def test_keeps_matching_elements_and_outside_nodes(tmp_path):
    d = read_pbf(_write(tmp_path), BBOX)
    ways = {e["id"]: e for e in d["elements"] if e["type"] == "way"}
    nodes = {e["id"]: e for e in d["elements"] if e["type"] == "node"}
    rels = {e["id"] for e in d["elements"] if e["type"] == "relation"}
    # 도로·건물은 남고, 범위 밖 도로(12)와 태그가 안 맞는 웨이(13)는 빠짐
    assert set(ways) == {10, 11, 14}
    assert ways[10]["tags"]["highway"] == "residential"
    # 도로가 범위 밖으로 나가는 노드 3도 들어옴 (경계에서 자르려면 필요)
    assert 3 in nodes and 6 not in nodes
    # 태그가 맞는 점만 tags를 가짐
    assert nodes[8]["tags"] == {"natural": "tree"} and "tags" not in nodes[9]
    # 범위 안 멤버를 가진 토지 피복 릴레이는 남고, 행정 경계 릴레이는 규칙 밖이라 빠짐
    assert rels == {20}


def test_result_reads_like_overpass(tmp_path):
    osm = OsmData.from_overpass(read_pbf(_write(tmp_path), BBOX))
    assert 10 in osm.ways and 20 in osm.relations and 8 in osm.tagged_nodes
    assert osm.nodes[1] == (37.0, 127.0)


def test_boundary_bbox(tmp_path):
    assert find_boundary_bbox(_write(tmp_path), "먼곳") == (38.0, 128.0, 38.001, 128.0)
    assert find_boundary_bbox(_write(tmp_path), "없는곳") is None
