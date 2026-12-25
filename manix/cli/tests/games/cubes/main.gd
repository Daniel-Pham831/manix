extends Node3D
## A 3D scene for the tests of `manix play`: sky, shadow, fog, glow, glass, particles and physics.

var hits: Dictionary[String, int] = {}


func _ready() -> void:
	for body: Node in [$Cube, $HiddenCube, $Glass]:
		body.input_event.connect(_on_input.bind(str(body.name)))


func _process(delta: float) -> void:
	$Cube.rotate_y(delta)


func _on_input(_camera: Node, event: InputEvent, _at: Vector3, _normal: Vector3, _shape: int, id: String) -> void:
	if event is InputEventMouseButton and event.pressed:
		hits[id] = hits.get(id, 0) + 1
		$Hud/Hits.text = "Hits %d" % hits.values().reduce(func(a: int, b: int) -> int: return a + b)


func manix_state() -> Dictionary:
	return {"cube": hits.get("Cube", 0), "glass": hits.get("Glass", 0), "ball_y": $Ball.position.y}
