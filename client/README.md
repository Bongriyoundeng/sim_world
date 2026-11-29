# client/ — Godot 4 클라이언트

화면과 UI를 맡습니다. 무거운 계산은 코어가 하고, 클라이언트는 결과를 그리고 입력을 명령으로 바꿉니다.

- Godot 4.3 이상 + GDScript (이 PC에서는 4.7.2로 확인)
- 코어는 GDExtension(`addons/dongne_core/`, 클래스 `DongneWorld`)으로 불러옵니다. 라이브러리 빌드물은 커밋하지 않습니다.

## 실행

한 번에: `python tools/run_game.py` (아래 첫 세 줄을 대신 해 줌).

```sh
python tools/build_godot_addon.py                 # core/crates/godot 빌드 → addons/dongne_core/bin/
godot --path client --import --headless           # 처음 한 번 (리소스 가져오기)
godot --path client                               # 맵 보기 창
godot --headless --path client -- --quit-after-load   # 화면 없이 씬 로드 확인 → "MAP_VIEW_OK …"
godot --path client -- --capture map.png          # 화면 캡처 저장 후 종료
godot --path client -- --capture s.png --view street   # 가까운 시점 캡처 (overview·street·apartments·boulevard)
godot --path client -- --capture n.png --view street --time 21:30 --season winter   # 시각·계절 지정
godot --path client -- --map D:/other/map-package  # 다른 맵 패키지
godot --headless --path client -- --selftest     # 명령·차량 위치·보간 확인 → "SELFTEST_OK …"
godot --path client -- --uitest shots/           # 창을 띄워 키·마우스 입력(한글 상태 W·D, 휠, 끌기)과 도구 막대 확인 → "UITEST_OK"
godot --path client -- --demo frames/            # 출퇴근 장면을 돌리며 프레임 PNG 저장
godot --path client -- --season-capture s.png --layer heat   # 봄·여름 진행 후 지표 레이어(heat·flood·congestion)와 패널 캡처
godot --path client -- --play-capture p.png --start-hour 7.8 --play-seconds 8 --cam -150,100,450 [--layer satisfaction] [--demo-trees] [--demo-road] [--demo-policy preview|apply]   # 보통 게임처럼 재생한 뒤 실제 화면 캡처 (3단계 완료 기준)
godot --path client -- --savetest                  # 저장 → 장면 다시 열기 → 재생 → 상태 해시 비교 → "SAVETEST_OK"
godot --path client -- --load slot1 --quit-after-replay   # 저장 슬롯을 불러와 재생만 확인
godot --path client -- --empty                    # 주민 통행 없이 빈 동네로 시작 (1·2단계 방식)
```

## 플레이 (`scripts/sim_controller.gd`)

- **정보 막대**(3단계 #78): 화면 맨 위에 날짜(연·계절·일)·시각·속도, 인구, 일자리, 예산 잔액이 늘 보입니다. 도로를 놓으면 건설비(가정)만큼 잔액이 바로 줄고 변화가 3초 동안 색으로 표시됩니다. 계절 수지는 계절 진행 때 더해집니다. 근거: [research-log.md](../docs/design/research-log.md#cash)
- **시민 만족도**(3단계 #79): 주민이 사는 셀마다 통근·녹지·더위·침수·세금 점수의 가중 합(0~100). 정보 막대와 5대 지표에 동네 평균, `H` 레이어 "시민 만족도"에 셀 색(빨강 50점 이하 → 초록 80점 이상). 2초마다 다시 계산합니다. 근거·가정: [research-log.md](../docs/design/research-log.md#satisfaction)
- **탄소 배출**(3단계 #80, 정보용): 정보 막대에 오늘 배출(t/일, 교통 몫), 5대 지표에 계절 배출. 교통 = 차량·km × 배출계수, 건물 = 연면적 × 에너지 원단위 × 배출계수 (가정, [research-log.md](../docs/design/research-log.md#carbon))
- **정책 메뉴**(3단계 #82, `P` 또는 도구 막대 "정책"): 재산세율 −/+와 "세율 적용"(계절 세수 변화 미리 보기), 가로수·포켓 공원·투수 포장은 버튼을 누르고 지도에서 사각형을 끌면 바뀔 셀 수·비용·적용 후 예산을 먼저 보여 줍니다(코어 `preview`, 실제 적용과 같은 계산). "적용"하면 그 영역 위에 여름 한낮 셀 기온과 주민 만족도 변화가 6초 동안 뜹니다(#83 일부). `scripts/policy_panel.gd`
- **메뉴·저장**(3단계 #84, `scripts/save_menu.gd`): 시작하면 시작 메뉴(새 게임·이어하기·종료), 게임 중 `Esc`(하던 도구가 없을 때)로 일시정지 메뉴(계속·저장·불러오기·새 게임·종료). 저장하면 코어 상태 스냅샷(`slot1.sav`, bincode + deflate, 며칠 진행에 약 10 MB)과 화면 상태·행동 기록(`slot1.json`)을 씁니다. 불러오기는 스냅샷을 바로 복원해 0.3초 정도 걸리고(#94), 상태 해시가 저장 때와 같은지 확인합니다. 스냅샷이 없거나 `--force-replay`면 행동 기록을 재생합니다(느림). 폴더: `%APPDATA%/Godot/app_userdata/sim_world/saves/`.
- **시민 목소리**(3단계 #81, `scripts/voices.gd`): 정책·세율·도로 적용, 계절 진행(침수 차단·폭염 노출·통근 변화·만족도 가장 낮은 항목), 매일 19시 그날 교통에서 짧은 주민 메시지를 왼쪽에 최근 5개 보여 줍니다. 템플릿이고 숫자는 모두 시뮬레이션 값 그대로이며, 실제 인물이 아니라 "역 북쪽 주민"처럼 위치로만 부릅니다.
- **계절 목표**(3단계 #85, `scripts/goals.gd`): 오른쪽 위에 이번 계절 목표 두 개(시민 만족도 +2점 → 보상 5억, 여름엔 더위·그 밖엔 녹지 점수 +5 → 보상 3억)와 지금 값. 계절 진행 때 보고서 만족도로 판정하고, 달성하면 `grant` 명령으로 예산에 보상을 더합니다(저장 기록에 남음). 폭·금액은 가정.
- **건물 정보 창**(3단계 #86, `scripts/info_panel.gd`): '보기' 도구에서 건물을 끌지 않고 클릭하면 노란 윤곽선과 함께 용도·층수·연면적, 주민·일자리·하루 방문(추정), 그 블록 만족도와 항목별 점수, 무엇을 하면 오를지를 보여 줍니다. `Esc`나 "닫기"로 닫습니다.
- **정책 모양**(3단계 #83, `scripts/policy_visuals.gd`): 가로수를 심은 셀에는 늘어난 수관만큼 작은 나무가, 투수 포장 셀에는 청록 반투명 판이 생깁니다(포켓 공원은 공원 구역 색). 코어 토지 피복에서 읽어 불러오기 뒤에도 같습니다. 빗물 정책(투수 포장·포켓 공원)은 적용할 때 시나리오 집중호우의 그 영역 최대 수심 변화를 띄웁니다.
- **살아 있는 동네**(3단계 #77): 게임을 켜면 06:30부터 60배속으로 시작하고, 실제 건물(용도·연면적)에서 추정한 주민·종사자(평택역 원도심 약 2만 9천 명, 일자리 약 8,700개, 하루 차량 통행 약 4만 건 — 모두 가정값 기반 추정, [research-log.md](../docs/design/research-log.md#land-use))가 날마다 출퇴근·방문합니다. 자정을 넘기면 다음 날 통행을 자동으로 예약하고, 계절 진행도 이 통행을 씁니다. `--start-hour 8`로 시작 시각을 바꿉니다.

| 키·마우스 | 동작 |
| --- | --- |
| `1` | 보기 |
| `2` + 클릭 두 번 | 도로 그리기 (양방향 2차로 residential, 끝점은 5 m 안의 노드에 붙음) |
| `3` + 클릭 | 가장 가까운 도로(20 m 안) 삭제 |
| `4`~`7` + 끌기 | 구역 칠하기: 주거·상업·업무·공원 |
| `8` + 끌기 | 구역 지우기 |
| `C` | 지금 구역으로 출퇴근 통행 만들기 |
| `T` | 무작위 차량 200대 (2분 안에 출발) |
| `Space`, `+`/`-` | 멈춤·재생, 속도 (실시간 1초당 시뮬레이션 1~300초) |
| `W A S D`·방향키, 가운데 끌기, 보기 도구에서 왼쪽 끌기 | 카메라 이동 (키는 물리 키 위치로 읽어 한글 입력 상태에서도 동작) |
| 휠 | 마우스가 가리키는 곳 쪽으로 확대·축소 |
| 오른쪽 끌기, `Q`/`E` | 회전 |
| `F1` | 조작 도움말 열기·닫기 |
| `L` | 조명: 시뮬레이션 시각 따라가기 ↔ 시작 시각(09:00) 고정 |
| `K` | 계절 바꾸기 (봄·여름·가을·겨울: 해 길과 지형 색) |
| `H` | 지표 레이어: 없음 → 교통 혼잡 → 셀 기온 → 침수 수심 |
| `N`, 패널의 "계절 진행" | 한 계절 진행(대표 평일 + 기후 사건일) → 5대 지표·보좌관 브리핑 갱신 |

- **화면 아래 도구 막대**(`scripts/toolbar.gd`): 보기·도로·삭제·구역 4종·지우기, 재생/멈춤·속도, 출퇴근, 레이어, 계절 진행, 도움말 버튼. 키보드 없이 마우스로 모두 할 수 있습니다.
- 조명은 처음에 낮(09:00)으로 고정되어 있고, `L`로 시뮬레이션 시각을 따라가게 바꿉니다.
- 도구는 모두 코어 명령(`schema/commands`)으로 바뀌어 다음 틱 경계에 적용되고, 결과(적용·거부)가 화면 위쪽에 나옵니다. 멈춰 있어도 바로 적용됩니다.
- **차량 보간**: 코어를 0.5초(5틱)씩 진행하고, 그 사이 프레임은 앞뒤 위치를 선형 보간합니다(진행 방향은 각도 보간). 차량 위치는 코어의 `lane_positions`가 차선 안 진행률과 대기열 순번(앞차 뒤 7.5 m)으로 계산합니다. 차량은 잘 보이게 실제보다 조금 크게(6 × 3 m) 그립니다.
- 구역은 반투명 색 사각형으로 표시합니다 (주거 초록, 상업 파랑, 업무 주황, 공원 진초록).

## 계절 결정 화면 (`scripts/season_panel.gd`, 2단계 #43)

- 오른쪽 패널: 5대 지표(이동 시간, 재정, 시민 만족도(아직 없음), 기후 안전, 탄소(2단계 이후))와 보좌관 브리핑. 브리핑 문장은 계절 보고서 값만 쓰며, 근거 검사를 거친 브리핑 형식은 [schema/briefings](../schema/briefings/README.md)(`ai/src/dongne_ai/briefing.py`)입니다.
- 기후 시나리오는 `schema/climate/examples/synthetic.json`(값을 임의로 정한 시나리오)을 읽습니다.
- 레이어: 교통 혼잡(엣지별 차량 ÷ 차선 용량, 1초마다 갱신), 셀 기온(이번 계절 폭염 사건일 최고기온 기준 −1.5 ~ +1 °C), 침수 수심(이번 계절 집중호우의 셀 최대 수심, 30 cm = 통행 불가). 코어의 `heat_cells`·`flood_depths`·`edge_load`를 그립니다.

![계절 결정 화면 — 셀 기온 레이어](../docs/images/season-panel-heat.png)

## 맵 보기 (`scenes/map_view.tscn`, `scripts/map_view.gd`)

| 레이어 | 데이터 | 표시 |
| --- | --- | --- |
| 지형 | `terrain.png` + manifest 고도 범위 | 셀 중심을 꼭짓점으로 하는 격자 메시, 높이에 따라 색 |
| 도로 | 코어 도로 그래프 (`road_points`, 차선 수, 유형) | 차선 수 × 3 m 폭의 띠, 지형 위 0.6 m, 유형별 색 |
| 건물 | 코어가 읽은 `buildings.geojson` | 바닥 다각형을 표시 높이만큼 올린 벽 + 지붕. 용도별 색, 셰이더로 그린 창문·1층 상점·간판, 평지붕 난간, 작은 사각형 건물의 박공·모임지붕, 아파트 옥탑·측벽 동 번호, 도로 쪽 차양·돌출 간판, 옥상 물탱크·옥탑방·실외기 (`scripts/buildings.gd`, `shaders/building.gdshader`) |
| 가로수·가로등 | 코어 도로 그래프 (유형, 차선 수) | 도로 등급별 간격으로 도로 양옆에 배치 (교차로·건물·다른 차도 피함), 멀티메시. 계절별 나뭇잎 색, 밤 가로등 불빛 (`scripts/streetscape.gd`, [근거](../docs/design/research-log.md#streetscape)) |

- 좌표: 맵 패키지 로컬 미터 (x 동쪽, y 북쪽) → Godot `(x, 높이, -y)`.
- 건물 용도는 OSM 값(대부분 `yes`)과 바닥 면적으로 나눈 **표시용 가정**입니다 ([research-log.md](../docs/design/research-log.md#building-look)). 창문은 텍스처 파일 없이 셰이더로 그립니다.
- 조명 (`scripts/sky_light.gd`): 맵 위도·경도와 날짜·시각으로 해 위치를 계산합니다 (그림자 4단 분할, 3 km까지). 하늘·노을·밤(창 불빛, 간판 발광, 달빛)이 시각을 따르고, 게임 중에는 시뮬레이션 시각을 따릅니다. `L` 조명 시각 고정/연동, `K` 계절 바꾸기. 근거: [research-log.md](../docs/design/research-log.md#sky-light)
- 건물 높이는 OSM에 층수가 거의 없어 유형별 **가정** 높이를 씁니다 ([research-log.md](../docs/design/research-log.md#building-height)).
- Godot는 16비트 PNG를 8비트로 읽어서 지형 높이는 약 (최고−최저)/255 m 단위입니다 (평택역 맵 0.17 m). 표시에는 충분하고, 시뮬레이션은 코어가 원본을 씁니다.

![평택역 맵 보기](../docs/images/pyeongtaek-station-map-view.png)

캡처: 지도 데이터 © OpenStreetMap contributors (ODbL), 지형 © Copernicus DEM — [ATTRIBUTION.md](../ATTRIBUTION.md)
