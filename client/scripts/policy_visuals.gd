extends Node3D
## 정책이 지도에 남기는 모양 (3단계 #83).
##
## 게임을 시작할 때의 토지 피복(수관·투수 포장)을 기준으로 삼고, 정책으로 늘어난 셀에
##   - 가로수: 늘어난 수관 비율만큼 작은 나무(줄기 + 둥근 잎)를 셀 안에 고르게 (수관 +0.3 → 6그루)
##   - 투수성 포장: 바뀐 포장 비율만큼 진하게, 셀 위에 청록 반투명 판
## 을 그린다. 포켓 공원은 구역(공원) 색으로 이미 보인다. 값은 코어 `landcover_cells`에서 읽으므로
## 저장을 불러와도 같은 모양이 된다. 나무 크기·간격은 표시용 가정.

const TREES_PER_CANOPY := 20.0     # 수관 비율 1.0 = 20그루 (30 m 셀, 표시용)
const MIN_DELTA := 0.02

var ctrl: Node
var world: RefCounted
var base_canopy := PackedFloat32Array()
var base_permeable := PackedFloat32Array()
var trees: MultiMeshInstance3D
var paving: MeshInstance3D
var tree_count := 0
var paved_cells := 0


func setup(controller: Node) -> void:
	ctrl = controller
	world = controller.world
	name = "PolicyVisuals"
	base_canopy = world.landcover_cells("canopy")
	base_permeable = world.landcover_cells("permeable")

	var tree := _tree_mesh()
	var mm := MultiMesh.new()
	mm.transform_format = MultiMesh.TRANSFORM_3D
	mm.mesh = tree
	trees = MultiMeshInstance3D.new()
	trees.multimesh = mm
	add_child(trees)
	paving = MeshInstance3D.new()
	var mat := StandardMaterial3D.new()
	mat.vertex_color_use_as_albedo = true
	mat.transparency = BaseMaterial3D.TRANSPARENCY_ALPHA
	mat.shading_mode = BaseMaterial3D.SHADING_MODE_UNSHADED
	mat.cull_mode = BaseMaterial3D.CULL_DISABLED
	paving.material_override = mat
	add_child(paving)


## 줄기(갈색 원기둥)와 잎(초록 구)을 합친 나무 하나 (높이 약 9 m).
func _tree_mesh() -> ArrayMesh:
	var am := ArrayMesh.new()
	var trunk := CylinderMesh.new()
	trunk.top_radius = 0.35
	trunk.bottom_radius = 0.45
	trunk.height = 3.5
	var crown := SphereMesh.new()
	crown.radius = 2.8
	crown.height = 5.6
	var tm := StandardMaterial3D.new()
	tm.albedo_color = Color(0.42, 0.3, 0.2)
	var cm := StandardMaterial3D.new()
	cm.albedo_color = Color(0.2, 0.62, 0.25)
	for part in [[trunk, Transform3D(Basis(), Vector3(0, 1.75, 0)), tm], [crown, Transform3D(Basis(), Vector3(0, 5.8, 0)), cm]]:
		var st := SurfaceTool.new()
		st.append_from(part[0], 0, part[1])
		st.set_material(part[2])
		st.commit(am)
	return am


## 정책 적용·불러오기 뒤에 부른다.
func rebuild() -> void:
	var canopy: PackedFloat32Array = world.landcover_cells("canopy")
	var perm: PackedFloat32Array = world.landcover_cells("permeable")
	var size: Vector2i = world.grid_size()
	var res: float = ctrl.view.res_m
	var xforms := []
	var st := SurfaceTool.new()
	st.begin(Mesh.PRIMITIVE_TRIANGLES)
	paved_cells = 0
	for r in size.x:
		for c in size.y:
			var i := r * size.y + c
			var center: Vector2 = ctrl.view._cell_center(r, c)
			if i < canopy.size() and i < base_canopy.size():
				var d := canopy[i] - base_canopy[i]
				if d > MIN_DELTA:
					var n := maxi(1, int(round(d * TREES_PER_CANOPY)))
					var k := int(ceil(sqrt(float(n))))
					for t in n:
						# 셀 안 k×k 격자에 결정적으로 흩뿌림 (셀 번호로 정한 작은 어긋남)
						var gx := (t % k + 0.5) / k - 0.5
						var gy := (t / k + 0.5) / k - 0.5
						var jx := (float((i * 73 + t * 37) % 11) / 11.0 - 0.5) * 0.25 / k
						var jy := (float((i * 31 + t * 53) % 13) / 13.0 - 0.5) * 0.25 / k
						var p := center + Vector2(gx + jx, gy + jy) * res * 0.9
						var s := 0.85 + 0.3 * float((i + t * 7) % 5) / 4.0
						xforms.append(Transform3D(Basis().scaled(Vector3(s, s, s)), Vector3(p.x, ctrl.view.height_at(p), -p.y)))
			if i < perm.size() and i < base_permeable.size():
				var dp := perm[i] - base_permeable[i]
				if dp > MIN_DELTA:
					paved_cells += 1
					var h: float = ctrl.view.height_at(center) + 0.9
					var half := res / 2 - 1.0
					st.set_color(Color(0.15, 0.75, 0.8, clampf(0.25 + dp, 0.3, 0.7)))
					var q := [Vector3(center.x - half, h, -(center.y + half)), Vector3(center.x + half, h, -(center.y + half)),
						Vector3(center.x + half, h, -(center.y - half)), Vector3(center.x - half, h, -(center.y - half))]
					for v in [0, 1, 2, 0, 2, 3]:
						st.add_vertex(q[v])
	var mm := trees.multimesh
	mm.instance_count = xforms.size()
	for t in xforms.size():
		mm.set_instance_transform(t, xforms[t])
	tree_count = xforms.size()
	paving.mesh = st.commit() if paved_cells > 0 else null
