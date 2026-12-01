"""natural=coastline 선의 오른쪽을 바다로 채우는지 (landcover.sea_polygons)."""

from shapely.geometry import LineString

from dongne_gis.landcover import coverage, sea_polygons


def test_right_side_of_coastline_is_sea():
    # 600 m x 600 m map. Coastline runs east -> west through y = 0, so the right side (north) is sea.
    coast = [LineString([(400, 0), (100, 0), (-400, 0)])]
    sea = sea_polygons(coast, 600, 600)
    water = coverage(sea, 600, 600, 30)
    assert water.shape == (20, 20)
    assert water[:10].min() == 1.0  # row 0 = north
    assert water[10:].max() == 0.0


def test_reversed_coastline_flips_sides():
    coast = [LineString([(-400, 0), (400, 0)])]
    water = coverage(sea_polygons(coast, 600, 600), 600, 600, 30)
    assert water[10:].min() == 1.0 and water[:10].max() == 0.0


def test_no_coastline_no_sea():
    assert sea_polygons([], 600, 600) == []
