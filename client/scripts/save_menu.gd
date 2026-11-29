extends CanvasLayer
## 시작 메뉴·일시정지 메뉴·저장/불러오기 (3단계 #84).
##
## 저장 = 명령 기록 재생 방식. 게임 중 플레이어가 한 일(명령·계절 진행·출퇴근·무작위 차량)을 그 틱과 함께
## 기록하고, 불러올 때 새 동네에서 같은 틱에 같은 일을 다시 한다. 코어가 결정론적이라 같은 상태가 되며,
## 저장할 때의 상태 해시(`state_hash`)와 비교해 확인한다.
## 살아 있는 동네(#77)의 하루 통행은 자정 틱에 예약되므로 재생도 자정마다 멈춰 같은 순서로 예약한다.
##
## 파일: user://saves/<슬롯>.json  (Windows: %APPDATA%/Godot/app_userdata/<프로젝트>/saves)

const SAVE_DIR := "user://saves"
var slot := "slot1"          # 셀프테스트는 다른 슬롯을 써서 플레이 저장을 덮지 않는다
const VERSION := 1
const DAY_TICKS := 864000

var ctrl: Node
var world: RefCounted
var actions: Array = []        # [{t, a, …}] 이번 게임에서 한 일
var start_tick := 0
var replaying := false
var menu: PanelContainer
var title: Label
var note: Label
var buttons: VBoxContainer
var continue_button: Button
var resume_speed := 4
var is_start_menu := false
var last_replay_ok := false


func setup(controller: Node) -> void:
	ctrl = controller
	world = controller.world
	var dim := ColorRect.new()
	dim.name = "Dim"
	dim.color = Color(0, 0, 0, 0.45)
	dim.anchor_right = 1.0
	dim.anchor_bottom = 1.0
	dim.mouse_filter = Control.MOUSE_FILTER_STOP
	add_child(dim)
	menu = PanelContainer.new()
	menu.anchor_left = 0.5
	menu.anchor_right = 0.5
	menu.anchor_top = 0.5
	menu.anchor_bottom = 0.5
	menu.grow_horizontal = Control.GROW_DIRECTION_BOTH
	menu.grow_vertical = Control.GROW_DIRECTION_BOTH
	menu.custom_minimum_size = Vector2(380, 0)
	add_child(menu)
	var box := VBoxContainer.new()
	box.add_theme_constant_override("separation", 10)
	menu.add_child(box)
	title = Label.new()
	title.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	title.add_theme_font_size_override("font_size", 26)
	box.add_child(title)
	note = Label.new()
	note.horizontal_alignment = HORIZONTAL_ALIGNMENT_CENTER
	note.autowrap_mode = TextServer.AUTOWRAP_WORD_SMART
	note.add_theme_font_size_override("font_size", 15)
	box.add_child(note)
	buttons = VBoxContainer.new()
	buttons.add_theme_constant_override("separation", 6)
	box.add_child(buttons)
	_hide()


func _btn(text: String, cb: Callable) -> Button:
	var b := Button.new()
	b.text = text
	b.focus_mode = Control.FOCUS_NONE
	b.add_theme_font_size_override("font_size", 18)
	b.custom_minimum_size = Vector2(0, 40)
	b.pressed.connect(cb)
	buttons.add_child(b)
	return b


func _clear() -> void:
	for c in buttons.get_children():
		c.queue_free()


func _show() -> void:
	visible = true


func _hide() -> void:
	visible = false


func is_open() -> bool:
	return visible


# ── 메뉴 ─────────────────────────────────────────────

func open_start_menu() -> void:
	is_start_menu = true
	resume_speed = ctrl.speed_i if ctrl.speed_i > 0 else 4
	ctrl.speed_i = 0
	_clear()
	title.text = "우리 동네 — %s" % _map_title()
	note.text = "실제 동네의 주민이 날마다 움직입니다. 정책을 바꾸고 계절을 넘기며 시민 만족도·예산·기후 안전을 지켜 보세요."
	_btn("새 게임", _new_game)
	continue_button = _btn("이어하기", load_game)
	var info := save_info()
	continue_button.disabled = info.is_empty()
	if not info.is_empty():
		continue_button.text = "이어하기 (%s)" % info
	_btn("종료", func(): get_tree().quit())
	_show()


func toggle_pause_menu() -> void:
	if visible:
		_resume()
		return
	is_start_menu = false
	resume_speed = ctrl.speed_i if ctrl.speed_i > 0 else 4
	ctrl.speed_i = 0
	_clear()
	title.text = "일시정지"
	note.text = "Esc로 돌아가기"
	_btn("계속하기", _resume)
	_btn("저장하기", func():
		var r := save_game()
		note.text = r)
	var lb := _btn("불러오기", load_game)
	lb.disabled = save_info().is_empty()
	_btn("새 게임", restart)
	_btn("종료", func(): get_tree().quit())
	_show()


func _resume() -> void:
	ctrl.speed_i = resume_speed
	_hide()


func _new_game() -> void:
	_resume()
	ctrl.message = "새 게임: %s, 예산 %s" % [_map_title(), ctrl.won(world.cash())]


func restart() -> void:
	if Engine.has_meta("dongne_load"):
		Engine.remove_meta("dongne_load")
	get_tree().reload_current_scene.call_deferred()


func _map_title() -> String:
	var n: String = world.map_name()
	return "평택역 원도심" if n.contains("pyeongtaek") else n


# ── 기록 ─────────────────────────────────────────────

## 플레이어가 한 일을 지금 틱과 함께 기록한다 (재생 중에는 기록하지 않음).
func log_action(a: Dictionary) -> void:
	if replaying:
		return
	a["t"] = world.tick()
	a["h"] = world.state_hash()   # 재생 중 어긋난 곳을 찾을 수 있게 그 직전 상태 해시
	actions.append(a)


func mark_start() -> void:
	start_tick = world.tick()


# ── 저장 ─────────────────────────────────────────────

func save_path() -> String:
	return SAVE_DIR.path_join(slot + ".json")


func save_game() -> String:
	DirAccess.make_dir_recursive_absolute(SAVE_DIR)
	var data := {
		"version": VERSION,
		"map": world.map_name(),
		"start_tick": start_tick,
		"tick": world.tick(),
		"day": world.day(),
		"state_hash": world.state_hash(),
		"saved_at": Time.get_datetime_string_from_system(false, true),
		"summary": "%s · 예산 %s" % [ctrl.top_bar_date(), ctrl.won(world.cash())],
		"actions": actions,
		"snapshot": slot + ".sav",
		"client": client_state(),
	}
	# 코어 상태 스냅샷 (#94): 불러오기는 이것을 바로 복원하고, 없으면 행동 기록을 재생한다
	var bf := FileAccess.open(SAVE_DIR.path_join(slot + ".sav"), FileAccess.WRITE)
	if bf == null:
		return "저장 실패: %s" % error_string(FileAccess.get_open_error())
	bf.store_buffer(world.save_bytes())
	bf.close()
	var f := FileAccess.open(save_path(), FileAccess.WRITE)
	if f == null:
		return "저장 실패: %s" % error_string(FileAccess.get_open_error())
	f.store_string(JSON.stringify(data, " "))
	f.close()
	ctrl.message = "저장함: %s (%s)" % [data["summary"], ProjectSettings.globalize_path(save_path())]
	return "저장했습니다: %s" % data["summary"]


func _read_save() -> Dictionary:
	if not FileAccess.file_exists(save_path()):
		return {}
	var d = JSON.parse_string(FileAccess.get_file_as_string(save_path()))
	return d if d is Dictionary and int(d.get("version", 0)) == VERSION else {}


## 저장 요약 ("2026년 여름 3일 · 예산 …, 11-29 20:15"), 없으면 "".
func save_info() -> String:
	var d := _read_save()
	if d.is_empty():
		return ""
	return "%s, %s" % [d.get("summary", ""), str(d.get("saved_at", "")).substr(5, 11)]


# ── 불러오기 ─────────────────────────────────────────

## 장면을 새로 불러 깨끗한 동네에서 재생한다 (재생은 `replay_pending`에서).
func load_game() -> void:
	var d := _read_save()
	if d.is_empty():
		note.text = "저장 파일이 없습니다."
		return
	Engine.set_meta("dongne_load", d)
	get_tree().reload_current_scene.call_deferred()


## 장면을 새로 연 직후 컨트롤러가 부른다. 불러올 저장이 있으면 재생하고 true.
func replay_pending() -> bool:
	if not Engine.has_meta("dongne_load"):
		return false
	var d: Dictionary = Engine.get_meta("dongne_load")
	Engine.remove_meta("dongne_load")
	var t0 := Time.get_ticks_msec()
	var how := "스냅샷"
	var ok := false
	var snap := SAVE_DIR.path_join(String(d.get("snapshot", "")))
	if d.has("snapshot") and FileAccess.file_exists(snap) and not "--force-replay" in OS.get_cmdline_user_args():
		ok = restore(d, FileAccess.get_file_as_bytes(snap))
	else:
		how = "재생"
		ok = replay(d)
	last_replay_ok = ok
	ctrl.message = "불러옴(%s): %s (%.1f초, 상태 %s)" % [how, d.get("summary", ""), (Time.get_ticks_msec() - t0) / 1000.0,
		"일치" if ok else "불일치 — 저장 뒤 코어가 바뀌었을 수 있음"]
	print("LOAD_REPLAY ", "MATCH" if ok else "MISMATCH", " ", world.state_hash(), " ", d.get("state_hash", ""))
	return true


## 화면 쪽 상태 (계절 보고서, 목표, 오늘 주민 수요 요약, 시민 목소리). 스냅샷과 함께 저장한다.
func client_state() -> Dictionary:
	return {
		"reports": ctrl.season_panel.reports,
		"goals": {"goals": ctrl.goals.goals, "done": ctrl.goals.done, "tried": ctrl.goals.tried,
			"last_result": ctrl.goals.last_result},
		"city": ctrl.city,
		"living_day": ctrl.living_day,
		"voices": ctrl.voices.items,
	}


## 코어 스냅샷을 덮어쓰고 화면 쪽 상태를 되살린다. 해시가 저장 때와 같으면 true.
func restore(d: Dictionary, bytes: PackedByteArray) -> bool:
	if not world.load_bytes(bytes):
		push_warning("스냅샷 복원 실패: %s — 행동 기록을 재생합니다" % world.last_error())
		return replay(d)
	var c: Dictionary = d.get("client", {})
	ctrl.season_panel.reports = c.get("reports", [])
	var g: Dictionary = c.get("goals", {})
	ctrl.goals.goals = g.get("goals", [])
	ctrl.goals.done = int(g.get("done", 0))
	ctrl.goals.tried = int(g.get("tried", 0))
	ctrl.goals.last_result = String(g.get("last_result", ""))
	ctrl.city = c.get("city", ctrl.city)
	ctrl.living_day = int(c.get("living_day", world.day()))
	ctrl.voices.items = c.get("voices", [])
	ctrl.voices._render()
	actions = d.get("actions", [])
	ctrl.after_jump()
	ctrl.rebuild_zones()
	ctrl.view.rebuild_roads()
	ctrl.season_panel._refresh_panel()
	ctrl.season_panel.refresh_satisfaction()
	ctrl.policy_visuals.rebuild()
	ctrl.policy_panel.tax_rate = world.tax_rate()
	ctrl.policy_panel._refresh_tax()
	ctrl.goals.render()
	return world.state_hash() == String(d.get("state_hash", ""))


## 저장 데이터를 지금 동네에 재생한다. 끝 상태 해시가 저장 때와 같으면 true.
func replay(d: Dictionary) -> bool:
	replaying = true
	actions = []
	for a in d.get("actions", []):
		_step_to(int(a["t"]))
		if a.has("h") and world.state_hash() != a["h"]:
			push_warning("재생 어긋남: 틱 %d 행동 %s 전 해시 %s ≠ 저장 %s" % [int(a["t"]), a["a"], world.state_hash(), a["h"]])
		match String(a["a"]):
			"cmd": ctrl.submit(_ints(a["c"]))
			"season": ctrl.season_panel.run_season()
			"commute": ctrl.make_commute()
			"random": world.add_random_trips(int(a["n"]), int(a["seed"]), float(a["w"]))
		actions.append(a)
	_step_to(int(d["tick"]))
	ctrl.after_jump()
	ctrl.season_panel.refresh_satisfaction()
	ctrl.policy_visuals.rebuild()
	replaying = false
	return world.state_hash() == String(d.get("state_hash", ""))


## 자정마다 멈춰 그날 주민 통행을 예약하면서 틱 `t`까지 진행 (게임 중 진행과 같은 순서).
func _step_to(t: int) -> void:
	while world.tick() < t:
		var next_mid := (int(world.day()) + 1) * DAY_TICKS
		var stop := mini(t, next_mid)
		# 진행 단위는 결과에 영향이 없다 (core/crates/sim/tests/step_granularity.rs)
		world.step(stop - world.tick())
		if ctrl.living and world.day() != ctrl.living_day:
			ctrl._schedule_day()


## JSON을 읽으면 정수가 실수(2 → 2.0)가 되어 코어가 차선 수 같은 정수 칸을 거부한다. 소수 없는 실수를 정수로 되돌린다.
static func _ints(v):
	if v is Dictionary:
		var out := {}
		for k in v:
			out[k] = _ints(v[k])
		return out
	if v is Array:
		return v.map(_ints)
	if v is float and is_finite(v) and v == floorf(v) and absf(v) < 1e15:
		return int(v)
	return v
