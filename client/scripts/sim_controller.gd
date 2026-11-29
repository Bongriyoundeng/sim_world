extends Node
## 시뮬레이션 진행, 차량 보간 표시, 도로 그리기·삭제, 구역 칠하기, HUD, 카메라 조작.
##
## 조작
##   1 보기  2 도로 그리기(두 번 클릭)  3 도로 삭제(클릭)
##   4 주거  5 상업  6 업무  7 공원  8 구역 지우기  (끌어서 칠하기)
##   Space 멈춤/재생   + / - 속도   C 출퇴근 통행 만들기   T 무작위 차량 200대
##   W A S D·방향키 이동   휠 확대·축소(마우스 쪽으로)   가운데 끌기·보기 도구 왼쪽 끌기 이동
##   오른쪽 끌기·Q E 회전   Esc 도로 그리기 취소   F1 도움말
##   키는 물리 키 위치로 읽어 한글 입력 상태에서도 동작한다. 화면 아래 도구 막대(scripts/toolbar.gd)
##   L 조명: 시뮬레이션 시각 ↔ 시작 시각 고정   K 계절 바꾸기 (봄·여름·가을·겨울)
##   H 지표 레이어 (혼잡·셀 기온·침수)   N 계절 진행 (scripts/season_panel.gd)
##
## 명령줄 (godot --path client -- …)
##   --selftest               명령·차량 위치·보간 경로를 확인하고 종료 (헤드리스 가능)
##   --demo <폴더>            출퇴근 시나리오를 돌리며 프레임 PNG를 저장 (tools/make_demo_gif.py)
##   --demo-frames <n>        저장할 프레임 수 (기본 180)
##   --uitest <폴더>          창을 띄운 채 키·마우스 입력을 흉내 내 카메라 이동·확대·도구 막대를 확인하고
##                            단계별 화면을 저장한 뒤 종료 → "UITEST_OK"
##   --season-capture <png>   봄·여름 두 계절을 진행하고 `--layer heat|flood|congestion` 레이어와
##                            지표 패널을 띄운 화면을 저장 (화면 필요)

enum Tool { VIEW, ROAD, REMOVE, ZONE, POLICY }

const ZONE_NAMES := ["residential", "commercial", "office", "park"]
const ZONE_LABELS := ["주거", "상업", "업무", "공원"]
const ZONE_COLORS := [
	Color(0.35, 0.85, 0.35, 0.45), Color(0.3, 0.55, 1.0, 0.45),
	Color(1.0, 0.6, 0.2, 0.45), Color(0.1, 0.55, 0.2, 0.45),
]
const CHUNK_TICKS := 5                     # 0.5초씩 진행하고 그 사이를 보간
const SPEEDS := [0.0, 1.0, 5.0, 20.0, 60.0, 120.0, 300.0]   # 실시간 1초당 시뮬레이션 초
const MAX_CHUNKS_PER_FRAME := 120
const VEHICLE_SIZE := Vector3(6.0, 2.5, 3.0)   # 표시용으로 조금 키운 차량 (길이, 높이, 폭)

var view: Node3D
var world: RefCounted
var speed_i := 4
var acc := 0.0
var prev := {}          # 차량 id → Vector3(x, y, 진행 방향)
var cur := {}
var tool := Tool.VIEW
var zone_i := 0         # -1 = 구역 지우기
var road_start = null   # Vector2 또는 null
var painting := false
var paint_cells := {}
var pending_cmds := 0
var n_outcomes := 0
var message := ""

var vehicles_mm: MultiMeshInstance3D
var zones_node: MeshInstance3D
var marker: MeshInstance3D
var hud: Label
var top_bar: RichTextLabel
var shown_cash := NAN    # 잔액이 바뀌면 잠깐 색으로 알린다
var cash_flash := 0.0
var cash_delta := 0.0
var season_panel: Node
var toolbar: CanvasLayer
var policy_panel: CanvasLayer
var save_menu: CanvasLayer
var voices: CanvasLayer
var goals: CanvasLayer
var info_panel: CanvasLayer
var press_pos := Vector2.ZERO
var policy_start = null   # 정책 영역 끌기 시작점 (Vector2 또는 null)
var dragging_pan := false

var cam_target := Vector3(0, 0, -60)
var cam_dist := 1610.0
var cam_yaw := -19.0
var cam_pitch := 37.0

var light_follows_sim := false   # 처음에는 낮(시작 시각) 조명. L로 시뮬레이션 시각 따라가기
var season_i := 1

var demo_dir := ""
var living := false     # 건물 주민의 하루 통행을 날마다 예약 (3단계 #77)
var living_day := -1
var city := {}          # 마지막 건물 수요 요약: residents·workers·trips
var demo_frames := 0
var demo_total := 180


func _ready() -> void:
	view = get_parent()
	world = view.world
	_make_vehicle_layer()
	_make_marker()
	_make_hud()
	rebuild_zones()
	cam_target = Vector3(view.focus.x, 0, -view.focus.y - 60)   # 평택역 원도심에서 시작
	_apply_camera()
	season_panel =load("res://scripts/season_panel.gd").new()
	season_panel.name = "SeasonPanel"
	add_child(season_panel)
	season_panel.setup(self)
	toolbar = load("res://scripts/toolbar.gd").new()
	toolbar.name = "Toolbar"
	view.add_child(toolbar)
	toolbar.setup(self)
	policy_panel = load("res://scripts/policy_panel.gd").new()
	policy_panel.name = "PolicyPanel"
	view.add_child(policy_panel)
	policy_panel.setup(self)
	voices = load("res://scripts/voices.gd").new()
	voices.name = "Voices"
	view.add_child(voices)
	voices.setup(self)
	goals = load("res://scripts/goals.gd").new()
	goals.name = "Goals"
	view.add_child(goals)
	goals.setup(self)
	info_panel = load("res://scripts/info_panel.gd").new()
	info_panel.name = "InfoPanel"
	view.add_child(info_panel)
	info_panel.setup(self)
	save_menu = load("res://scripts/save_menu.gd").new()
	save_menu.name = "SaveMenu"
	save_menu.layer = 10
	view.add_child(save_menu)
	save_menu.setup(self)
	if "--savetest" in OS.get_cmdline_user_args():
		save_menu.slot = "savetest"
	if "--load" in OS.get_cmdline_user_args():   # 명령줄에서 슬롯 불러오기
		save_menu.slot = view._arg(OS.get_cmdline_user_args(), "--load", "slot1")
		var d: Dictionary = save_menu._read_save()
		if not d.is_empty():
			Engine.set_meta("dongne_load", d)

	var args := OS.get_cmdline_user_args()
	if "--selftest" in args:
		_selftest()
	elif "--demo" in args:
		demo_dir = view._arg(args, "--demo", "demo_frames")
		demo_total = int(view._arg(args, "--demo-frames", "180"))
		_start_demo()
	elif "--uitest" in args:
		_uitest(view._arg(args, "--uitest", "uitest"))
	elif "--season-capture" in args:
		_season_capture(view._arg(args, "--season-capture", "season.png"), view._arg(args, "--layer", "heat"))
	if not ("--selftest" in args or "--demo" in args or "--season-capture" in args or "--empty" in args):
		var start_hour := float(view._arg(args, "--start-hour", "6.5"))
		if Engine.has_meta("dongne_load"):   # 불러오기: 저장한 게임과 같은 시각에 시작
			start_hour = int(Engine.get_meta("dongne_load").get("start_tick", 234000)) / 36000.0
		start_living(start_hour)
		goals.new_season_goals()
		save_menu.mark_start()
		var testing := false
		for a in ["--uitest", "--play-capture", "--capture", "--savetest", "--quit-after-replay"]:
			testing = testing or a in args
		if save_menu.replay_pending():
			if "--quit-after-replay" in args:
				get_tree().quit(0 if save_menu.last_replay_ok else 1)
			if Engine.has_meta("dongne_savetest"):
				_savetest_check()
		elif "--savetest" in args:
			_savetest()
		elif not testing:
			save_menu.open_start_menu()
	if "--play-capture" in args:
		_play_capture(view._arg(args, "--play-capture", "play.png"), float(view._arg(args, "--play-seconds", "8")))


# ── 진행과 보간 ──────────────────────────────────────────

func _process(delta: float) -> void:
	_camera_keys(delta)
	var chunk_s := CHUNK_TICKS * 0.1
	var speed: float = SPEEDS[speed_i]
	if demo_dir != "":
		delta = 1.0 / 30.0          # 데모는 고정 프레임 간격 (결정론적 영상)
	if speed > 0.0:
		acc += delta * speed
		var n := 0
		while acc >= chunk_s and n < MAX_CHUNKS_PER_FRAME:
			_advance()
			acc -= chunk_s
			n += 1
		if n == MAX_CHUNKS_PER_FRAME:
			acc = 0.0
	_draw_vehicles(clampf(acc / chunk_s, 0.0, 1.0))
	_update_light(clampf(acc / chunk_s, 0.0, 1.0) * chunk_s)
	_update_hud()
	toolbar.refresh()
	if living and speed > 0.0:
		voices.daily_tick()
	if demo_dir != "":
		_demo_frame()


func _advance() -> void:
	prev = cur
	world.step(CHUNK_TICKS)
	if living and world.day() != living_day:
		_schedule_day()
	cur = _fetch_positions()
	if pending_cmds > 0:
		_check_outcomes()


## 살아 있는 동네 (#77): 실제 건물의 주민·종사자가 날마다 출퇴근·방문한다.
## 자정(지금 날짜)에 그날 통행을 예약하고 `start_hour`시까지 빨리 진행해 그 시각부터 보여 준다.
func start_living(start_hour: float) -> void:
	living = true
	world.set_building_demand(true)
	_schedule_day()
	var target := int(world.day() * 864000 + start_hour * 36000)
	if target > world.tick():
		world.step(target - world.tick())
	after_jump()
	message = "%s 주민 %d명 · 일자리 %d개 · 오늘 차량 통행 %d건" % [
		"평택시" if view.extent.x > 5000 else "평택역 원도심",
		int(city.get("residents", 0)), int(city.get("workers", 0)), int(city.get("trips", 0))]
	# 큰 맵은 표본으로 돌린다: 화면의 차 한 대가 여러 사람 (ADR 0009)
	var share: float = world.demand_sample()
	if share < 1.0:
		message += " (차 1대 = %d명)" % roundi(1.0 / share)


func _schedule_day() -> void:
	living_day = world.day()
	var r = JSON.parse_string(world.add_building_demand(2026 + living_day))
	if r is Dictionary:
		city = r


## 계절 진행처럼 시계가 크게 건너뛴 뒤 차량 위치를 새로 읽는다 (보간 없이).
func after_jump() -> void:
	if living and world.day() != living_day:
		_schedule_day()
	cur = _fetch_positions()
	prev = cur
	acc = 0.0


func _fetch_positions() -> Dictionary:
	var out := {}
	var a: PackedFloat32Array = world.vehicle_positions()
	for i in range(0, a.size(), 4):
		out[int(a[i])] = Vector3(a[i + 1], a[i + 2], a[i + 3])
	return out


func _draw_vehicles(alpha: float) -> void:
	var mm := vehicles_mm.multimesh
	mm.instance_count = cur.size()
	var i := 0
	for id in cur:
		var c: Vector3 = cur[id]
		var p: Vector3 = prev.get(id, c)
		var xy := Vector2(lerpf(p.x, c.x, alpha), lerpf(p.y, c.y, alpha))
		var heading := lerp_angle(p.z, c.z, alpha)
		var pos := Vector3(xy.x, view.height_at(xy) + 0.6 + VEHICLE_SIZE.y / 2, -xy.y)
		mm.set_instance_transform(i, Transform3D(Basis(Vector3.UP, heading), pos))
		i += 1


# ── 명령 ──────────────────────────────────────────────

func submit(cmd: Dictionary) -> int:
	save_menu.log_action({"a": "cmd", "c": cmd})   # 넣기 전 상태로 기록 (재생 비교용)
	var id: int = world.submit(JSON.stringify(cmd))
	if id < 0:
		message = "명령 오류: " + world.last_error()
		return id
	pending_cmds += 1
	world.step(0)       # 멈춰 있어도 지금 틱 경계에서 바로 적용
	_check_outcomes()
	return id


func _check_outcomes() -> void:
	var outs: Array = JSON.parse_string(world.outcomes_json())
	var roads_changed := false
	var zones_changed := false
	for k in range(n_outcomes, outs.size()):
		var r: Dictionary = outs[k]["result"]
		if r["status"] == "applied":
			roads_changed = roads_changed or r.has("edge")
			zones_changed = zones_changed or r.has("cells")
			message = "적용: %s" % JSON.stringify(r)
			if float(r.get("cost", 0.0)) > 0.0:
				message = "적용 · 비용 %s (다음 계절 예산에서 빠짐)" % won(float(r["cost"]))
				if r.has("edge") and r.get("new_nodes") != null and voices and not save_menu.replaying:
					voices.road(float(r["cost"]))
		else:
			message = "거부: %s" % r.get("reason", "")
	n_outcomes = outs.size()
	pending_cmds = 0
	if roads_changed:
		view.rebuild_roads()
	if zones_changed:
		rebuild_zones()


# ── 입력 ──────────────────────────────────────────────

func _unhandled_input(event: InputEvent) -> void:
	if event is InputEventKey and event.pressed and not event.echo:
		# 물리 키 위치로 읽는다: 한글 입력 상태에서는 keycode가 비어 W·C·N 같은 글자 키가 안 먹는다
		var k: Key = event.physical_keycode if event.physical_keycode != KEY_NONE else event.keycode
		_key(k)
	elif event is InputEventMouseButton:
		_mouse_button(event)
	elif event is InputEventMouseMotion:
		if event.button_mask & MOUSE_BUTTON_MASK_RIGHT:
			cam_yaw -= event.relative.x * 0.3
			cam_pitch = clampf(cam_pitch + event.relative.y * 0.3, 10, 89)
			_apply_camera()
		elif event.button_mask & MOUSE_BUTTON_MASK_MIDDLE or dragging_pan:
			_pan_by_drag(event.position, event.relative)
		elif painting:
			_paint(event.position)
		elif policy_start != null:
			var p = pick(event.position)
			if p != null:
				policy_panel.show_rect(policy_start, p)


func _key(k: Key) -> void:
	if save_menu and save_menu.is_open():
		if k == KEY_ESCAPE and not save_menu.is_start_menu:
			save_menu.toggle_pause_menu()
		return
	if season_panel and season_panel.key(k):
		return
	match k:
		KEY_1: _set_tool(Tool.VIEW)
		KEY_2: _set_tool(Tool.ROAD)
		KEY_3: _set_tool(Tool.REMOVE)
		KEY_4, KEY_5, KEY_6, KEY_7:
			zone_i = k - KEY_4
			_set_tool(Tool.ZONE)
		KEY_8:
			zone_i = -1
			_set_tool(Tool.ZONE)
		KEY_SPACE:
			toggle_pause()
		KEY_EQUAL, KEY_KP_ADD:
			change_speed(1)
		KEY_MINUS, KEY_KP_SUBTRACT:
			change_speed(-1)
		KEY_C:
			make_commute()
		KEY_F1:
			toolbar.toggle_help()
		KEY_T:
			var seed := Time.get_ticks_msec()
			save_menu.log_action({"a": "random", "n": 200, "seed": seed, "w": 120.0})
			message = "무작위 차량 %d대" % world.add_random_trips(200, seed, 120.0)
		KEY_L:
			light_follows_sim = not light_follows_sim
			if not light_follows_sim:
				view.sky.set_time(view.start_hour, view.sky.day_of_year)
			message = "조명: " + ("시뮬레이션 시각" if light_follows_sim else "%s 고정" % view.sky.describe())
		KEY_K:
			season_i = (season_i + 1) % 4
			view.sky.set_season(view.sky.SEASON_ORDER[season_i])
			message = "계절: " + ["봄", "여름", "가을", "겨울"][season_i]
		KEY_P:
			policy_panel.toggle()
		KEY_ESCAPE:
			# 하던 일이 있으면 그것만 취소하고, 없으면 일시정지 메뉴
			if road_start != null or policy_start != null or tool == Tool.POLICY or not policy_panel.pending.is_empty() or info_panel.selected >= 0:
				info_panel.clear()
				road_start = null
				marker.visible = false
				policy_start = null
				policy_panel.cancel()
			else:
				save_menu.toggle_pause_menu()


func _set_tool(t: Tool) -> void:
	tool = t
	road_start = null
	marker.visible = false


## 도구 막대에서 부른다. zone은 Tool.ZONE일 때 구역 번호(-1 = 지우기).
func select_tool(t: Tool, zone: int) -> void:
	if t == Tool.ZONE:
		zone_i = zone
	_set_tool(t)


func toggle_pause() -> void:
	speed_i = 4 if speed_i == 0 else 0


func change_speed(d: int) -> void:
	speed_i = clampi(speed_i + d, 1, SPEEDS.size() - 1)


func make_commute() -> void:
	save_menu.log_action({"a": "commute"})
	message = "출퇴근 통행: " + world.add_commute(2026)

func _mouse_button(e: InputEventMouseButton) -> void:
	if e.button_index == MOUSE_BUTTON_WHEEL_UP and e.pressed:
		zoom_at(e.position, 0.85)
	elif e.button_index == MOUSE_BUTTON_WHEEL_DOWN and e.pressed:
		zoom_at(e.position, 1 / 0.85)
	elif e.button_index == MOUSE_BUTTON_MIDDLE:
		dragging_pan = false
	elif e.button_index == MOUSE_BUTTON_LEFT:
		if not e.pressed:
			if dragging_pan and tool == Tool.VIEW and (e.position - press_pos).length() < 6.0:
				var bp = pick(e.position)   # 끌지 않고 클릭: 건물 정보 (#86)
				if bp != null:
					info_panel.select_at(bp)
			dragging_pan = false
			if painting:
				_finish_paint()
			if policy_start != null:
				var end = pick(e.position)
				if end != null and (end - policy_start).length() > 10.0:
					policy_panel.on_rect(policy_start, end)
				policy_start = null
			return
		if tool == Tool.VIEW:
			press_pos = e.position
			dragging_pan = true      # 보기 도구에서는 왼쪽 끌기로 지도를 옮긴다
			return
		var p = pick(e.position)
		if p == null:
			return
		match tool:
			Tool.ROAD:
				if road_start == null:
					road_start = p
					marker.position = Vector3(p.x, view.height_at(p) + 2, -p.y)
					marker.visible = true
				else:
					add_road(road_start, p)
					road_start = null
					marker.visible = false
			Tool.REMOVE:
				var edge: int = world.nearest_edge(p, 20.0)
				if edge >= 0:
					submit({"type": "remove_road", "edge": edge})
				else:
					message = "20 m 안에 도로가 없음"
			Tool.POLICY:
				policy_start = p
			Tool.ZONE:
				painting = true
				paint_cells = {}
				_paint(e.position)


func add_road(a: Vector2, b: Vector2) -> int:
	return submit({
		"type": "add_road", "highway": "residential", "lanes": 2, "oneway": false,
		"from": {"point": {"x": a.x, "y": a.y}}, "to": {"point": {"x": b.x, "y": b.y}},
	})


func _paint(screen: Vector2) -> void:
	var p = pick(screen)
	if p == null:
		return
	var cell: Vector2i = world.cell_at(p)
	if cell.x >= 0:
		paint_cells[cell] = true


func _finish_paint() -> void:
	painting = false
	if paint_cells.is_empty():
		return
	var cells := []
	for c in paint_cells:
		cells.append([c.x, c.y])
	submit({"type": "set_zone", "area": {"cells": cells}, "zone": ZONE_NAMES[zone_i] if zone_i >= 0 else null})


## 화면 좌표 → 지형 위 로컬 좌표 (맵 밖이면 null). 높이를 몇 번 고쳐 가며 광선과 지형의 교점을 찾는다.
func pick(screen: Vector2):
	var cam: Camera3D = view.cam
	var o := cam.project_ray_origin(screen)
	var d := cam.project_ray_normal(screen)
	if d.y >= 0:
		return null
	var h := 0.0
	var p := Vector2.ZERO
	for i in 4:
		var hit := o + d * ((h - o.y) / d.y)
		p = Vector2(hit.x, -hit.z)
		h = view.height_at(p)
	if absf(p.x) > view.extent.x / 2 or absf(p.y) > view.extent.y / 2:
		return null
	return p


# ── 카메라 ────────────────────────────────────────────

func _camera_keys(delta: float) -> void:
	var move := Vector2.ZERO
	if Input.is_physical_key_pressed(KEY_W) or Input.is_physical_key_pressed(KEY_UP): move.y += 1
	if Input.is_physical_key_pressed(KEY_S) or Input.is_physical_key_pressed(KEY_DOWN): move.y -= 1
	if Input.is_physical_key_pressed(KEY_D) or Input.is_physical_key_pressed(KEY_RIGHT): move.x += 1
	if Input.is_physical_key_pressed(KEY_A) or Input.is_physical_key_pressed(KEY_LEFT): move.x -= 1
	var turn := 0.0
	if Input.is_physical_key_pressed(KEY_Q): turn += 1
	if Input.is_physical_key_pressed(KEY_E): turn -= 1
	if turn != 0.0:
		cam_yaw += turn * 60.0 * delta
		_apply_camera()
	if move == Vector2.ZERO:
		return
	var yaw := deg_to_rad(cam_yaw)
	var fwd := Vector3(-sin(yaw), 0, -cos(yaw))
	var right := Vector3(cos(yaw), 0, -sin(yaw))
	cam_target += (fwd * move.y + right * move.x) * cam_dist * 0.6 * delta
	_apply_camera()


## 마우스가 가리키는 땅 지점을 고정한 채 확대·축소한다 (factor < 1 이면 확대).
func zoom_at(screen: Vector2, factor: float) -> void:
	var before = pick(screen)
	# 가장 멀리는 맵 전체가 보이는 거리까지 (1.5 km 맵은 예전처럼 4 km)
	cam_dist = clampf(cam_dist * factor, 40.0, maxf(4000.0, maxf(view.extent.x, view.extent.y) * 1.1))
	_apply_camera()
	var after = pick(screen)
	if before != null and after != null:
		var d: Vector2 = before - after
		cam_target += Vector3(d.x, 0, -d.y)
		_apply_camera()


## 끌기로 지도 옮기기: 커서 아래 땅 지점이 커서를 따라가게 한다.
func _pan_by_drag(pos: Vector2, rel: Vector2) -> void:
	var a = pick(pos - rel)
	var b = pick(pos)
	if a == null or b == null:
		# 지평선 쪽이라 땅을 못 찾으면 화면 비율로 옮긴다
		var yaw := deg_to_rad(cam_yaw)
		var right := Vector3(cos(yaw), 0, -sin(yaw))
		var fwd := Vector3(-sin(yaw), 0, -cos(yaw))
		cam_target += (-right * rel.x + fwd * rel.y) * cam_dist * 0.002
	else:
		var d: Vector2 = a - b
		cam_target += Vector3(d.x, 0, -d.y)
	_apply_camera()


func _apply_camera() -> void:
	# 카메라 중심은 맵 안에 둔다
	var half: Vector2 = view.extent / 2
	cam_target.x = clampf(cam_target.x, -half.x, half.x)
	cam_target.z = clampf(cam_target.z, -half.y, half.y)
	var yaw := deg_to_rad(cam_yaw)
	var pitch := deg_to_rad(cam_pitch)
	var offset := Vector3(sin(yaw) * cos(pitch), sin(pitch), cos(yaw) * cos(pitch)) * cam_dist
	view.cam.look_at_from_position(cam_target + offset, cam_target, Vector3.UP)


# ── 표시 레이어 ────────────────────────────────────────

func _make_vehicle_layer() -> void:
	var box := BoxMesh.new()
	box.size = VEHICLE_SIZE
	var mat := StandardMaterial3D.new()
	mat.albedo_color = Color(0.9, 0.15, 0.15)
	mat.emission_enabled = true
	mat.emission = Color(0.5, 0.05, 0.05)
	box.material = mat
	var mm := MultiMesh.new()
	mm.transform_format = MultiMesh.TRANSFORM_3D
	mm.mesh = box
	vehicles_mm = MultiMeshInstance3D.new()
	vehicles_mm.name = "Vehicles"
	vehicles_mm.multimesh = mm
	view.add_child(vehicles_mm)


func _make_marker() -> void:
	var s := SphereMesh.new()
	s.radius = 5
	s.height = 10
	var mat := StandardMaterial3D.new()
	mat.albedo_color = Color(1, 0.9, 0.1)
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	s.material = mat
	marker = MeshInstance3D.new()
	marker.mesh = s
	marker.visible = false
	view.add_child(marker)


func rebuild_zones() -> void:
	if zones_node:
		zones_node.queue_free()
	var cells: PackedInt32Array = world.zone_cells()
	var st := SurfaceTool.new()
	st.begin(Mesh.PRIMITIVE_TRIANGLES)
	var half: float = view.res_m / 2
	for i in range(0, cells.size(), 3):
		var c: Vector2 = view._cell_center(cells[i], cells[i + 1])
		var h: float = view.height_at(c) + 0.4
		st.set_color(ZONE_COLORS[cells[i + 2]])
		var q := [
			Vector3(c.x - half, h, -(c.y + half)), Vector3(c.x + half, h, -(c.y + half)),
			Vector3(c.x + half, h, -(c.y - half)), Vector3(c.x - half, h, -(c.y - half)),
		]
		for k in [0, 1, 2, 0, 2, 3]:
			st.add_vertex(q[k])
	zones_node = MeshInstance3D.new()
	zones_node.name = "Zones"
	if cells.size() > 0:
		zones_node.mesh = st.commit()
	var mat := StandardMaterial3D.new()
	mat.vertex_color_use_as_albedo = true
	mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	zones_node.material_override = mat
	view.add_child(zones_node)


func _make_hud() -> void:
	var layer := CanvasLayer.new()
	view.add_child(layer)
	# 화면 위 정보 막대 (3단계 #78): 날짜·시각·속도, 인구, 예산 잔액, 만족도, 탄소
	var bar := PanelContainer.new()
	bar.anchor_right = 1.0
	bar.offset_bottom = 40
	var sb := StyleBoxFlat.new()
	sb.bg_color = Color(0.1, 0.12, 0.16, 0.88)
	sb.content_margin_left = 14
	sb.content_margin_right = 14
	sb.content_margin_top = 6
	sb.content_margin_bottom = 6
	bar.add_theme_stylebox_override("panel", sb)
	layer.add_child(bar)
	top_bar = RichTextLabel.new()
	top_bar.bbcode_enabled = true
	top_bar.fit_content = true
	top_bar.scroll_active = false
	top_bar.autowrap_mode = TextServer.AUTOWRAP_OFF
	top_bar.add_theme_font_size_override("normal_font_size", 17)
	top_bar.add_theme_font_size_override("bold_font_size", 17)
	bar.add_child(top_bar)
	var panel := PanelContainer.new()
	panel.position = Vector2(12, 50)
	layer.add_child(panel)
	hud = Label.new()
	hud.add_theme_font_size_override("font_size", 16)
	panel.add_child(hud)


## 조명을 시뮬레이션 시각에 맞춘다 (보간 중인 몫 extra_s만큼 앞).
func _update_light(extra_s: float) -> void:
	if not light_follows_sim or view.sky == null:
		return
	var t: float = fposmod(world.time_s() + extra_s, 86400.0)
	view.sky.set_time(t / 3600.0, view.sky.day_of_year)


func _update_hud() -> void:
	var t: float = world.time_s()
	var day := int(t) % 86400
	var tr: Dictionary = JSON.parse_string(world.traffic_json())
	var tool_name: String = ["보기", "도로 그리기", "도로 삭제", "구역 칠하기", "정책 영역 고르기"][tool]
	if tool == Tool.ZONE:
		tool_name += " (%s)" % (ZONE_LABELS[zone_i] if zone_i >= 0 else "지우기")
	hud.text = "도구: %s\n도로 위 차량 %d대 · 누적 도착 %d · 평균 이동 %.1f분\n%s" % [
		tool_name, cur.size(), tr["arrived"], tr["mean_travel_s"] / 60.0, message]
	top_bar.text = top_bar_text(day)


## "2026년 여름 3일". 계절 경계는 계절 진행 보고서 기준
## (계절 진행을 낮에 누르면 그날을 마저 보내고 다음 날 시작한다).
func top_bar_date() -> String:
	var d: int = world.day()
	var season := 0
	var day_in := d + 1
	var reps: Array = season_panel.reports if season_panel else []
	if not reps.is_empty():
		season = reps.size()
		day_in = d - int(reps[-1]["first_day"]) - int(reps[-1]["days"]) + 1
	return "%d년 %s %d일" % [2026 + season / 4, ["봄", "여름", "가을", "겨울"][season % 4], maxi(day_in, 1)]


## 정보 막대 한 줄 (3단계 #78~#80).
func top_bar_text(day_s: int) -> String:
	var date := top_bar_date()
	var spd := "멈춤" if SPEEDS[speed_i] == 0.0 else "×%d" % int(SPEEDS[speed_i])
	var cash: float = world.cash()
	if is_nan(shown_cash):
		shown_cash = cash
	elif absf(cash - shown_cash) > 1.0:
		cash_delta = cash - shown_cash
		shown_cash = cash
		cash_flash = 3.0
	var cash_col := "#ffffff" if cash >= 0.0 else "#ff7a6a"
	var cash_txt := "[color=%s]%s[/color]" % [cash_col, won(cash)]
	if cash_flash > 0.0:
		cash_flash -= get_process_delta_time()
		cash_txt += " [color=%s](%s%s)[/color]" % ["#7dff8a" if cash_delta > 0 else "#ffb36a", "+" if cash_delta > 0 else "−", won(absf(cash_delta))]
	var pop := "—"
	if living:
		pop = "%s명" % thousands(int(city.get("residents", 0)))
	var sat_txt := "[color=#aaaaaa]—[/color]"
	var sat: Dictionary = season_panel.sat if season_panel else {}
	if not sat.is_empty() and float(sat.get("residents", 0.0)) > 0.0:
		var m := float(sat["mean"])
		var col := "#7dff8a" if m >= 70.0 else ("#ffd35a" if m >= 50.0 else "#ff7a6a")
		sat_txt = "[color=%s]%.0f점[/color]" % [col, m]
	var co2_txt := "[color=#aaaaaa]—[/color]"
	var cb: Dictionary = season_panel.carbon if season_panel else {}
	if not cb.is_empty():
		co2_txt = "%s t/일 [color=#bbbbbb](교통 %.1f t)[/color]" % [thousands(int(round(float(cb["total_t"])))), float(cb["traffic_t"])]
	return "[b]%s  %02d:%02d[/b]  %s    인구 [b]%s[/b]    일자리 %s    예산 %s    만족도 %s    탄소 %s" % [
		date, day_s / 3600, (day_s % 3600) / 60, spd, pop,
		thousands(int(city.get("workers", 0))) if living else "—", cash_txt, sat_txt, co2_txt]


## 원 → "12.3억 원" (1억 미만은 "3,400만 원").
static func won(v: float) -> String:
	var a := absf(v)
	var sign := "−" if v < 0.0 else ""
	if a >= 1e8:
		return "%s%.1f억 원" % [sign, a / 1e8]
	return "%s%s만 원" % [sign, thousands(int(a / 1e4))]


static func thousands(n: int) -> String:
	var s := str(absi(n))
	var out := ""
	while s.length() > 3:
		out = "," + s.substr(s.length() - 3) + out
		s = s.substr(0, s.length() - 3)
	return ("-" if n < 0 else "") + s + out


# ── 자체 확인 (헤드리스) ───────────────────────────────

func _selftest() -> void:
	var fails := []
	var roads0: int = world.road_count()

	submit({"type": "set_zone", "area": {"cells": [[10, 10], [10, 11]]}, "zone": "residential"})
	if world.zone_cells().size() != 6:
		fails.append("구역 칠하기")
	if zones_node.mesh == null:
		fails.append("구역 표시")

	var f: Vector2 = view.focus
	var cash0: float = world.cash()
	var id := add_road(f + Vector2(-700, 700), f + Vector2(-600, 700))
	if id < 0 or world.road_count() != roads0 + 1:
		fails.append("도로 그리기")
	if not world.cash() < cash0:
		fails.append("도로 건설비 차감")
	_update_hud()
	if "예산" not in top_bar.text or "억 원" not in top_bar.text:
		fails.append("정보 막대")

	var edge: int = world.nearest_edge(f + Vector2(-650, 700), 5.0)
	submit({"type": "remove_road", "edge": edge})
	if not world.road_removed(edge):
		fails.append("도로 삭제")

	if world.submit("{\"type\": \"fly\"}") != -1:
		fails.append("잘못된 명령 거부")

	world.add_random_trips(50, 7, 30.0)
	for i in 40:
		_advance()
	var moved := 0
	for v in cur:
		if prev.has(v) and (prev[v] as Vector3) != (cur[v] as Vector3):
			moved += 1
	if cur.is_empty() or moved == 0:
		fails.append("차량 위치·이동")
	_draw_vehicles(0.5)
	if vehicles_mm.multimesh.instance_count != cur.size():
		fails.append("차량 표시")

	season_panel.selftest(fails)

	# 정책 메뉴 (#82): 미리 보기 → 적용 → 예산 차감·변화 표시, 거부 대상은 확인 상자를 띄우지 않음
	policy_panel.toggle()
	policy_panel._pick("plant_trees")
	if tool != Tool.POLICY:
		fails.append("정책 도구")
	policy_panel.on_rect(Vector2(-150, -150), Vector2(150, 150))
	var cash1: float = world.cash()
	var cost := float(policy_panel.pending.get("cost", 0.0))
	if not policy_panel.confirm_box.visible or cost <= 0.0:
		fails.append("정책 미리 보기")
	policy_panel.apply_pending()
	if absf(cash1 - world.cash() - cost) > 1.0 or not policy_panel.float_label.visible:
		fails.append("정책 적용·변화 표시")
	policy_panel._pick("pocket_park")
	policy_panel.on_rect(Vector2(-745, -745), Vector2(-744, -744))   # 너무 작은 영역
	if policy_panel.confirm_box.visible:
		fails.append("정책 거부")
	policy_panel.cancel()
	if voices.items.size() < 2:
		fails.append("시민 목소리")
	# 건물 정보 창 (#86): 가운데 근처 건물을 골라 정보와 윤곽선
	if not info_panel.select_at(Vector2(0, 0)) and not info_panel.select_at(Vector2(-100, 100)):
		fails.append("건물 고르기")
	elif info_panel.outline.mesh == null or not info_panel.panel.visible or "주민" not in info_panel.text.text:
		fails.append("건물 정보 창")
	info_panel.clear()
	# 계절 목표 (#85): 목표 두 개, 달성한 보고서로 판정하면 보상이 예산에 들어감
	if goals.goals.size() != 2:
		fails.append("계절 목표")
	var cash2: float = world.cash()
	var fake: Dictionary = season_panel.reports[-1].duplicate(true)
	fake["satisfaction"]["mean"] = 100.0
	for k in fake["satisfaction"]["factors"]:
		fake["satisfaction"]["factors"][k] = 100.0
	goals.evaluate(fake)
	if absf(world.cash() - cash2 - goals.SAT_REWARD - goals.FACTOR_REWARD) > 1.0 or goals.done != 2:
		fails.append("목표 보상")
	policy_panel._tax(policy_panel.TAX_STEP * 2)
	policy_panel._apply_tax()
	if absf(world.tax_rate() - policy_panel.tax_rate) > 1e-9:
		fails.append("세율 적용")

	if fails.is_empty():
		print("SELFTEST_OK roads=%d zones=%d vehicles_on_road=%d moved=%d seasons=%d day=%d" % [
			world.road_count(), world.zone_cells().size() / 3, cur.size(), moved,
			season_panel.reports.size(), world.day()])
		get_tree().quit(0)
	else:
		printerr("SELFTEST_FAIL ", fails)
		get_tree().quit(1)


# ── 입력 확인 (창 모드) ──────────────────────────────

func _shot(dir: String, name: String) -> void:
	for i in 3:
		await RenderingServer.frame_post_draw
	get_viewport().get_texture().get_image().save_png(dir.path_join(name + ".png"))


func _key_event(k: Key, pressed: bool) -> void:
	var e := InputEventKey.new()
	e.physical_keycode = k
	e.keycode = KEY_NONE        # 한글 입력 상태처럼 keycode를 비운다
	e.pressed = pressed
	Input.parse_input_event(e)


func _uitest(dir: String) -> void:
	DirAccess.make_dir_recursive_absolute(dir)
	var fails := []
	speed_i = 0
	await _shot(dir, "0_start")
	if toolbar == null or toolbar.tool_buttons.size() != 8 or not toolbar.help_panel.visible:
		fails.append("도구 막대·도움말")
	var size := get_viewport().get_visible_rect().size
	# 1) 휠 확대: 화면 오른쪽 아래 1/4 지점 쪽으로 다가가야 한다
	var spot := size * Vector2(0.75, 0.7)
	var aim = pick(spot)
	var t0 := cam_target
	for i in 12:
		var w := InputEventMouseButton.new()
		w.button_index = MOUSE_BUTTON_WHEEL_UP
		w.pressed = true
		w.position = spot
		Input.parse_input_event(w)
		await get_tree().process_frame
	var aim2 = pick(spot)
	if cam_dist > 400 or aim == null or aim2 == null or (aim2 - aim).length() > 15.0 or cam_target.distance_to(t0) < 50:
		fails.append("커서 쪽 확대 (dist=%.0f aim=%s aim2=%s moved=%.0f)" % [cam_dist, aim, aim2, cam_target.distance_to(t0)])
	await _shot(dir, "1_zoomed")
	# 2) 한글 입력 상태의 W·D 키로 이동 (물리 키)
	var t1 := cam_target
	_key_event(KEY_W, true)
	_key_event(KEY_D, true)
	for i in 30:
		await get_tree().process_frame
	_key_event(KEY_W, false)
	_key_event(KEY_D, false)
	if cam_target.distance_to(t1) < 5.0:
		fails.append("W·D 이동")
	await _shot(dir, "2_moved_keys")
	# 3) 보기 도구에서 왼쪽 끌기로 이동
	var t2 := cam_target
	var c := size / 2
	var down := InputEventMouseButton.new()
	down.button_index = MOUSE_BUTTON_LEFT
	down.pressed = true
	down.position = c
	Input.parse_input_event(down)
	for i in 10:
		var m := InputEventMouseMotion.new()
		m.position = c + Vector2(-20 * (i + 1), -10 * (i + 1))
		m.relative = Vector2(-20, -10)
		m.button_mask = MOUSE_BUTTON_MASK_LEFT
		Input.parse_input_event(m)
		await get_tree().process_frame
	var up := InputEventMouseButton.new()
	up.button_index = MOUSE_BUTTON_LEFT
	up.pressed = false
	up.position = c + Vector2(-200, -100)
	Input.parse_input_event(up)
	await get_tree().process_frame
	if cam_target.distance_to(t2) < 5.0:
		fails.append("끌어서 이동")
	await _shot(dir, "3_dragged")
	# 4) 도구 막대: 구역(주거) 버튼, 레이어, 계절 진행
	toolbar.tool_buttons["z0"].pressed.emit()
	if tool != Tool.ZONE or zone_i != 0:
		fails.append("도구 버튼")
	_key_event(KEY_1, true)
	await get_tree().process_frame
	_key_event(KEY_1, false)
	if tool != Tool.VIEW:
		fails.append("숫자 단축키")
	# 5) 보기 도구에서 끌지 않고 클릭 → 건물 정보 창 (#86)
	var bi: int = world.building_at(Vector2(-300, 200), 300.0)
	var fp: PackedVector2Array = world.building_footprint(bi)
	var bc := Vector2.ZERO
	for q in fp:
		bc += q / fp.size()
	var sp: Vector2 = view.cam.unproject_position(Vector3(bc.x, view.height_at(bc), -bc.y))
	for pressed in [true, false]:
		var ev := InputEventMouseButton.new()
		ev.button_index = MOUSE_BUTTON_LEFT
		ev.pressed = pressed
		ev.position = sp
		Input.parse_input_event(ev)
		await get_tree().process_frame
	if info_panel.selected < 0 or not info_panel.panel.visible:
		fails.append("건물 클릭 (building %d at %s)" % [bi, sp])
	await _shot(dir, "5_building_info")
	info_panel.clear()
	toolbar.toggle_help()
	season_panel.run_season()
	season_panel.set_layer(2)
	cam_dist = 1400
	cam_target = Vector3(view.focus.x, 0, -view.focus.y)
	_apply_camera()
	await _shot(dir, "4_season_layer")
	if fails.is_empty():
		print("UITEST_OK dir=%s cam_dist=%.0f target=%s" % [dir, cam_dist, cam_target])
		get_tree().quit(0)
	else:
		printerr("UITEST_FAIL ", fails)
		get_tree().quit(1)


# ── 저장·불러오기 확인 (#84) ────────────────────────────

## --savetest: 게임처럼 0.5초 단위로 진행하며 정책·도로·세율·계절 진행·자정 넘기기를 한 뒤 저장하고,
## 장면을 새로 불러 재생한 상태 해시가 같은지 본다 → "SAVETEST_OK". `--savetest-shot <png>`면 불러온 화면 저장.
func _savetest() -> void:
	speed_i = 0
	for i in 2 * 3600 * 2:            # 2시간
		_advance()
	submit({"type": "plant_trees", "area": {"polygon": [
		{"x": -150, "y": -150}, {"x": 150, "y": -150}, {"x": 150, "y": 150}, {"x": -150, "y": 150}]}})
	add_road(Vector2(-700, 700), Vector2(-600, 700))
	submit({"type": "set_tax_rate", "property_tax_rate": 0.0025})
	for i in 16 * 3600 * 2:           # 자정을 넘겨 다음 날 주민 통행이 예약되게
		_advance()
	season_panel.run_season()
	# 목표 달성 보상(grant 명령)도 저장·재생되는지: 달성한 보고서로 판정
	var fake: Dictionary = season_panel.reports[-1].duplicate(true)
	fake["satisfaction"]["mean"] = 100.0
	for k in fake["satisfaction"]["factors"]:
		fake["satisfaction"]["factors"][k] = 100.0
	goals.evaluate(fake)
	for i in 1 * 3600 * 2:
		_advance()
	var r: String = save_menu.save_game()
	Engine.set_meta("dongne_savetest", {"hash": world.state_hash(), "tick": world.tick(), "seasons": season_panel.reports.size()})
	print("SAVETEST_SAVED ", r, " hash=", world.state_hash(), " tick=", world.tick())
	save_menu.load_game()


func _savetest_check() -> void:
	var want: Dictionary = Engine.get_meta("dongne_savetest")
	Engine.remove_meta("dongne_savetest")
	var ok: bool = save_menu.last_replay_ok and world.state_hash() == want["hash"] and world.tick() == want["tick"] \
		and season_panel.reports.size() == want["seasons"] and not save_menu.is_open()
	print("%s hash=%s tick=%d %s" % ["SAVETEST_OK" if ok else "SAVETEST_FAIL", world.state_hash(), world.tick(), message])
	var args := OS.get_cmdline_user_args()
	if "--savetest-shot" in args:
		if toolbar.help_panel.visible:
			toolbar.toggle_help()
		for i in 4:
			await RenderingServer.frame_post_draw
		get_viewport().get_texture().get_image().save_png(view._arg(args, "--savetest-shot", "load.png"))
	get_tree().quit(0 if ok else 1)


# ── 플레이 화면 캡처 (3단계 완료 기준: 실제 게임 화면) ──────────

## 보통 게임처럼 `seconds`초 동안 재생(기본 ×60)한 뒤 도움말을 닫고 화면을 저장한다.
## `--cam x,z,거리` 로 카메라 위치를 고를 수 있다. 출력: "PLAY_CAPTURE <png> ok fps=… vehicles=…"
func _play_capture(path: String, seconds: float) -> void:
	var args := OS.get_cmdline_user_args()
	if "--cam" in args:
		var c: PackedStringArray = view._arg(args, "--cam", "0,0,1600").split(",")
		cam_target = Vector3(float(c[0]), 0, float(c[1]))
		cam_dist = float(c[2])
		_apply_camera()
	if toolbar.help_panel.visible:
		toolbar.toggle_help()
	if "--demo-trees" in args:
		# 만족도 확인용: 카메라 중심 400 m 사방에 가로수를 심는다 (정책 전·후 비교 캡처)
		var c := Vector2(cam_target.x, -cam_target.z)
		submit({"type": "plant_trees", "area": {"polygon": [
			{"x": c.x - 200, "y": c.y - 200}, {"x": c.x + 200, "y": c.y - 200},
			{"x": c.x + 200, "y": c.y + 200}, {"x": c.x - 200, "y": c.y + 200}]}})
	if "--inspect" in args:
		# 건물 정보 창 확인용: --inspect x,y 의 건물을 고른다
		var q: PackedStringArray = view._arg(args, "--inspect", "0,0").split(",")
		var bi: int = world.building_at(Vector2(float(q[0]), float(q[1])), 200.0)
		if bi >= 0:
			info_panel.select(bi)
	if "--demo-season" in args:
		season_panel.run_season()
		world.step(int(float(view._arg(args, "--start-hour", "6.5")) * 36000))
		after_jump()
	if "--demo-policy" in args:
		# 정책 메뉴 확인용: 가로수를 고르고 카메라 중심 300 m 사각형을 끈 상태(preview) 또는 적용 직후(apply)
		await get_tree().create_timer(maxf(seconds - 2.0, 0.5)).timeout
		var c := Vector2(cam_target.x, -cam_target.z)
		policy_panel.toggle()
		policy_panel._pick(view._arg(args, "--policy-kind", "plant_trees"))
		policy_panel.on_rect(c + Vector2(-150, -150), c + Vector2(150, 150))
		if view._arg(args, "--demo-policy", "preview") == "apply":
			policy_panel.apply_pending()
		seconds = 1.5
	if "--show-menu" in args:
		if view._arg(args, "--show-menu", "start") == "start":
			save_menu.open_start_menu()
		else:
			save_menu.toggle_pause_menu()
	if "--layer" in args:
		var names := {"congestion": 1, "heat": 2, "flood": 3, "satisfaction": 4}
		season_panel.refresh_satisfaction()
		season_panel.set_layer(names.get(view._arg(args, "--layer", "satisfaction"), 4))
	if "--demo-road" in args:
		# 정보 막대 확인용: 화면 가운데 근처에 도로 하나를 놓아 잔액이 줄어드는 것을 보인다
		await get_tree().create_timer(maxf(seconds - 1.5, 0.5)).timeout
		var c := Vector2(cam_target.x, -cam_target.z)
		var t0 := Time.get_ticks_msec()
		add_road(c + Vector2(-120, -40), c + Vector2(120, -40))
		print("ROAD_APPLY_MS %d" % (Time.get_ticks_msec() - t0))
		await get_tree().create_timer(1.0).timeout
	else:
		await get_tree().create_timer(seconds).timeout
	var fps := Engine.get_frames_per_second()
	for i in 3:
		await RenderingServer.frame_post_draw
	var err := get_viewport().get_texture().get_image().save_png(path)
	print("PLAY_CAPTURE %s %s fps=%d vehicles=%d time=%.0fs" % [
		path, "ok" if err == OK else "error %d" % err, fps, cur.size(), world.time_s()])
	get_tree().quit(0 if err == OK else 1)


# ── 계절 화면 캡처 ─────────────────────────────────────

func _season_capture(path: String, layer_name: String) -> void:
	# 좌표는 평택역 원도심(manifest focus) 기준 → 시 전체 맵에서도 같은 곳
	var f: Vector2 = view.focus
	var rect := func(x0, y0, x1, y1): return {"polygon": [
		{"x": f.x + x0, "y": f.y + y0}, {"x": f.x + x1, "y": f.y + y0},
		{"x": f.x + x1, "y": f.y + y1}, {"x": f.x + x0, "y": f.y + y1}]}
	# tests/scenarios/scenario.py와 같은 구역, 가운데 600 m에 가로수
	submit({"type": "set_zone", "area": rect.call(-700, -700, -300, -300), "zone": "residential"})
	submit({"type": "set_zone", "area": rect.call(-250, -400, 50, -100), "zone": "office"})
	submit({"type": "set_zone", "area": rect.call(200, 0, 500, 300), "zone": "commercial"})
	season_panel.run_season()
	submit({"type": "plant_trees", "area": rect.call(-300, -300, 300, 300)})
	season_panel.run_season()
	var l: int = {"congestion": 1, "heat": 2, "flood": 3}.get(layer_name, 2)
	if l == 1:
		world.add_commute(2026)
		world.step(int(8 * 3600 * 10) - 1)
		after_jump()
	season_panel.set_layer(l)
	speed_i = 0
	for i in 10:
		await RenderingServer.frame_post_draw
	var err := get_viewport().get_texture().get_image().save_png(path)
	print("SEASON_CAPTURE %s %s" % [path, "ok" if err == OK else "error %d" % err])
	get_tree().quit(0 if err == OK else 1)


# ── 데모 녹화 ──────────────────────────────────────────

func _start_demo() -> void:
	DirAccess.make_dir_recursive_absolute(demo_dir)
	# 좌표는 평택역 원도심(manifest focus) 기준 → 시 전체 맵에서도 같은 곳
	var f: Vector2 = view.focus
	var rect := func(x0, y0, x1, y1): return {"polygon": [
		{"x": f.x + x0, "y": f.y + y0}, {"x": f.x + x1, "y": f.y + y0},
		{"x": f.x + x1, "y": f.y + y1}, {"x": f.x + x0, "y": f.y + y1}]}
	# tests/scenarios/scenario.py와 같은 구역
	submit({"type": "set_zone", "area": rect.call(-700, -700, -300, -300), "zone": "residential"})
	submit({"type": "set_zone", "area": rect.call(-250, -400, 50, -100), "zone": "office"})
	submit({"type": "set_zone", "area": rect.call(200, 0, 500, 300), "zone": "commercial"})
	message = "출퇴근 통행: " + world.add_commute(2026)
	world.step(int(7.6 * 3600 * 10))        # 07:36까지 진행
	cur = _fetch_positions()
	prev = cur
	speed_i = 4                              # 실시간 1초 = 시뮬레이션 60초
	cam_target = Vector3(f.x - 320, 0, -f.y + 360)
	cam_dist = 700
	cam_yaw = -25
	cam_pitch = 48
	_apply_camera()


func _demo_frame() -> void:
	if demo_frames >= demo_total:
		return
	await RenderingServer.frame_post_draw
	if demo_frames >= demo_total:
		return
	var img := get_viewport().get_texture().get_image()
	img.save_png(demo_dir.path_join("frame_%04d.png" % demo_frames))
	demo_frames += 1
	if demo_frames >= demo_total:
		print("DEMO_OK frames=%d dir=%s time=%.0fs" % [demo_frames, demo_dir, world.time_s()])
		get_tree().quit(0)
