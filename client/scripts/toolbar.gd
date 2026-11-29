extends CanvasLayer
## 화면 아래 도구 막대: 도구·구역·시뮬레이션 속도·출퇴근·지표 레이어·계절 진행 버튼과 조작 도움말.
## 키보드 단축키(sim_controller.gd)와 같은 동작을 마우스로 할 수 있게 한다. 한글 입력 상태에서도
## 버튼은 그대로 동작한다.

var ctrl: Node
var tool_buttons := {}     # 키 → Button (도구·구역)
var play_button: Button
var speed_label: Label
var layer_button: Button
var help_panel: PanelContainer
var group := ButtonGroup.new()

const TOOL_ITEMS := [
	["view", "보기", "1"], ["road", "도로", "2"], ["remove", "삭제", "3"],
	["z0", "주거", "4"], ["z1", "상업", "5"], ["z2", "업무", "6"], ["z3", "공원", "7"], ["erase", "지우기", "8"],
]

const HELP := """[b]조작[/b]
· 카메라: W A S D 또는 방향키로 이동, 휠로 확대·축소(마우스 쪽으로), 가운데 버튼 끌기 또는 '보기'에서 왼쪽 끌기로 이동, 오른쪽 끌기로 회전, Q·E 회전
· 도구: 보기 · 도로(두 번 클릭) · 삭제(도로 클릭) · 구역(끌어서 칠하기)
· 동네 주민(실제 건물 기준)은 날마다 스스로 출퇴근·방문합니다. 구역을 칠하고 '출퇴근'을 누르면 그 구역 통행이 더해집니다
· 계절 진행: 한 계절을 넘기고 5대 지표와 보좌관 브리핑을 봅니다 (오른쪽 패널)
· 정책(P): 재산세율, 가로수·포켓 공원·투수 포장 (지도에서 사각형을 끌면 비용을 먼저 보여 줍니다)
· 레이어: 교통 혼잡 → 셀 기온 → 침수 수심 → 시민 만족도
· 단축키: 1~8 도구, P 정책, Space 멈춤, +/- 속도, C 출퇴근, N 계절 진행, H 레이어, L 조명, K 계절 색, F1 도움말"""


func setup(controller: Node) -> void:
	ctrl = controller
	layer = 2
	var bar := PanelContainer.new()
	bar.anchor_top = 1.0
	bar.anchor_bottom = 1.0
	bar.anchor_left = 0.0
	bar.anchor_right = 1.0
	bar.offset_top = -52
	bar.offset_bottom = -6
	bar.offset_left = 6
	bar.offset_right = -6
	add_child(bar)
	var row := HBoxContainer.new()
	row.add_theme_constant_override("separation", 4)
	bar.add_child(row)

	for item in TOOL_ITEMS:
		var b := _button(row, item[1], _on_tool.bind(item[0]))
		b.tooltip_text = "단축키 %s" % item[2]
		b.toggle_mode = true
		b.button_group = group
		tool_buttons[item[0]] = b
	tool_buttons["view"].button_pressed = true
	row.add_child(VSeparator.new())
	play_button = _button(row, "멈춤", _on_play)
	_button(row, "−", _on_speed.bind(-1))
	speed_label = Label.new()
	speed_label.custom_minimum_size = Vector2(54, 0)
	speed_label.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	row.add_child(speed_label)
	_button(row, "+", _on_speed.bind(1))
	row.add_child(VSeparator.new())
	_button(row, "정책", func(): ctrl.policy_panel.toggle()).tooltip_text = "세율·가로수·포켓 공원·투수 포장 (P)"
	_button(row, "출퇴근", func(): ctrl.make_commute()).tooltip_text = "구역으로 출퇴근 차량 만들기 (C)"
	layer_button = _button(row, "레이어", func(): ctrl.season_panel.set_layer((ctrl.season_panel.layer + 1) % ctrl.season_panel.LAYER_LABELS.size()))
	layer_button.tooltip_text = "지표 레이어 바꾸기 (H)"
	_button(row, "계절 진행", func(): ctrl.season_panel.run_season()).tooltip_text = "한 계절 진행 (N)"
	var spacer := Control.new()
	spacer.size_flags_horizontal = Control.SIZE_EXPAND_FILL
	row.add_child(spacer)
	_button(row, "도움말", toggle_help).tooltip_text = "F1"

	help_panel = PanelContainer.new()
	help_panel.mouse_filter = Control.MOUSE_FILTER_IGNORE   # 지도 끌기·클릭을 막지 않게
	help_panel.anchor_top = 1.0
	help_panel.anchor_bottom = 1.0
	help_panel.offset_top = -330
	help_panel.offset_bottom = -60
	help_panel.offset_left = 6
	help_panel.offset_right = 640
	var t := RichTextLabel.new()
	t.bbcode_enabled = true
	t.text = HELP
	t.fit_content = true
	t.mouse_filter = Control.MOUSE_FILTER_IGNORE
	help_panel.add_child(t)
	add_child(help_panel)
	help_panel.visible = true      # 처음에는 펼쳐 둠 (F1 또는 버튼으로 닫기)


func _button(parent: Node, text: String, cb: Callable) -> Button:
	var b := Button.new()
	b.text = text
	b.add_theme_font_size_override("font_size", 15)
	b.focus_mode = Control.FOCUS_NONE   # 버튼이 키 입력을 가져가지 않게
	b.pressed.connect(cb)
	parent.add_child(b)
	return b


func toggle_help() -> void:
	help_panel.visible = not help_panel.visible


func _on_tool(id: String) -> void:
	match id:
		"view": ctrl.select_tool(ctrl.Tool.VIEW, 0)
		"road": ctrl.select_tool(ctrl.Tool.ROAD, 0)
		"remove": ctrl.select_tool(ctrl.Tool.REMOVE, 0)
		"erase": ctrl.select_tool(ctrl.Tool.ZONE, -1)
		_: ctrl.select_tool(ctrl.Tool.ZONE, int(id.substr(1)))


func _on_play() -> void:
	ctrl.toggle_pause()


func _on_speed(d: int) -> void:
	ctrl.change_speed(d)


## 컨트롤러 상태를 버튼에 반영 (매 프레임).
func refresh() -> void:
	var id := "view"
	match ctrl.tool:
		ctrl.Tool.ROAD: id = "road"
		ctrl.Tool.REMOVE: id = "remove"
		ctrl.Tool.ZONE: id = "erase" if ctrl.zone_i < 0 else "z%d" % ctrl.zone_i
	if not tool_buttons[id].button_pressed:
		tool_buttons[id].set_pressed_no_signal(true)
	var speed: float = ctrl.SPEEDS[ctrl.speed_i]
	play_button.text = "재생" if speed == 0.0 else "멈춤"
	speed_label.text = "×%d" % int(speed) if speed > 0.0 else "멈춤"
	layer_button.text = "레이어: %s" % ctrl.season_panel.LAYER_LABELS[ctrl.season_panel.layer]
