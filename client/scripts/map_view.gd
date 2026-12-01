extends Node3D
## 맵 패키지 표시: 지형 메시, 도로 띠, 건물 상자.
##
## 코어(DongneWorld, GDExtension)가 맵 패키지를 읽고, 이 스크립트는 그 데이터로 메시를 만든다.
## 좌표: 맵 패키지 로컬 미터 (x 동쪽, y 북쪽) → Godot (x, 높이, -y).
##
## 명령줄 (godot --path client -- …):
##   --map <폴더>        맵 패키지 (기본: 저장소의 maps/pyeongtaek-station)
##   --quit-after-load   메시를 다 만들고 종료 (헤드리스 확인용)
##   --capture <png>     몇 프레임 그린 뒤 화면을 저장하고 종료
##   --view <이름>       처음 카메라 위치: overview(기본), street(원도심 저층), apartments(아파트 단지), boulevard(큰길 가로수), city(맵 전체)
##   --time <HH:MM>      조명 시각 (KST, 기본 09:00). 시뮬레이션이 돌면 시뮬레이션 시각을 따름 (L 키로 전환)
##   --season <이름>     spring·summer(기본)·autumn·winter: 해 길과 지형 색
##   --bench <초>        로딩 시간과, 카메라를 돌리며 잰 평균 FPS를 출력하고 종료 (화면 필요, ADR 0009)
##   그 밖의 옵션(--selftest, --demo)과 조작법은 scripts/sim_controller.gd
##
## 시점(VIEWS)은 manifest의 `focus`(평택역 원도심) 기준이라, 시 전체 맵에서도 같은 곳을 비춘다.

const DEFAULT_MAP := "../maps/pyeongtaek-city"
## 지형 메시 사각형 수 상한. 넘으면 셀을 건너뛰어 그린다 (시 전체 117만 셀 → 약 27만 사각형)
const TERRAIN_MAX_QUADS := 300000
const ROAD_LIFT_M := 0.6        # 도로를 지형 위로 살짝 띄움
const LANE_WIDTH_M := 3.0       # 표시용 차로 폭 (research-log.md#road-width)

## 카메라 시작 위치 (눈 위치, 보는 곳). 로컬 좌표 (x, 높이, -y)
const VIEWS := {
	"overview": [Vector3(-420, 980, 1150), Vector3(0, 0, -60)],
	"street": [Vector3(-330, 75, -250), Vector3(-225, 10, -375)],
	"apartments": [Vector3(200, 150, 640), Vector3(380, 15, 380)],
	"boulevard": [Vector3(70, 42, -185), Vector3(-200, 4, -272)],
}

const ROAD_COLORS := {
	"primary": Color(0.95, 0.75, 0.35), "secondary": Color(0.95, 0.85, 0.45),
	"tertiary": Color(0.92, 0.92, 0.75), "residential": Color(0.85, 0.85, 0.85),
	"service": Color(0.7, 0.7, 0.7),
}

var world: RefCounted
var rows := 0
var cols := 0
var res_m := 30.0
var extent := Vector2.ZERO
var heights := PackedFloat32Array()
var terrain_step := 1
var cam: Camera3D
var sky: Node3D             # scripts/sky_light.gd
var buildings_node: MeshInstance3D
var street: Node3D          # scripts/streetscape.gd (가로수·가로등)
var terrain_node: MeshInstance3D
var origin := Vector2(36.993, 127.087)   # 위도, 경도 (manifest.json)
var focus := Vector2.ZERO                # 처음 비추는 곳, 로컬 미터 (manifest.json `focus`, 없으면 원점)
var load_ms := 0
var water := PackedByteArray()          # 셀 수면 비율 0~255 (landcover.png B), 지형 색에만 씀
var season := "summer"
var start_hour := 9.0


func _ready() -> void:
	var args := OS.get_cmdline_user_args()
	var map_dir := _arg(args, "--map", ProjectSettings.globalize_path("res://").path_join(DEFAULT_MAP)).simplify_path()

	# 시 전체 맵은 메시를 만드는 데 20초 남짓 걸려서, 그동안 창에 안내 문구를 먼저 띄운다
	var loading := CanvasLayer.new()
	var msg := Label.new()
	msg.text = "지도를 불러오는 중… (평택시 전체는 20~30초)"
	msg.add_theme_font_size_override("font_size", 28)
	msg.set_anchors_and_offsets_preset(Control.PRESET_CENTER)
	loading.add_child(msg)
	add_child(loading)
	for i in 2:
		await get_tree().process_frame

	if not ClassDB.class_exists("DongneWorld"):
		_fail("DongneWorld 클래스가 없음: python tools/build_godot_addon.py 로 GDExtension을 빌드하세요")
		return
	world = ClassDB.instantiate("DongneWorld")
	if not world.load_map(map_dir):
		_fail(world.last_error())
		return

	extent = world.extent()
	res_m = world.terrain_resolution()
	if not _load_terrain(map_dir.path_join(world.terrain_file())):
		return
	origin = _read_origin(map_dir, origin)
	focus = _read_focus(map_dir)
	water = _load_water(map_dir)
	season = _arg(args, "--season", "summer")
	start_hour = _parse_hour(_arg(args, "--time", "09:00"))
	var times := [Time.get_ticks_msec()]
	terrain_node = _terrain_mesh()
	add_child(terrain_node)
	times.append(Time.get_ticks_msec())
	rebuild_roads()
	times.append(Time.get_ticks_msec())
	buildings_node = _building_mesh()
	add_child(buildings_node)
	times.append(Time.get_ticks_msec())
	street = load("res://scripts/streetscape.gd").new()
	add_child(street)
	street.build(world, height_at)
	times.append(Time.get_ticks_msec())
	print("MAP_VIEW_TIMES core_ms=%d terrain_ms=%d roads_ms=%d buildings_ms=%d street_ms=%d" % [
		times[0], times[1] - times[0], times[2] - times[1], times[3] - times[2], times[4] - times[3]])
	_add_camera_and_light(_arg(args, "--view", "overview"))
	loading.queue_free()

	load_ms = Time.get_ticks_msec()
	print("MAP_VIEW_OK map=%s terrain=%dx%d roads=%d buildings=%d load_ms=%d" % [
		world.map_name(), cols, rows, world.road_count(), world.building_count(), load_ms])

	if "--quit-after-load" in args:
		get_tree().quit(0)
	elif "--bench" in args:
		await _bench(float(_arg(args, "--bench", "10")))
		get_tree().quit(0)
	elif "--capture" in args:
		await _capture(_arg(args, "--capture", "map_view.png"))
	else:
		# 시뮬레이션 진행·차량 표시·도구 (scripts/sim_controller.gd)
		var ctrl: Node = load("res://scripts/sim_controller.gd").new()
		ctrl.name = "SimController"
		add_child(ctrl)


## 도로 메시를 다시 만든다 (도로 추가·삭제 명령 뒤).
func rebuild_roads() -> void:
	var old := get_node_or_null("Roads")
	if old:
		remove_child(old)
		old.queue_free()
	add_child(_road_mesh())
	if street:
		street.build(world, height_at)


func _read_origin(map_dir: String, fallback: Vector2) -> Vector2:
	var txt := FileAccess.get_file_as_string(map_dir.path_join("manifest.json"))
	var m = JSON.parse_string(txt) if txt != "" else null
	if m is Dictionary and m.has("origin"):
		return Vector2(float(m["origin"]["lat"]), float(m["origin"]["lon"]))
	return fallback


func _read_focus(map_dir: String) -> Vector2:
	var m = JSON.parse_string(FileAccess.get_file_as_string(map_dir.path_join("manifest.json")))
	if m is Dictionary and m.get("focus") is Dictionary:
		return Vector2(float(m["focus"].get("x", 0.0)), float(m["focus"].get("y", 0.0)))
	return Vector2.ZERO


## 로딩 시간과 FPS 측정: 처음 시점에서 seconds/2초, 시 전체가 보이게 물러나 seconds/2초.
func _bench(seconds: float) -> void:
	var out := []
	for stage in ["start", "wide"]:
		if stage == "wide":
			var d := maxf(extent.x, extent.y)
			cam.look_at_from_position(Vector3(0, d * 0.55, d * 0.55), Vector3.ZERO, Vector3.UP)   # --view city
		for i in 10:
			await RenderingServer.frame_post_draw
		var t0 := Time.get_ticks_usec()
		var frames := 0
		while Time.get_ticks_usec() - t0 < int(seconds / 2 * 1e6):
			await RenderingServer.frame_post_draw
			frames += 1
		out.append("%s_fps=%.1f" % [stage, frames / ((Time.get_ticks_usec() - t0) / 1e6)])
	# BENCH_DIAG=1: 처음 시점에서 층(건물·가로수·지형·도로)을 하나씩 숨겨 어느 층이 무거운지 잰다
	if OS.get_environment("BENCH_DIAG") != "":
		var v: Array = VIEWS["overview"]
		var shift := Vector3(focus.x, 0, -focus.y)
		cam.look_at_from_position(v[0] + shift, v[1] + shift, Vector3.UP)
		for n in [buildings_node, street, terrain_node, get_node("Roads")]:
			n.visible = false
			for i in 10:
				await RenderingServer.frame_post_draw
			var t0 := Time.get_ticks_usec()
			var frames := 0
			while Time.get_ticks_usec() - t0 < 3000000:
				await RenderingServer.frame_post_draw
				frames += 1
			out.append("no_%s=%.1f" % [n.name, frames / 3.0])
			n.visible = true
	print("MAP_VIEW_BENCH load_ms=%d %s mem_mb=%d" % [load_ms, " ".join(out),
		Performance.get_monitor(Performance.RENDER_VIDEO_MEM_USED) / 1048576])


static func _parse_hour(t: String) -> float:
	var parts := t.split(":")
	return float(parts[0]) + (float(parts[1]) / 60.0 if parts.size() > 1 else 0.0)


func _arg(args: PackedStringArray, name: String, default: String) -> String:
	var i := args.find(name)
	return args[i + 1] if i >= 0 and i + 1 < args.size() else default


func _fail(msg: String) -> void:
	push_error(msg)
	printerr("MAP_VIEW_FAIL ", msg)
	get_tree().quit(1)


# ── 지형 ──────────────────────────────────────────────

func _load_terrain(path: String) -> bool:
	var img := Image.load_from_file(path)
	if img == null or img.is_empty():
		_fail("높이맵을 읽을 수 없음: " + path)
		return false
	cols = img.get_width()
	rows = img.get_height()
	var r: Vector2 = world.terrain_range()
	heights.resize(rows * cols)
	for y in rows:
		for x in cols:
			# Godot는 16비트 PNG를 8비트로 읽는다 → 약 (최고−최저)/255 m 단위. 표시에는 충분하다.
			heights[y * cols + x] = r.x + img.get_pixel(x, y).r * (r.y - r.x)
	return true


func _cell_center(row: int, col: int) -> Vector2:
	return Vector2(-extent.x / 2 + (col + 0.5) * res_m, extent.y / 2 - (row + 0.5) * res_m)


## 로컬 좌표 (x, y)의 지형 높이 (셀 중심 사이 쌍선형 보간).
func height_at(p: Vector2) -> float:
	var fc := clampf((p.x + extent.x / 2) / res_m - 0.5, 0, cols - 1)
	var fr := clampf((extent.y / 2 - p.y) / res_m - 0.5, 0, rows - 1)
	var c0 := int(fc)
	var r0 := int(fr)
	var c1 := mini(c0 + 1, cols - 1)
	var r1 := mini(r0 + 1, rows - 1)
	var tx := fc - c0
	var ty := fr - r0
	var top := lerpf(heights[r0 * cols + c0], heights[r0 * cols + c1], tx)
	var bottom := lerpf(heights[r1 * cols + c0], heights[r1 * cols + c1], tx)
	return lerpf(top, bottom, ty)


## 실제 표시 지형의 삼각형에서 높이를 읽는다 (큰 맵은 성긴 격자 사용).
func rendered_height_at(p: Vector2) -> float:
	if rows < 2 or cols < 2:
		return height_at(p)
	var fc := clampf((p.x + extent.x / 2) / res_m - 0.5, 0, cols - 1)
	var fr := clampf((extent.y / 2 - p.y) / res_m - 0.5, 0, rows - 1)
	var col := floori(minf(fc, cols - 2) / terrain_step) * terrain_step
	var row := floori(minf(fr, rows - 2) / terrain_step) * terrain_step
	var c1 := mini(col + terrain_step, cols - 1)
	var r1 := mini(row + terrain_step, rows - 1)
	var tx := (fc - col) / (c1 - col)
	var ty := (fr - row) / (r1 - row)
	var a := heights[row * cols + col]
	var c := heights[r1 * cols + c1]
	if tx >= ty:
		var b := heights[row * cols + c1]
		return a * (1.0 - tx) + b * (tx - ty) + c * ty
	var d := heights[r1 * cols + col]
	return a * (1.0 - ty) + c * tx + d * (ty - tx)


func _to3(p: Vector2, h: float) -> Vector3:
	return Vector3(p.x, h, -p.y)


## landcover.png의 수면 채널(B, 0~255)을 지형 격자 순서로 읽는다. 없거나 크기가 다르면 빈 배열.
func _load_water(map_dir: String) -> PackedByteArray:
	var m = JSON.parse_string(FileAccess.get_file_as_string(map_dir.path_join("manifest.json")))
	if not (m is Dictionary and m.get("landcover") is Dictionary):
		return PackedByteArray()
	var img := Image.load_from_file(map_dir.path_join(str(m["landcover"].get("file", "landcover.png"))))
	if img == null or img.get_width() != cols or img.get_height() != rows:
		return PackedByteArray()
	img.convert(Image.FORMAT_RGB8)
	var raw := img.get_data()
	var out := PackedByteArray()
	out.resize(rows * cols)
	for i in rows * cols:
		out[i] = raw[i * 3 + 2]
	return out


func _terrain_step() -> int:
	return maxi(1, ceili(sqrt(float((rows - 1) * (cols - 1)) / TERRAIN_MAX_QUADS)))


func _terrain_mesh() -> MeshInstance3D:
	var r: Vector2 = world.terrain_range()
	var st := SurfaceTool.new()
	st.begin(Mesh.PRIMITIVE_TRIANGLES)
	# 큰 맵은 step 셀마다 한 점만 써서 그린다 (표시용. 시뮬레이션은 원래 격자를 그대로 씀)
	terrain_step = _terrain_step()
	var step := terrain_step
	var rs := range(0, rows - 1, step)
	var cs := range(0, cols - 1, step)
	for row in rs:
		for col in cs:
			var r1 := mini(row + step, rows - 1)
			var c1 := mini(col + step, cols - 1)
			var quad := [Vector2i(row, col), Vector2i(row, c1), Vector2i(r1, c1), Vector2i(r1, col)]
			for k in [0, 1, 2, 0, 2, 3]:
				var rc: Vector2i = quad[k]
				var h := heights[rc.x * cols + rc.y]
				var t := inverse_lerp(r.x, r.y, h) if r.y > r.x else 0.0
				var ground := Color(0.35, 0.55, 0.3).lerp(Color(0.75, 0.68, 0.5), t)
				if not water.is_empty():
					# 수면 비율(landcover B)이 높은 셀은 물빛으로 (바다·저수지·하천)
					var w := water[rc.x * cols + rc.y] / 255.0
					ground = ground.lerp(Color(0.33, 0.52, 0.72), clampf((w - 0.2) / 0.5, 0.0, 1.0))
				st.set_color(ground)
				st.add_vertex(_to3(_cell_center(rc.x, rc.y), h))
	st.generate_normals()
	var mi := MeshInstance3D.new()
	mi.name = "Terrain"
	mi.mesh = st.commit()
	mi.material_override = _material(Color.WHITE, true)
	return mi


# ── 도로 ──────────────────────────────────────────────

func _road_vertex(p: Vector2) -> Vector3:
	return _to3(p, rendered_height_at(p) + ROAD_LIFT_M)


func _road_mesh() -> MeshInstance3D:
	var st := SurfaceTool.new()
	st.begin(Mesh.PRIMITIVE_TRIANGLES)
	st.set_normal(Vector3.UP)
	# 30 m 원본 격자에서는 20 m마다 도로 양쪽 높이를 맞춘다.
	var segment_m := res_m * 2.0 / 3.0
	var vertex_count := 0
	for e in world.road_count():
		if world.road_removed(e):
			continue
		var pts: PackedVector2Array = world.road_points(e)
		var half := maxf(world.road_lanes(e), 1) * LANE_WIDTH_M / 2
		var hw: String = world.road_highway(e).trim_suffix("_link")
		st.set_color(ROAD_COLORS.get(hw, Color(0.8, 0.8, 0.8)))
		var prev_dir := Vector2.ZERO
		var prev_left := -1
		for i in pts.size() - 1:
			var a := pts[i]
			var b := pts[i + 1]
			var length := a.distance_to(b)
			if length == 0.0:
				continue
			var dir := (b - a) / length
			var n := Vector2(-dir.y, dir.x) * half
			# 각 단면은 왼쪽, 오른쪽 순서로 정점을 올려 앞뒤 삼각형에서 재사용한다.
			var left := prev_left
			if dir != prev_dir:
				left = vertex_count
				st.add_vertex(_road_vertex(a + n))
				st.add_vertex(_road_vertex(a - n))
				vertex_count += 2
			var turn := prev_dir.cross(dir)
			if not is_zero_approx(turn):
				# 바깥쪽 도로 띠 사이에 생기는 틈만 삼각형으로 잇는다.
				st.add_vertex(_road_vertex(a))
				st.add_index(vertex_count)
				st.add_index(left + 1 if turn > 0.0 else prev_left)
				st.add_index(prev_left + 1 if turn > 0.0 else left)
				vertex_count += 1
			var steps := ceili(length / segment_m)
			for j in range(1, steps + 1):
				var p := b if j == steps else a.lerp(b, float(j) / steps)
				var next_left := vertex_count
				st.add_vertex(_road_vertex(p + n))
				st.add_vertex(_road_vertex(p - n))
				vertex_count += 2
				st.add_index(left)
				st.add_index(next_left)
				st.add_index(next_left + 1)
				st.add_index(left)
				st.add_index(next_left + 1)
				st.add_index(left + 1)
				left = next_left
			prev_dir = dir
			prev_left = left
	var mi := MeshInstance3D.new()
	mi.name = "Roads"
	mi.mesh = st.commit()
	mi.material_override = _material(Color.WHITE, true)
	return mi


# ── 건물 ──────────────────────────────────────────────

## 건물: 용도별 색·창문·지붕 (scripts/buildings.gd, shaders/building.gdshader)
func _building_mesh() -> MeshInstance3D:
	var b: RefCounted = load("res://scripts/buildings.gd").new()
	return b.build(world, height_at)


func _material(albedo: Color, vertex_color: bool) -> StandardMaterial3D:
	var m := StandardMaterial3D.new()
	m.albedo_color = albedo
	m.vertex_color_use_as_albedo = vertex_color
	m.vertex_color_is_srgb = true
	m.cull_mode = BaseMaterial3D.CULL_DISABLED
	m.roughness = 0.9
	return m


# ── 카메라·조명 ────────────────────────────────────────

func _add_camera_and_light(view: String) -> void:
	cam = Camera3D.new()
	cam.name = "Camera"
	# 시 전체(35 km)도 끝까지 보이게. 먼 평면이 멀면 가까운 평면도 조금 밀어 깊이 정밀도를 지킨다
	cam.far = maxf(6000.0, extent.length() * 1.2)
	cam.near = 0.05 if cam.far <= 6000.0 else 0.5
	cam.fov = 50
	add_child(cam)
	if view == "city":
		# 맵 전체가 한 화면에 들어오게 남쪽 위에서 내려다봄
		var d := maxf(extent.x, extent.y)
		cam.look_at_from_position(Vector3(0, d * 0.55, d * 0.55), Vector3.ZERO, Vector3.UP)
	else:
		var v: Array = VIEWS.get(view, VIEWS["overview"])
		var shift := Vector3(focus.x, 0, -focus.y)
		cam.look_at_from_position(v[0] + shift, v[1] + shift, Vector3.UP)

	# 해·하늘: 시각·계절에 따라 (scripts/sky_light.gd)
	sky = load("res://scripts/sky_light.gd").new(origin)
	sky.building_mat = buildings_node.material_override
	sky.terrain_mat = terrain_node.material_override
	sky.street = street
	add_child(sky)
	sky.set_season(season)
	sky.set_time(start_hour, sky.day_of_year)


func _capture(path: String) -> void:
	for i in 10:
		await RenderingServer.frame_post_draw
	var img := get_viewport().get_texture().get_image()
	var err := img.save_png(path)
	print("MAP_VIEW_CAPTURE %s %s" % [path, "ok" if err == OK else "error %d" % err])
	get_tree().quit(0 if err == OK else 1)
