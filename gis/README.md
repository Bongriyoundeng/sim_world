# gis/ — 지도 데이터 변환 (Python)

동네 범위를 넣으면 OSM(도로·건물)과 Copernicus DEM(지형)을 받아 [맵 패키지](../schema/map-package/README.md)를 만듭니다.

```sh
cd gis && uv run pytest
```

## 맵 패키지 만들기 (도로·건물·지형·토지 피복)

```sh
cd gis
uv run python -m dongne_gis build --name pyeongtaek-station --lat 36.993 --lon 127.087 --size 1500 --out ../maps/pyeongtaek-station
uv run python -m dongne_gis check --lat 36.993 --lon 127.087 --size 1500   # 평택역·통복천 포함, 통복천 저지대 확인
```

시 전체처럼 큰 범위는 공개 Overpass가 받지 못해서, Geofabrik 대한민국 추출본을 `data-raw/geofabrik/`에 받아 `--pbf`로 읽습니다 ([ADR 0009](../docs/adr/0009-wider-map.md)).

```sh
curl -L -o ../data-raw/geofabrik/south-korea-261128.osm.pbf https://download.geofabrik.de/asia/south-korea/south-korea-261128.osm.pbf
uv run python -m dongne_gis build --name pyeongtaek-city --lat 37.0212 --lon 126.9584 --size 35200 --height 27500 \
  --pbf ../data-raw/geofabrik/south-korea-261128.osm.pbf --focus 36.993 127.087 "평택역 원도심" --out ../maps/pyeongtaek-city
```

`--height`는 세로 길이(없으면 `--size` 정사각형), `--focus`는 게임이 처음 비추는 곳(manifest `focus`)입니다.

| 모듈 | 하는 일 |
| --- | --- |
| `fetch.py` | Overpass API에서 bbox 안 도로(`highway`)·건물(`building`)·토지 피복(녹지·수면·주차장 등) 요소를 한 번에 받음. 원본 응답은 저장소의 `data-raw/`에 캐시 (커밋 안 함, `--refresh`로 다시 받기) |
| `pbf.py` | OSM PBF 추출본에서 bbox 안 같은 요소를 Overpass 응답 모양으로 꺼냄(pyosmium, 4번 훑기). 결과는 `data-raw/pbf-*.json`에 캐시. `find_boundary_bbox`로 행정 경계 bbox |
| `project.py` | 위경도 → origin 중심 횡메르카토르 미터 좌표 (x 동쪽, y 북쪽) |
| `roads.py` | `roads.geojson`: LineString, `osm_id`·`highway`·`name`·`lanes`·`oneway`. 구역 경계에서 자르고, `oneway=-1`은 진행 방향으로 뒤집음 |
| `buildings.py` | `buildings.geojson`: Polygon, `osm_id`·`osm_type`·`building`·`building:levels`·`height`. 무게중심이 구역 안인 건물만, 멀티폴리곤은 바깥 고리마다 하나 |
| `terrain.py` | Copernicus DEM GLO-30 타일을 AWS Open Data 버킷에서 받아 `data-raw/copernicus-dem-30m/`에 캐시, 같은 로컬 격자(30m, 행 0 = 북쪽)로 쌍선형 재표본화해 16비트 `terrain.png`와 manifest 고도 범위를 만듦 |
| `landcover.py` | 같은 OSM 응답에서 불투수(건물·도로 버퍼·주차장 등), 녹지·나무 수관, 수면 도형을 모아 셀마다 면적 비율을 계산해 8비트 RGB `landcover.png`(R 불투수, G 녹지, B 수면) 생성. 도로 폭 근거와 가정은 [research-log.md](../docs/design/research-log.md#road-width) |
| `package.py` | `manifest.json`, 두 GeoJSON, `terrain.png`, 출처·생성 정보를 담은 `README.md` 생성 (`--no-terrain`으로 지형 건너뛰기) |

`check`는 평택역·통복천 포함 여부, 통복천이 지나는 셀의 평균 고도(전체 평균과 비교)와 수면 비율을 출력합니다.
구글 지도 등 재배포가 허용되지 않는 데이터는 쓰지 않습니다 ([클린룸 규칙](../docs/legal/clean-room.md)).
