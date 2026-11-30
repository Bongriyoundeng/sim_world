extends SceneTree

var failures := 0


func check(condition: bool, message: String) -> void:
	if not condition:
		failures += 1
		printerr("FAIL: " + message)


func _initialize() -> void:
	run_test.call_deferred()


func run_test() -> void:
	var view = load("res://scenes/map_view.tscn").instantiate()
	root.add_child(view)
	var ctrl: Node
	# The map view yields while it shows the loading notice.
	for attempt in 30:
		await process_frame
		ctrl = view.get_node_or_null("SimController")
		if ctrl != null:
			break
	if ctrl == null or view.world == null:
		printerr("FAIL: scene did not initialize controller/world")
		quit(1)
		return
	ctrl.speed_i = 0
	var hill := Vector2.ZERO
	var hill_height := -INF
	for row in range(0, view.rows, maxi(1, view.rows / 100)):
		for col in range(0, view.cols, maxi(1, view.cols / 100)):
			var p: Vector2 = view._cell_center(row, col)
			var h: float = view.height_at(p)
			if h > hill_height:
				hill = p
				hill_height = h
	ctrl.cam_target = Vector3(hill.x, 0, -hill.y)
	ctrl.cam_dist = 40.0
	ctrl.cam_pitch = 10.0
	ctrl.cam_yaw = 0.0
	ctrl._apply_camera()
	var eye: Vector3 = view.cam.global_position
	var ground: float = view.height_at(Vector2(eye.x, -eye.z))
	print("HILL point=%s height=%.2f eye_y=%.2f ground=%.2f clearance=%.2f" % [hill, hill_height, eye.y, ground, eye.y - ground])
	check(eye.y > ground, "close camera eye must remain above hill terrain")

	var half: Vector2 = view.extent / 2.0
	ctrl.cam_target = Vector3(-half.x + 10.0, 0, half.y - 10.0)
	ctrl.cam_yaw = -45.0
	ctrl.cam_pitch = 10.0
	ctrl.cam_dist = maxf(4000.0, maxf(view.extent.x, view.extent.y) * 1.1)
	ctrl._apply_camera()
	var opposite := Vector3(half.x, view.height_at(Vector2(half.x, half.y)), -half.y)
	var depth: float = -view.cam.to_local(opposite).z
	print("FAR depth=%.2f far=%.2f" % [depth, view.cam.far])
	check(depth > 0.0 and depth < view.cam.far, "opposite corner must remain inside far plane at maximum zoom")

	ctrl.cam_yaw = 0.0
	ctrl.cam_pitch = 45.0
	ctrl.cam_dist = 1000.0
	ctrl.cam_target = Vector3(half.x - 1.0, 0, 0)
	ctrl._apply_camera()
	var size := root.get_visible_rect().size
	var off_map := size * Vector2(0.8, 0.6)
	ctrl._pan_by_drag(off_map, Vector2(-30, 0))
	var edge_x: float = ctrl.cam_target.x
	check(is_equal_approx(edge_x, half.x), "off-map drag reaches the actual boundary")
	ctrl._pan_by_drag(off_map, Vector2(10, 0))
	check(ctrl.cam_target.x < edge_x, "drag reversal moves immediately inward at boundary")
	check(ctrl.pick(off_map) == null, "off-map picking stays rejected")
	await _check_drag_across_ui(ctrl, size)

	var args := OS.get_cmdline_user_args()
	var capture_index := args.find("--camera-test-capture")
	if failures == 0 and capture_index >= 0 and capture_index + 1 < args.size():
		if ctrl.toolbar.help_panel.visible:
			ctrl.toolbar.toggle_help()
		ctrl.cam_target = Vector3.ZERO
		ctrl.cam_yaw = 0.0
		ctrl.cam_pitch = 80.0
		ctrl.cam_dist = maxf(4000.0, maxf(view.extent.x, view.extent.y) * 1.1)
		ctrl._apply_camera()
		for x in [-half.x, half.x]:
			for z in [-half.y, half.y]:
				var elevation: float = view.height_at(Vector2(x, -z))
				check(view.cam.is_position_in_frustum(Vector3(x, elevation, z)), "overview fits the map corners")
		await process_frame
		await RenderingServer.frame_post_draw
		var image := root.get_texture().get_image()
		check(image != null and image.save_png(args[capture_index + 1]) == OK, "capture saved")
	if failures == 0:
		print("pyeongtaek_camera_test: PASS")
	quit(1 if failures else 0)


func _check_drag_across_ui(ctrl: Node, size: Vector2) -> void:
	ctrl.cam_target = Vector3.ZERO
	ctrl._apply_camera()
	var blocker_layer := CanvasLayer.new()
	blocker_layer.layer = 20
	root.add_child(blocker_layer)
	var blocker := Panel.new()
	blocker.position = size * Vector2(0.55, 0.4)
	blocker.size = size * Vector2(0.2, 0.2)
	blocker.mouse_filter = Control.MOUSE_FILTER_STOP
	blocker_layer.add_child(blocker)
	var start := size * Vector2(0.5, 0.5)
	var end := size * Vector2(0.65, 0.5)
	_emit_motion(start, Vector2.ZERO, 0)
	_emit_left(start, true)
	await process_frame
	var before: Vector3 = ctrl.cam_target
	_emit_motion(end, end - start, MOUSE_BUTTON_MASK_LEFT)
	await process_frame
	check(ctrl.cam_target.distance_to(before) > 1.0, "active map drag continues over UI")
	_emit_left(end, false)
	await process_frame
	var released: Vector3 = ctrl.cam_target
	_emit_motion(start, start - end, 0)
	await process_frame
	check(ctrl.cam_target.is_equal_approx(released), "releasing over UI ends camera drag")
	blocker_layer.queue_free()


func _emit_motion(position: Vector2, relative: Vector2, mask: int) -> void:
	var motion := InputEventMouseMotion.new()
	motion.position = position
	motion.global_position = position
	motion.relative = relative
	motion.button_mask = mask
	Input.parse_input_event(motion)
	Input.flush_buffered_events()


func _emit_left(position: Vector2, pressed: bool) -> void:
	var button := InputEventMouseButton.new()
	button.position = position
	button.global_position = position
	button.button_index = MOUSE_BUTTON_LEFT
	button.pressed = pressed
	Input.parse_input_event(button)
	Input.flush_buffered_events()
