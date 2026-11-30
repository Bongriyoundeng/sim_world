extends SceneTree

const Buildings = preload("res://scripts/buildings.gd")


class Footprints extends RefCounted:
	var centers: Array[Vector2] = [
		Vector2(-80.1, -80), Vector2(-0.2, -80), Vector2(79.7, -80),
		Vector2(200, 200), Vector2(280, 200), Vector2(0, 0),
	]

	func building_count() -> int:
		return centers.size()

	func building_kind(i: int) -> String:
		return "garage" if i == 5 else "apartments"

	func building_footprint(i: int) -> PackedVector2Array:
		return PackedVector2Array([centers[i]])


func _initialize() -> void:
	# Chain across negative and positive cells. At exactly 80 m, keep two complexes.
	var expected := {0: 101, 1: 102, 2: 103, 3: 101, 4: 101}
	var actual: Dictionary = Buildings.new()._apartment_numbers(Footprints.new())
	if actual != expected:
		printerr("Apartment grouping differs: ", actual)
		quit(1)
		return
	print("APARTMENT_GROUPS_OK")
	quit()
