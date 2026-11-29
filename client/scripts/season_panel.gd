extends Node
## 2단계 지표 레이어와 계절 결정 화면 (#43).
##
##   H        지표 레이어 바꾸기: 없음 → 교통 혼잡 → 셀 기온 → 침수 수심
##   N        계절 진행 (대표 평일 + 기후 사건일, ADR 0007) → 5대 지표·보좌관 브리핑 갱신
##   오른쪽 패널의 "계절 진행" 버튼도 같음
##
## 기후 시나리오는 schema/climate/examples/synthetic.json(값을 임의로 정한 시나리오)을 읽는다.
## 셀 기온 레이어는 이번 계절 폭염 사건일의 최고기온(없으면 33 °C), 침수 레이어는 이번 계절
## 집중호우 사건(없으면 시나리오의 첫 강우 사건)으로 계산한다.
## 브리핑 문장은 계절 보고서의 값만 쓴다. 근거 검사(verify)를 거친 보좌관 브리핑은 ai/ 쪽
## (ai/src/dongne_ai/briefing.py, schema/briefings)이고, 여기서는 같은 항목을 화면용으로 줄여 보인다.

enum Layer { NONE, CONGESTION, HEAT, FLOOD, SATISFACTION }
const LAYER_LABELS := ["지표 레이어 없음", "교통 혼잡", "셀 기온", "침수 수심", "시민 만족도"]
const FACTOR_LABELS := {"commute": "통근", "green": "녹지", "heat": "더위", "flood": "침수", "tax": "세금"}
const SAT_REFRESH_S := 2.0
const SEASONS := ["봄", "여름", "가을", "겨울"]
const SCENARIO := "res://../schema/climate/examples/synthetic.json"
const LIFT_M := 1.2

var ctrl: Node          # sim_controller
var view: Node3D
var world: RefCounted
var scenario := {}
var layer := Layer.NONE
var layer_node: MeshInstance3D
var congestion_t := 0.0
var reports: Array = []       # 지금까지의 계절 보고서
var panel_label: RichTextLabel
var season_button: Button
var sat := {}                 # 지금 시민 만족도 (3단계 #79): mean·factors·cells
var carbon := {}              # 오늘 탄소 배출 추정 (3단계 #80): traffic_t·building_t·total_t·vehicle_km
var sat_t := 0.0


func setup(controller: Node) -> void:
	ctrl = controller
	view = controller.view
	world = controller.world
	var path := ProjectSettings.globalize_path(SCENARIO).simplify_path()
	var text := FileAccess.get_file_as_string(path)
	var parsed = JSON.parse_string(text)
	if parsed is Dictionary and world.set_climate_json(text):
		scenario = parsed
	else:
		push_warning("기후 시나리오를 읽지 못함: %s %s" % [path, world.last_error()])
	_make_panel()
	_refresh_panel()


func _process(delta: float) -> void:
	sat_t += delta
	if sat_t > SAT_REFRESH_S:
		sat_t = 0.0
		refresh_satisfaction()
	if layer == Layer.CONGESTION:
		congestion_t += delta
		if congestion_t > 1.0:
			congestion_t = 0.0
			_build_layer()


func key(k: Key) -> bool:
	match k:
		KEY_H:
			set_layer((layer + 1) % LAYER_LABELS.size())
			return true
		KEY_N:
			run_season()
			return true
	return false


func set_layer(l: int) -> void:
	layer = l
	_build_layer()
	ctrl.message = "레이어: " + LAYER_LABELS[layer]
	if panel_label:
		_refresh_panel()


# ── 계절 진행 ─────────────────────────────────────────

func run_season() -> Dictionary:
	if ctrl.save_menu:
		ctrl.save_menu.log_action({"a": "season"})
	var r = JSON.parse_string(world.run_season(2026))
	if not r is Dictionary:
		ctrl.message = "계절 진행 실패"
		return {}
	reports.append(r)
	if ctrl.voices:
		ctrl.voices.season(r, reports[-2] if reports.size() > 1 else null)
	if ctrl.goals:
		ctrl.goals.evaluate(r)
	ctrl.after_jump()
	refresh_satisfaction()
	if layer != Layer.NONE:
		_build_layer()
	_refresh_panel()
	ctrl.message = "%s 진행: 통행 %d건" % [_season_name(r), int(r["total_trips"])]
	return r


func _season_name(r: Dictionary) -> String:
	var c = r.get("climate")
	if c is Dictionary:
		return "%d년 %s" % [int(c["year"]), SEASONS[int(c["season_of_year"])]]
	return "%d번째 계절" % (int(r["season"]) + 1)


## 레이어에 쓸 최고기온·강우: 마지막 계절의 사건, 없으면 기본값·시나리오 첫 강우 사건.
func _event_tmax() -> float:
	if not reports.is_empty():
		var c = reports[-1].get("climate")
		if c is Dictionary and not c["heat_events"].is_empty():
			return float(c["heat_events"][0]["heat"]["tmax_c"])
	return 33.0


func _event_rain() -> PackedFloat32Array:
	var out := PackedFloat32Array()
	var name := ""
	if not reports.is_empty():
		var c = reports[-1].get("climate")
		if c is Dictionary and not c["flood_events"].is_empty():
			name = c["flood_events"][0]["name"]
	for e in scenario.get("events", []):
		if not e["rain_mm_per_h"].is_empty() and (name == "" or e["name"] == name):
			for v in e["rain_mm_per_h"]:
				out.append(float(v))
			return out
	out.resize(24)
	return out


## 지금 만족도를 다시 계산한다 (#79). 통근은 오늘 도착한 통행(아직 없으면 어제), 침수는 직전 계절에
## 강우 사건이 있었을 때만 그 사건 수심을 쓴다.
func refresh_satisfaction() -> void:
	var rain := PackedFloat32Array()
	if not reports.is_empty():
		var c = reports[-1].get("climate")
		if c is Dictionary and not c["flood_events"].is_empty():
			rain = _event_rain()
	var d: int = world.day()
	var r = JSON.parse_string(world.satisfaction(d, rain))
	if r is Dictionary and int(r["trips_used"]) == 0 and d > 0:
		r = JSON.parse_string(world.satisfaction(d - 1, rain))
	if r is Dictionary:
		sat = r
		if layer == Layer.SATISFACTION:
			_build_layer()
	var cb = JSON.parse_string(world.carbon_json(d))
	if cb is Dictionary and float(cb["vehicle_km"]) == 0.0 and not reports.is_empty():
		# 계절 진행 직후(오늘 아직 통행 없음)는 직전 계절 대표일 값
		var rc: Dictionary = reports[-1].get("carbon", {})
		var days := float(reports[-1]["days"])
		if not rc.is_empty():
			cb = {}
			for k in rc:
				cb[k] = float(rc[k]) / days
	if cb is Dictionary:
		carbon = cb
	if ctrl.goals and not ctrl.goals.goals.is_empty():
		ctrl.goals.render()
	if ctrl.info_panel and ctrl.info_panel.selected >= 0:
		ctrl.info_panel.refresh()


## 만족도 0~100: 50 이하 빨강 → 65 노랑 → 80 이상 초록.
static func _sat_color(v: float) -> Color:
	if v < 0.0:
		return Color(0, 0, 0, 0)
	if v < 65.0:
		return Color(0.9, 0.1, 0.1, 0.8).lerp(Color(1.0, 0.85, 0.1, 0.75), clampf((v - 50.0) / 15.0, 0, 1))
	return Color(1.0, 0.85, 0.1, 0.75).lerp(Color(0.1, 0.75, 0.25, 0.8), clampf((v - 65.0) / 15.0, 0, 1))


## 만족도 레이어 높이 (m): 낮은 건물 지붕 위에 띄워 주거 셀 색이 건물에 가리지 않게
const SAT_LIFT_M := 14.0


## "통근 97 · 녹지 15 · …" (낮은 항목부터)
func factor_text(factors: Dictionary) -> String:
	var keys := factors.keys()
	keys.sort_custom(func(a, b): return float(factors[a]) < float(factors[b]))
	return " · ".join(keys.map(func(k): return "%s %d" % [FACTOR_LABELS.get(k, k), int(round(float(factors[k])))]))


# ── 레이어 ───────────────────────────────────────────

func _build_layer() -> void:
	if layer_node:
		layer_node.queue_free()
		layer_node = null
	match layer:
		Layer.CONGESTION: layer_node = _congestion_mesh()
		Layer.HEAT:
			var tmax := _event_tmax()
			layer_node = _cell_mesh(world.heat_cells(tmax), func(t): return _heat_color(t - tmax))
		Layer.FLOOD: layer_node = _cell_mesh(world.flood_depths(_event_rain()), _flood_color)
		Layer.SATISFACTION:
			if sat.is_empty():
				refresh_satisfaction()
			layer_node = _cell_mesh(PackedFloat32Array(sat.get("cells", [])), _sat_color, SAT_LIFT_M)
	if layer_node:
		layer_node.name = "IndicatorLayer"
		view.add_child(layer_node)


## 셀 기온 − 그날 최고기온: −1.5 °C 이하 파랑(녹지·수변) → 0 노랑 → +1 °C 빨강(포장).
static func _heat_color(dt: float) -> Color:
	# 그날 최고기온과 거의 같은 셀(논밭·빈 땅)은 그리지 않는다 — 시 전체 맵에서 화면을 덮지 않게
	if absf(dt) < 0.05:
		return Color(0, 0, 0, 0)
	if dt < 0.0:
		return Color(0.2, 0.45, 1.0, 0.6).lerp(Color(1.0, 0.9, 0.2, 0.5), clampf((dt + 1.5) / 1.5, 0, 1))
	return Color(1.0, 0.9, 0.2, 0.5).lerp(Color(0.9, 0.1, 0.05, 0.7), clampf(dt, 0, 1))


## 침수 수심: 2 cm 미만 투명, 30 cm(통행 불가 기준)에서 진한 파랑.
static func _flood_color(d: float) -> Color:
	if d < 0.02:
		return Color(0, 0, 0, 0)
	return Color(0.45, 0.75, 1.0, 0.35).lerp(Color(0.0, 0.15, 0.7, 0.85), clampf(d / 0.3, 0, 1))


func _cell_mesh(values: PackedFloat32Array, color: Callable, lift := LIFT_M) -> MeshInstance3D:
	var size: Vector2i = world.grid_size()
	if values.size() != size.x * size.y:
		return null
	var st := SurfaceTool.new()
	st.begin(Mesh.PRIMITIVE_TRIANGLES)
	var half: float = view.res_m / 2
	for r in size.x:
		for c in size.y:
			var col: Color = color.call(values[r * size.y + c])
			if col.a <= 0.0:
				continue
			var p: Vector2 = view._cell_center(r, c)
			var h: float = view.height_at(p) + lift
			st.set_color(col)
			var q := [
				Vector3(p.x - half, h, -(p.y + half)), Vector3(p.x + half, h, -(p.y + half)),
				Vector3(p.x + half, h, -(p.y - half)), Vector3(p.x - half, h, -(p.y - half)),
			]
			for k in [0, 1, 2, 0, 2, 3]:
				st.add_vertex(q[k])
	return _mesh_node(st)


## 도로 혼잡: 엣지별 차량 수 ÷ 차선 용량 (초록 → 빨강), 도로 위에 띠로.
func _congestion_mesh() -> MeshInstance3D:
	var load: PackedFloat32Array = world.edge_load()
	var st := SurfaceTool.new()
	st.begin(Mesh.PRIMITIVE_TRIANGLES)
	var any := false
	for e in load.size():
		if world.road_removed(e) or load[e] <= 0.0:
			continue
		any = true
		var col := Color(0.2, 0.85, 0.3, 0.8).lerp(Color(0.95, 0.1, 0.05, 0.9), clampf(load[e] * 2.0, 0, 1))
		var pts: PackedVector2Array = world.road_points(e)
		for i in pts.size() - 1:
			var a := pts[i]
			var b := pts[i + 1]
			var n := (b - a).orthogonal().normalized() * 4.0
			var ha: float = view.height_at(a) + LIFT_M
			var hb: float = view.height_at(b) + LIFT_M
			st.set_color(col)
			var q := [
				Vector3(a.x + n.x, ha, -(a.y + n.y)), Vector3(b.x + n.x, hb, -(b.y + n.y)),
				Vector3(b.x - n.x, hb, -(b.y - n.y)), Vector3(a.x - n.x, ha, -(a.y - n.y)),
			]
			for k in [0, 1, 2, 0, 2, 3]:
				st.add_vertex(q[k])
	if not any:
		return null
	return _mesh_node(st)


func _mesh_node(st: SurfaceTool) -> MeshInstance3D:
	var node := MeshInstance3D.new()
	node.mesh = st.commit()
	var mat := StandardMaterial3D.new()
	mat.vertex_color_use_as_albedo = true
	mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	node.material_override = mat
	return node


# ── 5대 지표·브리핑 패널 ───────────────────────────────

func _make_panel() -> void:
	var layer_c := CanvasLayer.new()
	view.add_child(layer_c)
	var panel := PanelContainer.new()
	panel.anchor_left = 1.0
	panel.anchor_right = 1.0
	panel.offset_left = -440
	panel.offset_right = -12
	panel.offset_top = 178
	layer_c.add_child(panel)
	var box := VBoxContainer.new()
	panel.add_child(box)
	panel_label = RichTextLabel.new()
	panel_label.bbcode_enabled = true
	panel_label.fit_content = true
	panel_label.custom_minimum_size = Vector2(416, 0)
	panel_label.add_theme_font_size_override("normal_font_size", 15)
	panel_label.add_theme_font_size_override("bold_font_size", 16)
	box.add_child(panel_label)
	season_button = Button.new()
	season_button.text = "계절 진행 (N)"
	season_button.focus_mode = Control.FOCUS_NONE
	season_button.pressed.connect(run_season)
	box.add_child(season_button)


func panel_text() -> String:
	return panel_label.text if panel_label else ""


func _refresh_panel() -> void:
	var t := "[b]5대 지표[/b]"
	if reports.is_empty():
		t += "\n아직 진행한 계절이 없습니다. 정책을 정하고 '계절 진행'을 누르세요."
		t += "\n[color=#aaaaaa]H 레이어: %s[/color]" % _layer_legend()
		panel_label.text = t
		return
	var r: Dictionary = reports[-1]
	var prev = reports[-2] if reports.size() > 1 else null
	var b: Dictionary = r["budget"]
	t += " — %s" % _season_name(r)
	t += "\n이동 시간  평균 통근 %.1f초%s" % [r["mean_commute_s"], _delta(r, prev, "mean_commute_s", "초")]
	t += "\n재정  수지 %+.1f억 원 · 부채 %.1f억 원" % [b["balance"] / 1e8, b["debt_after"] / 1e8]
	var s: Dictionary = r.get("satisfaction", {})
	if not s.is_empty():
		var sd := ""
		if prev != null and prev.has("satisfaction"):
			var dd: float = float(s["mean"]) - float(prev["satisfaction"]["mean"])
			sd = " (직전과 같음)" if absf(dd) < 0.05 else " (%+.1f)" % dd
		t += "\n시민 만족도  %.1f점%s\n    [color=#bbbbbb]%s[/color]" % [s["mean"], sd, factor_text(s["factors"])]
	else:
		t += "\n시민 만족도  [color=#aaaaaa]아직 계산하지 않음[/color]"
	t += "\n기후 안전  " + _climate_line(r)
	var cb: Dictionary = r.get("carbon", {})
	if not cb.is_empty():
		var cd := ""
		if prev != null and prev.has("carbon"):
			var dt: float = float(cb["traffic_t"]) - float(prev["carbon"]["traffic_t"])
			cd = " (교통 직전과 같음)" if absf(dt) < 0.5 else " (교통 %+.0f t)" % dt
		t += "\n탄소 배출  계절 %s t · 교통 %s t%s" % [
			ctrl.thousands(int(round(float(cb["total_t"])))), ctrl.thousands(int(round(float(cb["traffic_t"])))), cd]
	else:
		t += "\n탄소 배출  [color=#aaaaaa]아직 계산하지 않음[/color]"
	t += "\n\n[b]보좌관 브리핑[/b]"
	for line in briefing_lines(r, prev):
		t += "\n· " + line
	t += "\n[color=#aaaaaa]H 레이어: %s[/color]" % _layer_legend()
	panel_label.text = t


func _layer_legend() -> String:
	match layer:
		Layer.CONGESTION: return "교통 혼잡 (초록 빈 도로 → 빨강 차선 용량의 절반 이상)"
		Layer.HEAT: return "셀 기온, 그날 최고 %.1f°C 기준 (파랑 −1.5°C → 빨강 +1°C)" % _event_tmax()
		Layer.FLOOD: return "침수 수심 (연파랑 2 cm → 진파랑 30 cm 통행 불가)"
		Layer.SATISFACTION: return "시민 만족도, 주민이 사는 셀 (빨강 50점 이하 → 노랑 65 → 초록 80점 이상)"
	return LAYER_LABELS[layer]


func _delta(r: Dictionary, prev, key: String, unit: String) -> String:
	if prev == null:
		return ""
	var d: float = float(r[key]) - float(prev[key])
	if absf(d) < 0.05:
		return " (직전과 같음)"
	return " (%+.1f%s)" % [d, unit]


func _climate_line(r: Dictionary) -> String:
	var c = r.get("climate")
	if not c is Dictionary:
		return "[color=#aaaaaa]기후 시나리오 없음[/color]"
	var parts := []
	for ev in c["heat_events"]:
		parts.append("폭염 노출 %d명" % int(ev["heat"]["exposed_residents"]))
	for ev in c["flood_events"]:
		parts.append("침수 %.2f m · 도로 %d개 차단" % [ev["flood"]["max_depth_m"], int(ev["flood"]["closed_edges"])])
	return "사건 없음" if parts.is_empty() else "\n    ".join(parts)


## 화면용 브리핑 문장. 보고서의 값만 쓴다 (ai/src/dongne_ai/briefing.py의 템플릿과 같은 항목).
func briefing_lines(r: Dictionary, prev) -> Array:
	var out := []
	var b: Dictionary = r["budget"]
	var line := "평균 통근 시간은 %.1f초입니다." % r["mean_commute_s"]
	if prev != null:
		var d: float = float(r["mean_commute_s"]) - float(prev["mean_commute_s"])
		if absf(d) >= 0.05:
			line = "평균 통근 시간은 %.1f초로 직전 계절보다 %.1f초 %s습니다." % [r["mean_commute_s"], absf(d), "늘었" if d > 0 else "줄었"]
	out.append(line)
	var s := "재산세 %.1f억 원, 도로 유지비 %.1f억 원" % [b["property_tax"] / 1e8, b["road_upkeep"] / 1e8]
	if float(b["policy_cost"]) > 0.0:
		s += ", 정책 비용 %.1f억 원" % (b["policy_cost"] / 1e8)
	out.append(s + "으로 수지는 %.1f억 원입니다." % (b["balance"] / 1e8))
	var sat_r: Dictionary = r.get("satisfaction", {})
	if not sat_r.is_empty():
		var f: Dictionary = sat_r["factors"]
		var low = f.keys().reduce(func(a, k): return k if float(f[k]) < float(f[a]) else a)
		out.append("시민 만족도는 %.1f점이고, 가장 낮은 항목은 %s(%d점)입니다. 만족도 레이어(H)에서 빨간 곳을 보세요." % [
			sat_r["mean"], FACTOR_LABELS.get(low, low), int(round(float(f[low])))])
	var c = r.get("climate")
	if c is Dictionary:
		for ev in c["heat_events"]:
			var h: Dictionary = ev["heat"]
			out.append("'%s'(최고 %.1f°C)에 가장 더운 셀은 %.1f°C, 33°C 이상 셀의 주민 %d명. 셀 기온 레이어(H)에 빨갛게 보입니다." % [
				ev["name"], h["tmax_c"], h["max_c"], int(h["exposed_residents"])])
		for ev in c["flood_events"]:
			var f: Dictionary = ev["flood"]
			out.append("'%s'(비 %.0fmm)에 최대 %.2f m 잠겼고 도로 %d개(엣지 %s)가 막혔습니다. 그날 평균 통행 %.1f초." % [
				ev["name"], f["rain_total_mm"], f["max_depth_m"], int(f["closed_edges"]),
				", ".join(f.get("closed_edge_ids", []).map(func(x): return str(int(x)))), ev["day"]["mean_travel_s"]])
	return out


# ── 자체 확인·캡처 ────────────────────────────────────

## 셀프테스트: 레이어 세 개가 만들어지고, 두 계절(봄·여름)을 진행하면 기후 지표와 브리핑이 나오는지.
func selftest(fails: Array) -> void:
	set_layer(Layer.HEAT)
	if layer_node == null:
		fails.append("셀 기온 레이어")
	set_layer(Layer.FLOOD)
	if layer_node == null:
		fails.append("침수 레이어")
	world.add_random_trips(30, 3, 10.0)
	ctrl._advance()
	ctrl._advance()
	set_layer(Layer.CONGESTION)
	if layer_node == null:
		fails.append("혼잡 레이어")
	set_layer(Layer.NONE)
	if scenario.is_empty():
		fails.append("기후 시나리오 읽기")
	var spring := run_season()
	var summer := run_season()
	if summer.is_empty() or not summer.get("climate") is Dictionary:
		fails.append("계절 진행")
	elif summer["climate"]["heat_events"].is_empty() or summer["climate"]["flood_events"].is_empty():
		fails.append("여름 기후 사건")
	if spring.is_empty() or "보좌관 브리핑" not in panel_text() or "°C" not in panel_text():
		fails.append("지표 패널·브리핑")
	if "만족도" not in panel_text() or not summer.has("satisfaction"):
		fails.append("만족도 지표")
	if "탄소 배출  계절" not in panel_text() or carbon.is_empty():
		fails.append("탄소 지표")
	set_layer(Layer.SATISFACTION)
	if layer_node == null or sat.is_empty():
		fails.append("만족도 레이어")
	set_layer(Layer.NONE)
