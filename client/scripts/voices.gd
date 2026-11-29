extends CanvasLayer
## 시민 목소리 피드 (3단계 #81).
##
## 시뮬레이션에서 나온 사실(정책 적용 결과, 계절 보고서, 그날 교통, 만족도 항목)만 인용하는 짧은 주민 메시지를
## 화면 왼쪽에 최근 것부터 보여 준다. 도시 소식은 가상의 단골 주민이, 지역 정책은 그곳 주민이 전한다.
## 문장은 템플릿이고, 숫자는 모두 넘겨받은 값 그대로 쓴다 (ai/ 브리핑과 같은 원칙: 시뮬 통계에 있는 사실만).

const MAX_ITEMS := 5
const TONE_COLORS := {"good": "#8dff9a", "bad": "#ffaa80", "info": "#d8e4ff"}
const DAILY_HOUR := 19   # 매일 이 시각에 그날 이야기 하나
const FACTOR_PRIORITY := ["commute", "green", "heat", "flood", "tax"]
const FACTOR_SPEAKERS := {
	"commute": "하늘 · 통근 주민",
	"green": "지수 · 산책 주민",
	"heat": "영자 · 더위에 민감한 주민",
	"flood": "은서 · 물길을 살피는 주민",
	"tax": "민호 · 집주인",
}

var ctrl: Node
var world: RefCounted
var items: Array = []        # [{text, tone}]
var label: RichTextLabel
var panel: PanelContainer
var last_daily_day := -1


func setup(controller: Node) -> void:
	ctrl = controller
	world = controller.world
	panel = PanelContainer.new()
	panel.offset_left = 12
	panel.offset_top = 132
	panel.offset_right = 452
	panel.offset_bottom = 132
	panel.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(panel)
	label = RichTextLabel.new()
	label.bbcode_enabled = true
	label.fit_content = true
	label.custom_minimum_size = Vector2(430, 0)
	label.mouse_filter = Control.MOUSE_FILTER_IGNORE
	label.add_theme_font_size_override("normal_font_size", 14)
	label.add_theme_font_size_override("bold_font_size", 14)
	panel.add_child(label)
	_render()


func push(who: String, text: String, tone := "info") -> void:
	items.push_front({"who": who, "text": text, "tone": tone, "when": ctrl.top_bar_date()})
	if items.size() > MAX_ITEMS:
		items.resize(MAX_ITEMS)
	_render()


func _render() -> void:
	panel.visible = not items.is_empty()
	var t := "[b]시민 목소리[/b]"
	for it in items:
		t += "\n[color=%s]· [b]%s[/b] %s[/color]" % [TONE_COLORS.get(it["tone"], "#ffffff"), it["who"], it["text"]]
	label.text = t


## 지도 좌표 → "역 북동쪽" 같은 위치 이름 (맵 가운데 = 평택역 근처).
static func place(p: Vector2) -> String:
	if p.length() < 200.0:
		return "역 앞"
	var a := fposmod(rad_to_deg(atan2(p.y, p.x)), 360.0)
	var dirs := ["동쪽", "북동쪽", "북쪽", "북서쪽", "서쪽", "남서쪽", "남쪽", "남동쪽"]
	return "역 " + dirs[int(round(a / 45.0)) % 8]


# ── 사건별 목소리 ─────────────────────────────────────

func policy(label_: String, center: Vector2, dh: float, ds: float, cost: float) -> void:
	var who := "%s 주민" % place(center)
	if ds >= 1.0:
		push(who, "\"%s 생기니 좋네요. 여름 한낮이 %.1f°C 덜 덥다니요.\" (만족도 %+.1f)" % [label_, -dh, ds], "good")
	elif ds > 0.0:
		push(who, "\"%s, 조금 나아졌어요.\" (만족도 %+.1f)" % [label_, ds], "good")
	else:
		push(who, "\"%s에 %s나 썼는데 체감이 없네요.\" (만족도 %+.1f)" % [label_, ctrl.won(cost), ds], "bad")


func water_policy(label_: String, center: Vector2, dflood_cm: float, ds: float, cost: float) -> void:
	var who := "%s 주민" % place(center)
	if dflood_cm < -0.5:
		push(who, "\"%s 덕분에 큰비가 와도 물이 %.0f cm 덜 찬대요.\"" % [label_, -dflood_cm], "good")
	else:
		push(who, "\"%s에 %s 썼는데 여긴 원래 물이 잘 안 고여요.\" (최대 수심 %+.0f cm)" % [label_, ctrl.won(cost), dflood_cm], "info")


func tax(rate: float, ds: float) -> void:
	if ds < -0.05:
		push(FACTOR_SPEAKERS["tax"], "\"재산세가 %.2f%%라니, 부담돼요.\" (만족도 %+.1f)" % [rate * 100.0, ds], "bad")
	elif ds > 0.05:
		push(FACTOR_SPEAKERS["tax"], "\"세금이 %.2f%%로 내려 한숨 돌렸어요.\" (만족도 %+.1f)" % [rate * 100.0, ds], "good")


func road(cost: float) -> void:
	push(FACTOR_SPEAKERS["commute"], "\"새 길이 났네요. 공사비 %s가 들었대요.\"" % ctrl.won(cost), "info")


## 계절 보고서에서: 통근 변화, 침수 차단, 폭염 노출, 만족도 최저 항목과 가장 크게 변한 항목.
func season(r: Dictionary, prev) -> void:
	var c = r.get("climate")
	if c is Dictionary:
		for ev in c.get("flood_events", []):
			var f: Dictionary = ev["flood"]
			if int(f["closed_edges"]) > 0:
				push(FACTOR_SPEAKERS["flood"], "\"'%s' 때 길이 %d곳 잠겼어요. 물이 %.0f cm까지 찼어요.\"" % [
					ev["name"], int(f["closed_edges"]), float(f["max_depth_m"]) * 100.0], "bad")
		for ev in c.get("heat_events", []):
			var h: Dictionary = ev["heat"]
			if int(h["exposed_residents"]) > 0:
				push(FACTOR_SPEAKERS["heat"], "\"'%s'(최고 %.1f°C)에 우리 동네 %d명이 33°C 넘는 곳에 있었대요.\"" % [
					ev["name"], float(h["tmax_c"]), int(h["exposed_residents"])], "bad")
	if prev is Dictionary and _is_finite_number(r.get("mean_commute_s")) and _is_finite_number(prev.get("mean_commute_s")):
		var d: float = float(r["mean_commute_s"]) - float(prev["mean_commute_s"])
		if absf(d) >= 1.0:
			push(FACTOR_SPEAKERS["commute"], "\"출근길이 %.0f초 %s.\"" % [absf(d), "늘었어요" if d > 0 else "줄었어요"], "bad" if d > 0 else "good")
	var factors := _factors(r)
	var valid_keys := factors.keys().filter(func(k): return _is_factor_score(factors[k]))
	if not valid_keys.is_empty():
		var low = valid_keys.reduce(func(a, k): return k if float(factors[k]) < float(factors[a]) else a)
		var lines := {
			"green": "\"동네에 나무랑 쉴 곳이 너무 없어요.\"",
			"heat": "\"여름에 그늘이 없어서 걷기가 힘들어요.\"",
			"commute": "\"출퇴근이 너무 오래 걸려요.\"",
			"flood": "\"비만 오면 길이 잠길까 걱정이에요.\"",
			"tax": "\"세금 부담이 커요.\"",
		}
		var score := float(factors[low])
		push(FACTOR_SPEAKERS.get(low, "동네 주민"), "%s (만족도 %s 항목 %d점)" % [
			lines.get(low, ""), ctrl.season_panel.FACTOR_LABELS.get(low, low), int(round(score))],
			"bad" if score < 50.0 else "info")
	if prev is Dictionary:
		_follow_up(factors, _factors(prev))


static func _factors(report: Dictionary) -> Dictionary:
	var satisfaction = report.get("satisfaction")
	if satisfaction is Dictionary:
		var factors = satisfaction.get("factors")
		if factors is Dictionary:
			return factors
	return {}


static func _is_finite_number(value: Variant) -> bool:
	return (value is float or value is int) and is_finite(float(value))


static func _is_factor_score(value: Variant) -> bool:
	return _is_finite_number(value) and float(value) >= 0.0 and float(value) <= 100.0


func _follow_up(current: Dictionary, previous: Dictionary) -> void:
	var biggest := ""
	var biggest_delta := 0.0
	for factor in FACTOR_PRIORITY:
		var before = previous.get(factor)
		var after = current.get(factor)
		if not _is_factor_score(before) or not _is_factor_score(after):
			continue
		var delta := float(after) - float(before)
		if absf(delta) > absf(biggest_delta):
			biggest = factor
			biggest_delta = delta
	if absf(biggest_delta) < 2.0:
		return
	var rising := biggest_delta > 0.0
	push(FACTOR_SPEAKERS[biggest], "\"지난 계절보다 %s 점수가 %s.\" (%.1f → %.1f점)" % [
		ctrl.season_panel.FACTOR_LABELS[biggest], "올랐어요" if rising else "내렸어요",
		float(previous[biggest]), float(current[biggest])], "good" if rising else "bad")


## 매일 저녁 그날 교통 이야기 (게임이 진행 중일 때).
func daily_tick() -> void:
	var t: float = world.time_s()
	var d: int = world.day()
	if d == last_daily_day or fposmod(t, 86400.0) < DAILY_HOUR * 3600.0:
		return
	last_daily_day = d
	var tr = JSON.parse_string(world.traffic_json())
	if not tr is Dictionary or int(tr["arrived"]) == 0:
		return
	var m := float(tr["mean_travel_s"]) / 60.0
	push(FACTOR_SPEAKERS["commute"], "\"오늘 동네 차량 통행이 %s건 예정이었고, 지금까지 평균 %.1f분 걸렸대요.\"" % [ctrl.thousands(int(ctrl.city.get("trips", 0))), m], "good" if m < 5.0 else "info")
