extends CanvasLayer
## 건물 정보 창 (3단계 #86).
##
## '보기' 도구에서 건물을 클릭(끌지 않고)하면 그 건물의 용도·층수·연면적, 주민·일자리·하루 방문,
## 그 블록(30 m 셀)의 시민 만족도와 항목별 점수(낮은 것부터), 무엇을 하면 오를지를 보여 준다.
## 값은 모두 코어 `building_info`에서 온다 (주민·일자리 수는 건물 용도·연면적 기반 추정, 가정).

const USE_LABELS := {
	"residential": "주거", "commercial": "상업", "office": "업무", "public": "공공",
	"industrial": "공업", "mixed": "주거·근린 혼합(용도 불명)", "inactive": "비거주(창고·차고 등)",
}
const HINTS := {
	"green": "가로수나 포켓 공원으로 150 m 안 녹지를 늘리면 오릅니다.",
	"heat": "가로수(그늘)나 포켓 공원으로 여름 한낮 기온을 낮추면 오릅니다.",
	"commute": "가까운 길이 막히면 내려갑니다. 도로를 잇거나 막힌 곳을 풀어 보세요.",
	"flood": "투수 포장이나 포켓 공원으로 빗물이 덜 고이게 하면 오릅니다.",
	"tax": "재산세율을 기준(0.20%) 가까이 낮추면 오릅니다.",
}

var ctrl: Node
var world: RefCounted
var panel: PanelContainer
var text: RichTextLabel
var outline: MeshInstance3D
var selected := -1


func setup(controller: Node) -> void:
	ctrl = controller
	world = controller.world
	panel = PanelContainer.new()
	panel.anchor_top = 1.0
	panel.anchor_bottom = 1.0
	panel.offset_left = 480
	panel.offset_right = 900
	panel.offset_top = -60
	panel.offset_bottom = -60
	panel.grow_vertical = Control.GROW_DIRECTION_BEGIN
	add_child(panel)
	var box := VBoxContainer.new()
	panel.add_child(box)
	text = RichTextLabel.new()
	text.bbcode_enabled = true
	text.fit_content = true
	text.custom_minimum_size = Vector2(400, 0)
	text.add_theme_font_size_override("normal_font_size", 15)
	text.add_theme_font_size_override("bold_font_size", 16)
	box.add_child(text)
	var close := Button.new()
	close.text = "닫기"
	close.focus_mode = Control.FOCUS_NONE
	close.pressed.connect(clear)
	box.add_child(close)
	panel.visible = false

	outline = MeshInstance3D.new()
	outline.name = "SelectedBuilding"
	var mat := StandardMaterial3D.new()
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mat.albedo_color = Color(1.0, 0.9, 0.1)
	mat.no_depth_test = true
	outline.material_override = mat
	ctrl.view.add_child(outline)


func clear() -> void:
	selected = -1
	panel.visible = false
	outline.mesh = null


## 지도 좌표에서 건물을 골라 정보를 보인다. 건물이 없으면 false.
func select_at(p: Vector2) -> bool:
	var i: int = world.building_at(p, 8.0)
	if i < 0:
		clear()
		return false
	select(i)
	return true


func select(i: int) -> void:
	selected = i
	refresh()
	_draw_outline(i)
	panel.visible = true


## 지금 날짜·직전 강우 사건으로 다시 계산 (만족도 갱신 주기에 맞춰 부른다).
func refresh() -> void:
	if selected < 0:
		return
	var rain := PackedFloat32Array()
	var reps: Array = ctrl.season_panel.reports
	if not reps.is_empty():
		var c = reps[-1].get("climate")
		if c is Dictionary and not c["flood_events"].is_empty():
			rain = ctrl.season_panel._event_rain()
	var d: int = world.day()
	var j = JSON.parse_string(world.building_info(selected, d, rain))
	if j is Dictionary and j.has("satisfaction") and float(j["satisfaction"]["commute_s"]) == 0.0 and d > 0:
		j = JSON.parse_string(world.building_info(selected, d - 1, rain))
	if not j is Dictionary:
		clear()
		return
	text.text = describe(j)


func describe(j: Dictionary) -> String:
	var use_label: String = USE_LABELS.get(j.get("use", ""), str(j.get("use", "")))
	var t := "[b]건물 %d[/b]  %s · OSM %s\n" % [int(j["index"]), use_label, j["kind"]]
	t += "약 %.0f층 · 높이 %.0f m · 연면적 %s㎡\n" % [float(j["floors"]), float(j["height_m"]), ctrl.thousands(int(round(float(j["floor_area_m2"]))))]
	t += "주민 [b]%d명[/b] · 일자리 %d개 · 하루 방문 %d건 [color=#aaaaaa](용도·연면적 기반 추정)[/color]" % [
		int(round(float(j["residents"]))), int(round(float(j["workers"]))), int(round(float(j["visit_trips"])))]
	var s = j.get("satisfaction")
	if s is Dictionary:
		var score := float(s["score"])
		var col := "#7dff8a" if score >= 70.0 else ("#ffd35a" if score >= 50.0 else "#ff7a6a")
		t += "\n이 블록 시민 만족도 [color=%s][b]%.0f점[/b][/color] (동네 평균 %.0f)" % [col, score, float(s["city_mean"])]
		var f: Dictionary = s["factors"]
		t += "\n  " + ctrl.season_panel.factor_text(f)
		t += "\n  통근: 이 근처에서 출발한 통행 평균 %.1f분" % (float(s["commute_s"]) / 60.0)
		var low = f.keys().reduce(func(a, k): return k if float(f[k]) < float(f[a]) else a)
		t += "\n[color=#bbd4ff]→ %s[/color]" % HINTS.get(low, "")
	elif float(j["residents"]) <= 0.0:
		t += "\n[color=#aaaaaa]주민이 살지 않는 건물이라 만족도가 없습니다.[/color]"
	return t


## 고른 건물 바닥 둘레를 지붕 높이와 땅에 노란 선으로 그리고, 네 모서리를 세로선으로 잇는다.
func _draw_outline(i: int) -> void:
	var fp: PackedVector2Array = world.building_footprint(i)
	if fp.size() < 3:
		outline.mesh = null
		return
	var h: float = world.building_height(i)
	var base: float = ctrl.view.height_at(fp[0])
	var im := ImmediateMesh.new()
	im.surface_begin(Mesh.PRIMITIVE_LINES)
	for k in fp.size():
		var a := fp[k]
		var b := fp[(k + 1) % fp.size()]
		for y in [base + 0.3, base + h + 0.5]:
			im.surface_add_vertex(Vector3(a.x, y, -a.y))
			im.surface_add_vertex(Vector3(b.x, y, -b.y))
		im.surface_add_vertex(Vector3(a.x, base + 0.3, -a.y))
		im.surface_add_vertex(Vector3(a.x, base + h + 0.5, -a.y))
	im.surface_end()
	outline.mesh = im
