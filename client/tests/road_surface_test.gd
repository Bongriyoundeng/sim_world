extends SceneTree

const MapView = preload("res://scripts/map_view.gd")
const POSEUNG := Vector2(-6507.59, -4257.38)
const RADIUS := 1600.0
const SAMPLE_DIVISIONS := 5


func _initialize() -> void:
	run_test.call_deferred()


func run_test() -> void:
	var map_dir := ProjectSettings.globalize_path("res://../maps/pyeongtaek-city").simplify_path()
	var view := MapView.new()
	view.world = ClassDB.instantiate("DongneWorld")
	if view.world == null or not view.world.load_map(map_dir):
		printerr("Could not load the Pyeongtaek map")
		view.free()
		quit(1)
		return
	view.extent = view.world.extent()
	view.res_m = view.world.terrain_resolution()
	if not view._load_terrain(map_dir.path_join(view.world.terrain_file())):
		view.free()
		quit(1)
		return
	var terrain := view._terrain_mesh()
	var started := Time.get_ticks_msec()
	var roads := view._road_mesh()
	var mesh_ms := Time.get_ticks_msec() - started
	var surface := roads.mesh.surface_get_arrays(0)
	var vertices: PackedVector3Array = surface[Mesh.ARRAY_VERTEX]
	var indices = surface[Mesh.ARRAY_INDEX]
	var indexed: bool = indices is PackedInt32Array and not indices.is_empty()
	var triangle_refs: int = indices.size() if indexed else vertices.size()
	var samples := 0
	var buried := 0
	var lowest := INF
	var stride := maxi(1, ceili(sqrt(float((view.rows - 1) * (view.cols - 1)) / MapView.TERRAIN_MAX_QUADS)))
	for i in range(0, triangle_refs, 3):
		var a := vertices[indices[i] if indexed else i]
		var b := vertices[indices[i + 1] if indexed else i + 1]
		var c := vertices[indices[i + 2] if indexed else i + 2]
		if (maxf(a.x, maxf(b.x, c.x)) < POSEUNG.x - RADIUS
			or minf(a.x, minf(b.x, c.x)) > POSEUNG.x + RADIUS
			or maxf(a.z, maxf(b.z, c.z)) < -POSEUNG.y - RADIUS
			or minf(a.z, minf(b.z, c.z)) > -POSEUNG.y + RADIUS):
			continue
		for j in SAMPLE_DIVISIONS + 1:
			for k in SAMPLE_DIVISIONS + 1 - j:
				var sample := a + (b - a) * (float(j) / SAMPLE_DIVISIONS) + (c - a) * (float(k) / SAMPLE_DIVISIONS)
				var point := Vector2(sample.x, -sample.z)
				if point.distance_squared_to(POSEUNG) > RADIUS * RADIUS:
					continue
				var clearance := sample.y - _terrain_y(view, point, stride)
				samples += 1
				lowest = minf(clearance, lowest)
				if clearance < -0.05:
					buried += 1
	var percent := float(buried) * 100.0 / maxf(samples, 1.0)
	print("POSEUNG_ROADS vertices=%d triangle_refs=%d mesh_ms=%d samples=%d buried=%d pct=%.3f lowest_m=%.3f" %
		[vertices.size(), triangle_refs, mesh_ms, samples, buried, percent, lowest])
	roads.free()
	terrain.free()
	view.free()
	var measure_only := "--measure-only" in OS.get_cmdline_user_args()
	quit(0 if samples > 100 and (measure_only or percent < 0.1) else 1)


## Independently interpolate the triangles emitted by the terrain mesh.
func _terrain_y(view: Node3D, point: Vector2, stride: int) -> float:
	var col := clampf((point.x + view.extent.x / 2.0) / view.res_m - 0.5, 0.0, view.cols - 1)
	var row := clampf((view.extent.y / 2.0 - point.y) / view.res_m - 0.5, 0.0, view.rows - 1)
	var lo_col := floori(minf(col, view.cols - 2) / stride) * stride
	var lo_row := floori(minf(row, view.rows - 2) / stride) * stride
	var hi_col := mini(lo_col + stride, view.cols - 1)
	var hi_row := mini(lo_row + stride, view.rows - 1)
	var x := (col - lo_col) / (hi_col - lo_col)
	var y := (row - lo_row) / (hi_row - lo_row)
	var a: float = view.heights[lo_row * view.cols + lo_col]
	var b: float = view.heights[lo_row * view.cols + hi_col]
	var c: float = view.heights[hi_row * view.cols + hi_col]
	var d: float = view.heights[hi_row * view.cols + lo_col]
	if x >= y:
		return a * (1.0 - x) + b * (x - y) + c * y
	return a * (1.0 - y) + c * x + d * (y - x)
