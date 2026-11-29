extends SceneTree

const Voices = preload("res://scripts/voices.gd")
const NAMES = {
	"commute": "하늘 · 통근 주민", "green": "지수 · 산책 주민",
	"heat": "영자 · 더위에 민감한 주민", "flood": "은서 · 물길을 살피는 주민",
	"tax": "민호 · 집주인",
}

class DummyController extends Node:
	var world := RefCounted.new()
	var season_panel = DummyPanel.new()
	func top_bar_date() -> String:
		return "봄"

class DummyPanel:
	var FACTOR_LABELS = {"commute": "통근", "green": "녹지", "heat": "폭염", "flood": "침수", "tax": "세금"}

var failures := 0

func check(condition: bool, message: String) -> void:
	if not condition:
		failures += 1
		printerr("FAIL: " + message)

func report(factors: Dictionary) -> Dictionary:
	return {"mean_commute_s": 100.0, "satisfaction": {"factors": factors}}

func _initialize() -> void:
	call_deferred("run_tests")

func run_tests() -> void:
	var ctrl = DummyController.new()
	root.add_child(ctrl)
	var voices = Voices.new()
	root.add_child(voices)
	voices.setup(ctrl)
	var base = {"commute": 50.0, "green": 50.0, "heat": 50.0, "flood": 50.0, "tax": 50.0}
	var changed = {"commute": 52.0, "green": 47.0, "heat": 50.0, "flood": 50.0, "tax": 50.0}
	voices.season(report(changed), report(base))
	check(voices.items[0].who == NAMES.green, "largest absolute change chooses green actor")
	check("50.0 → 47.0" in voices.items[0].text and "내렸어요" in voices.items[0].text, "falling copy uses report values")
	check(voices.items[0].tone == "bad", "falling change has bad tone")
	voices.items.clear()
	changed.green = 54.0
	voices.season(report(changed), report(base))
	check(voices.items[0].who == NAMES.green, "actor recurs across seasons")
	check("50.0 → 54.0" in voices.items[0].text and "올랐어요" in voices.items[0].text, "rising copy uses report values")
	check(voices.items[0].tone == "good", "rising change has good tone")

	var priority = ["commute", "green", "heat", "flood", "tax"]
	for i in range(priority.size()):
		var tied = {}
		for key in ["tax", "flood", "heat", "green", "commute"]:
			tied[key] = base[key]
		for j in range(i, priority.size()):
			tied[priority[j]] = 52.0
		voices.items.clear()
		voices.season(report(tied), report(base))
		check(voices.items[0].who == NAMES[priority[i]], "tie priority and threshold: " + priority[i])

	voices.items.clear()
	voices.season(report(base), null)
	check(voices.items.size() == 1, "null previous skips follow-up")
	voices.items.clear()
	voices.season(report(base), report({"green": 50.0}))
	check(voices.items.size() == 1, "incomplete previous data skips follow-up safely")
	voices.items.clear()
	var invalid_previous = {"commute": -1.0, "green": 101.0, "heat": "invalid", "flood": null}
	voices.season(report(base), report(invalid_previous))
	check(voices.items.size() == 1, "invalid, out-of-range and missing scores skip follow-up")
	voices.items.clear()
	voices.tax(0.01, -1.0)
	check(voices.items[0].who == NAMES.tax, "tax event uses recurring actor")
	var tax_change = base.duplicate()
	tax_change.tax = 47.0
	voices.season(report(tax_change), report(base))
	check(voices.items[0].who == NAMES.tax and "50.0 → 47.0" in voices.items[0].text, "tax follow-up uses same actor and scores")
	voices.items.clear()
	var small = base.duplicate()
	small.green = 51.9
	voices.season(report(small), report(base))
	check(voices.items.size() == 1, "small changes skip follow-up")
	voices.items.clear()
	for i in range(7):
		voices.push("actor", str(i))
	check(voices.items.size() == 5, "feed capped at five")
	check(voices.items[0].text == "6" and voices.items[4].text == "2", "feed retains newest five in order")
	voices.queue_free()
	ctrl.queue_free()
	if failures == 0:
		print("living_city_voices_test: PASS")
	quit(1 if failures else 0)
