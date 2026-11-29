extends CanvasLayer
## 정책 메뉴 (3단계 #82)와 정책 즉시 반응 (#83 일부).
##
## 도구 막대의 "정책" 버튼(또는 P)으로 연다.
##   - 재산세율: −/+로 고르고 "세율 적용". 계절 세수 변화를 미리 보여 준다.
##   - 가로수·포켓 공원·투수 포장: 버튼을 누른 뒤 지도에서 사각형을 끌면, 바뀔 셀 수·비용·적용 후 예산을
##     미리 보여 주고(코어 `preview`, 실제 적용과 같은 계산) "적용"을 누르면 명령을 넣는다.
##   - 적용하면 그 영역 위에 셀 기온·만족도 변화를 띄우고(6초) 정보 막대가 바로 갱신된다.

const KINDS := {
	"plant_trees": {"label": "가로수", "hint": "도로가 지나는 셀 수관 +30%: 그늘로 기온↓, 녹지↑", "color": Color(0.2, 0.8, 0.3, 0.5)},
	"pocket_park": {"label": "포켓 공원", "hint": "도로·하천 없는 셀을 공원으로: 녹지·빗물↑, 땅값만큼 비쌈", "color": Color(0.1, 0.6, 0.2, 0.5)},
	"permeable_paving": {"label": "투수 포장", "hint": "도로 포장 절반을 빗물이 스미는 포장으로: 침수↓", "color": Color(0.3, 0.6, 1.0, 0.5)},
}
const TAX_STEP := 0.0005
const TAX_MIN := 0.0005
const TAX_MAX := 0.005
const FLOAT_SECONDS := 6.0
const RECT_LIFT_M := 20.0   # 고른 사각형을 낮은 건물 위에 띄워 보이게

var ctrl: Node
var world: RefCounted
var panel: PanelContainer
var info: RichTextLabel
var tax_label: Label
var confirm_box: HBoxContainer
var kind := ""                 # 지금 고른 영역 정책 ("" = 없음)
var pending := {}              # 미리 본 명령 (적용 대기)
var tax_rate := 0.002
var rect_node: MeshInstance3D
var float_label: Label3D
var float_t := 0.0


func setup(controller: Node) -> void:
	ctrl = controller
	world = controller.world
	tax_rate = world.tax_rate()
	panel = PanelContainer.new()
	panel.anchor_top = 1.0
	panel.anchor_bottom = 1.0
	panel.offset_left = 6
	panel.offset_right = 470
	panel.offset_top = -60
	panel.offset_bottom = -60
	panel.grow_vertical = Control.GROW_DIRECTION_BEGIN   # 내용만큼 위로 자람
	add_child(panel)
	var box := VBoxContainer.new()
	box.add_theme_constant_override("separation", 6)
	panel.add_child(box)
	var title := Label.new()
	title.text = "정책"
	title.add_theme_font_size_override("font_size", 18)
	box.add_child(title)

	var tax_row := HBoxContainer.new()
	box.add_child(tax_row)
	tax_label = Label.new()
	tax_label.custom_minimum_size = Vector2(190, 0)
	tax_row.add_child(tax_label)
	_button(tax_row, "−", func(): _tax(-TAX_STEP))
	_button(tax_row, "+", func(): _tax(TAX_STEP))
	_button(tax_row, "세율 적용", _apply_tax)

	var row := HBoxContainer.new()
	box.add_child(row)
	for k in KINDS:
		var b := _button(row, KINDS[k]["label"], _pick.bind(k))
		b.tooltip_text = KINDS[k]["hint"]

	info = RichTextLabel.new()
	info.bbcode_enabled = true
	info.fit_content = true
	info.custom_minimum_size = Vector2(450, 0)
	info.add_theme_font_size_override("normal_font_size", 15)
	box.add_child(info)

	confirm_box = HBoxContainer.new()
	box.add_child(confirm_box)
	_button(confirm_box, "적용", apply_pending)
	_button(confirm_box, "취소", cancel)
	confirm_box.visible = false
	panel.visible = false
	_refresh_tax()
	_set_info("정책을 고르세요. 영역 정책은 버튼을 누른 뒤 지도에서 사각형을 끌어 고릅니다.")

	rect_node = MeshInstance3D.new()
	rect_node.name = "PolicyRect"
	var mat := StandardMaterial3D.new()
	mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	mat.vertex_color_use_as_albedo = true
	rect_node.material_override = mat
	ctrl.view.add_child(rect_node)
	float_label = Label3D.new()
	float_label.billboard = BaseMaterial3D.BILLBOARD_ENABLED
	float_label.no_depth_test = true
	float_label.font_size = 96
	float_label.pixel_size = 0.25
	float_label.outline_size = 28
	float_label.outline_modulate = Color(0.05, 0.08, 0.1, 1.0)
	float_label.render_priority = 10
	float_label.outline_render_priority = 9
	float_label.modulate = Color(1, 1, 1)
	float_label.visible = false
	ctrl.view.add_child(float_label)


func _process(delta: float) -> void:
	if float_t > 0.0:
		float_t -= delta
		float_label.position.y += delta * 6.0
		if float_t <= 0.0:
			float_label.visible = false


func _button(parent: Node, text: String, cb: Callable) -> Button:
	var b := Button.new()
	b.text = text
	b.add_theme_font_size_override("font_size", 15)
	b.focus_mode = Control.FOCUS_NONE
	b.pressed.connect(cb)
	parent.add_child(b)
	return b


func toggle() -> void:
	panel.visible = not panel.visible
	if not panel.visible:
		cancel()


func _set_info(t: String) -> void:
	info.text = t


# ── 재산세율 ─────────────────────────────────────────

func _tax(d: float) -> void:
	tax_rate = clampf(snappedf(tax_rate + d, TAX_STEP), TAX_MIN, TAX_MAX)
	_refresh_tax()
	var p = JSON.parse_string(world.preview(JSON.stringify({"type": "set_tax_rate", "property_tax_rate": tax_rate})))
	if p is Dictionary and p["ok"]:
		_set_info("재산세율 %.2f%% → 계절 세수 %s%s. 세율이 기준(0.20%%)보다 높으면 시민 만족도의 세금 점수가 내려갑니다." % [
			tax_rate * 100.0, "+" if p["property_tax_change"] >= 0 else "", ctrl.won(float(p["property_tax_change"]))])


func _refresh_tax() -> void:
	tax_label.text = "재산세율 %.2f%% (지금 %.2f%%)" % [tax_rate * 100.0, world.tax_rate() * 100.0]


func _apply_tax() -> void:
	ctrl.season_panel.refresh_satisfaction()
	var before := _sat_mean()
	ctrl.submit({"type": "set_tax_rate", "property_tax_rate": tax_rate})
	_refresh_tax()
	ctrl.season_panel.refresh_satisfaction()
	var d := _sat_mean() - before
	ctrl.voices.tax(tax_rate, d)
	_set_info("재산세율을 %.2f%%로 바꿨습니다. 시민 만족도 %+.1f점. 세수 변화는 다음 계절 예산에 반영됩니다." % [tax_rate * 100.0, d])


# ── 영역 정책 ────────────────────────────────────────

func _pick(k: String) -> void:
	kind = k
	pending = {}
	confirm_box.visible = false
	ctrl.select_tool(ctrl.Tool.POLICY, 0)
	_set_info("[b]%s[/b]: %s\n지도에서 사각형을 끌어 영역을 고르세요. (Esc 취소)" % [KINDS[k]["label"], KINDS[k]["hint"]])


func cancel() -> void:
	pending = {}
	confirm_box.visible = false
	rect_node.mesh = null
	if kind != "":
		kind = ""
		ctrl.select_tool(ctrl.Tool.VIEW, 0)


## 끄는 동안 사각형 표시.
func show_rect(a: Vector2, b: Vector2) -> void:
	var col: Color = KINDS[kind]["color"] if kind != "" else Color(1, 1, 1, 0.3)
	var st := SurfaceTool.new()
	st.begin(Mesh.PRIMITIVE_TRIANGLES)
	st.set_color(col)
	var h: float = maxf(ctrl.view.height_at(a), ctrl.view.height_at(b)) + RECT_LIFT_M
	var q := [Vector3(a.x, h, -a.y), Vector3(b.x, h, -a.y), Vector3(b.x, h, -b.y), Vector3(a.x, h, -b.y)]
	for i in [0, 1, 2, 0, 2, 3]:
		st.add_vertex(q[i])
	rect_node.mesh = st.commit()


func _area(a: Vector2, b: Vector2) -> Dictionary:
	return {"polygon": [
		{"x": minf(a.x, b.x), "y": minf(a.y, b.y)}, {"x": maxf(a.x, b.x), "y": minf(a.y, b.y)},
		{"x": maxf(a.x, b.x), "y": maxf(a.y, b.y)}, {"x": minf(a.x, b.x), "y": maxf(a.y, b.y)}]}


## 사각형을 다 끌었을 때: 미리 보기 → 확인 상자.
func on_rect(a: Vector2, b: Vector2) -> void:
	if kind == "":
		return
	show_rect(a, b)
	var cmd := {"type": kind, "area": _area(a, b)}
	var p = JSON.parse_string(world.preview(JSON.stringify(cmd)))
	if not p is Dictionary:
		return
	if not p["ok"]:
		_set_info("[b]%s[/b]: 할 수 없음 — %s\n다른 곳을 끌어 보세요." % [KINDS[kind]["label"], p["reason"]])
		confirm_box.visible = false
		pending = {}
		return
	pending = {"cmd": cmd, "center": (a + b) / 2, "a": a, "b": b, "cost": float(p["cost"])}
	var cash: float = world.cash()
	var after := cash - float(p["cost"])
	var t := "[b]%s[/b] %d셀 · 비용 [b]%s[/b]\n예산 %s → %s" % [
		KINDS[kind]["label"], int(p["cells"]), ctrl.won(float(p["cost"])), ctrl.won(cash),
		("[color=#ff7a6a]%s[/color]" if after < 0.0 else "%s") % ctrl.won(after)]
	if absf(float(p["property_tax_change"])) > 1e5:
		t += " · 계절 세수 %s%s" % ["+" if p["property_tax_change"] > 0 else "", ctrl.won(float(p["property_tax_change"]))]
	_set_info(t)
	confirm_box.visible = true


func apply_pending() -> void:
	if pending.is_empty():
		return
	var cells := _cells_in(pending["a"], pending["b"])
	ctrl.season_panel.refresh_satisfaction()
	# 빗물 정책은 시나리오 집중호우를 넣었을 때 이 영역 최대 수심으로 효과를 보인다 (#83)
	var water := kind == "permeable_paving" or kind == "pocket_park"
	var rain: PackedFloat32Array = ctrl.season_panel._event_rain() if water else PackedFloat32Array()
	var heat_before := _mean_at(world.heat_cells(33.0), cells)
	var flood_before := _max_at(world.flood_depths(rain), cells) if water else 0.0
	var sat_before := _sat_at(cells)
	var label: String = KINDS[kind]["label"]
	ctrl.submit(pending["cmd"])
	ctrl.policy_visuals.rebuild()
	ctrl.season_panel.refresh_satisfaction()
	if ctrl.season_panel.layer != 0:
		ctrl.season_panel.set_layer(ctrl.season_panel.layer)
	var dh := _mean_at(world.heat_cells(33.0), cells) - heat_before
	var dflood := (_max_at(world.flood_depths(rain), cells) - flood_before) * 100.0 if water else 0.0
	var ds := _sat_at(cells) - sat_before
	var c: Vector2 = pending["center"]
	var effect := "기온 %+.1f°C" % dh
	if water:
		effect = "호우 때 최대 수심 %+.0f cm" % dflood
		if kind == "pocket_park":
			effect += " · 기온 %+.1f°C" % dh
	float_label.text = "%s
%s · 만족도 %+.1f" % [label, effect, ds]
	var good := ds > 0.0 or dh < -0.05 or dflood < -0.5
	float_label.modulate = Color(0.55, 1.0, 0.6) if good else Color(1.0, 0.65, 0.45)
	float_label.position = Vector3(c.x, ctrl.view.height_at(c) + 60.0, -c.y)
	if water:
		ctrl.voices.water_policy(label, c, dflood, ds, float(pending["cost"]))
	else:
		ctrl.voices.policy(label, c, dh, ds, float(pending["cost"]))
	float_label.visible = true
	float_t = FLOAT_SECONDS
	_set_info("[b]%s 적용[/b] · 비용 %s (다음 계절 예산에서 빠짐)
이 영역 %s, 주민 만족도 %+.1f점%s" % [
		label, ctrl.won(float(pending["cost"])), effect, ds,
		"
[color=#aaaaaa]침수 만족도는 강우 사건이 있는 계절을 지나야 반영됩니다.[/color]" if water else ""])
	ctrl.message = "%s 적용: %s · 만족도 %+.1f" % [label, effect, ds]
	pending = {}
	confirm_box.visible = false
	rect_node.mesh = null


func _cells_in(a: Vector2, b: Vector2) -> Array:
	var out := []
	var size: Vector2i = world.grid_size()
	for r in size.x:
		for c in size.y:
			var p: Vector2 = ctrl.view._cell_center(r, c)
			if p.x >= minf(a.x, b.x) and p.x <= maxf(a.x, b.x) and p.y >= minf(a.y, b.y) and p.y <= maxf(a.y, b.y):
				out.append(r * size.y + c)
	return out


func _max_at(values: PackedFloat32Array, cells: Array) -> float:
	var m := 0.0
	for i in cells:
		if i < values.size():
			m = maxf(m, values[i])
	return m


func _mean_at(values: PackedFloat32Array, cells: Array) -> float:
	if cells.is_empty() or values.is_empty():
		return 0.0
	var s := 0.0
	for i in cells:
		s += values[i]
	return s / cells.size()


## 영역 안 주민 셀의 만족도 평균 (주민 없는 셀 제외).
func _sat_at(cells: Array) -> float:
	var v: Array = ctrl.season_panel.sat.get("cells", [])
	var s := 0.0
	var n := 0
	for i in cells:
		if i < v.size() and float(v[i]) >= 0.0:
			s += float(v[i])
			n += 1
	return s / n if n > 0 else 0.0


func _sat_mean() -> float:
	return float(ctrl.season_panel.sat.get("mean", 0.0))
