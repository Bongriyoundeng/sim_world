extends CanvasLayer
## 계절 목표와 보상 (3단계 #85).
##
## 계절마다 목표 두 개를 정한다 (기준값은 목표를 정할 때의 시민 만족도 계산값):
##   1. 시민 만족도 +2점 — 보상 5억 원
##   2. 그 계절에 맞는 만족도 항목 +5점 (여름 더위, 그 밖에는 녹지) — 보상 3억 원
## 계절 진행 보고서의 만족도로 판정하고, 달성하면 코어 `grant` 명령으로 예산에 보상을 더한다
## (명령이라 저장 기록에 남고 불러오기 때 그대로 재생된다). 목표 폭과 보상 금액은 가정이다.
## 근거: 장르 조사 — 진행감은 활동으로 쌓이는 점수와 단계별 보상 (docs/design/phase3-backlog.md)

const SAT_STEP := 2.0
const FACTOR_STEP := 5.0
const SAT_REWARD := 500_000_000.0
const FACTOR_REWARD := 300_000_000.0
const SEASON_NAMES := ["봄", "여름", "가을", "겨울"]

var ctrl: Node
var world: RefCounted
var goals: Array = []          # [{kind, factor, label, base, target, reward}]
var done := 0
var tried := 0
var last_result := ""
var label: RichTextLabel


func setup(controller: Node) -> void:
	ctrl = controller
	world = controller.world
	var panel := PanelContainer.new()
	panel.anchor_left = 1.0
	panel.anchor_right = 1.0
	panel.offset_left = -440
	panel.offset_right = -12
	panel.offset_top = 48
	panel.mouse_filter = Control.MOUSE_FILTER_IGNORE
	add_child(panel)
	label = RichTextLabel.new()
	label.bbcode_enabled = true
	label.fit_content = true
	label.custom_minimum_size = Vector2(416, 0)
	label.mouse_filter = Control.MOUSE_FILTER_IGNORE
	label.add_theme_font_size_override("normal_font_size", 14)
	label.add_theme_font_size_override("bold_font_size", 15)
	panel.add_child(label)


## 이번 계절 목표를 정한다. 계절 진행 직후에는 방금 계절 보고서의 만족도(`from_report`)를 기준으로,
## 게임 시작 때는 지금 계산한 만족도를 기준으로 한다.
func new_season_goals(from_report := {}) -> void:
	var sat: Dictionary = from_report
	if sat.is_empty():
		ctrl.season_panel.refresh_satisfaction()
		sat = ctrl.season_panel.sat
	goals = []
	if sat.is_empty() or float(sat.get("residents", 0.0)) <= 0.0:
		render()
		return
	var season: int = ctrl.season_panel.reports.size() % 4
	var mean := float(sat["mean"])
	goals.append({"kind": "mean", "factor": "", "label": "시민 만족도", "base": mean,
		"target": minf(mean + SAT_STEP, 100.0), "reward": SAT_REWARD})
	var f := "heat" if season == 1 else "green"
	var fb := float(sat["factors"][f])
	goals.append({"kind": "factor", "factor": f, "label": "만족도 %s 점수" % ctrl.season_panel.FACTOR_LABELS[f],
		"base": fb, "target": minf(fb + FACTOR_STEP, 100.0), "reward": FACTOR_REWARD})
	render()


## 화면에 보이는 소수 첫째 자리 기준으로 판정 (19.47이 "19.5 (목표 19.5) 실패"로 보이지 않게).
static func met(v: float, g: Dictionary) -> bool:
	return snappedf(v, 0.1) >= snappedf(float(g["target"]), 0.1) - 1e-6


func _value(g: Dictionary, sat: Dictionary) -> float:
	if sat.is_empty():
		return 0.0
	return float(sat["mean"]) if g["kind"] == "mean" else float(sat["factors"][g["factor"]])


## 계절 진행 직후: 보고서의 만족도로 판정하고 보상, 다음 계절 목표.
## 불러오기 재생 중에는 보상 명령을 내지 않는다 (기록된 `grant` 명령이 이어서 재생된다).
func evaluate(r: Dictionary) -> void:
	var sat: Dictionary = r.get("satisfaction", {})
	var season_name: String = SEASON_NAMES[(ctrl.season_panel.reports.size() - 1) % 4]
	var lines := []
	for g in goals:
		tried += 1
		var v := _value(g, sat)
		if met(v, g):
			done += 1
			lines.append("[color=#8dff9a]✓ %s %.1f (목표 %.1f) +%s[/color]" % [g["label"], v, g["target"], ctrl.won(g["reward"])])
			if not ctrl.save_menu.replaying:
				ctrl.submit({"type": "grant", "amount": g["reward"],
					"reason": "%s 목표 달성: %s %.1f → %.1f" % [season_name, g["label"], g["base"], v]})
			if ctrl.voices:
				ctrl.voices.push("구청", "\"%s 목표 '%s' 달성! 보상 %s를 예산에 넣었습니다.\"" % [season_name, g["label"], ctrl.won(g["reward"])], "good")
		else:
			lines.append("[color=#ffaa80]✗ %s %.1f (목표 %.1f)[/color]" % [g["label"], v, g["target"]])
	last_result = "%s 결과: " % season_name + "  ".join(lines) if not lines.is_empty() else ""
	new_season_goals(sat)


## 패널 다시 그리기 (지금 만족도로 진행 상황 표시).
func render() -> void:
	var sat: Dictionary = ctrl.season_panel.sat if ctrl.season_panel else {}
	var season: int = ctrl.season_panel.reports.size() % 4 if ctrl.season_panel else 0
	var t := "[b]%s 목표[/b]  [color=#aaaaaa]달성 %d / %d · 계절 진행(N)으로 판정[/color]" % [SEASON_NAMES[season], done, tried]
	for g in goals:
		var v := _value(g, sat)
		var ok := met(v, g)
		t += "\n%s %s %.1f → [b]%.1f[/b]  지금 %.1f  [color=#aaaaaa]보상 %s[/color]" % [
			"[color=#8dff9a]●[/color]" if ok else "○", g["label"], g["base"], g["target"], v, ctrl.won(g["reward"])]
	if goals.is_empty():
		t += "\n[color=#aaaaaa]주민 정보를 기다리는 중[/color]"
	if last_result != "":
		t += "\n" + last_result
	label.text = t
