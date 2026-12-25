class_name Star
extends Area2D

signal touched

var speed: float = 300.0


func _init() -> void:
	var shape: CollisionShape2D = CollisionShape2D.new()
	shape.shape = CircleShape2D.new()
	shape.shape.radius = 45
	add_child(shape)


func _input_event(_viewport: Viewport, event: InputEvent, _shape: int) -> void:
	if event is InputEventMouseButton and event.pressed:
		touched.emit()
		queue_free()


func _physics_process(delta: float) -> void:
	position.y += speed * delta
	if position.y > 1010:
		queue_free()


func _draw() -> void:
	draw_circle(Vector2.ZERO, 45, Color(1, 0.8, 0.3))
