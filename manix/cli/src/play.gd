extends SceneTree
## The part of `manix play` that runs inside the game. The command starts the engine with
## `--script` pointing here, so a game needs no manix file, and nothing of this is ever exported.
##
## Commands arrive over the engine's own debugger connection. Between two commands the whole game
## stands still, so the time an agent spends thinking never changes the result.
##
## It knows a game only by its nodes, so the game can be written in any language. A node in the
## group `manix` may have any of these methods:
##   manix_state() -> Dictionary        values that `get`, `expect` and `until` can read
##   manix_seed(seed: int)              restart the game's own random streams
##   manix_game_<name>(args: Array)     the command `game.<name>`
##   manix_camera(zoom: float, at: Vector2) and manix_hud(shown: bool), to replace the built-in way
## `game.<name>` may return a signal to wait for, {"fail": "why"}, or {"tap": node} to have that
## node touched for real. Nodes in the group `manix_hud` are what `hud hide` hides.

const IDLE_LIMIT_MS := 120_000 # an abandoned game ends itself
const HOLD_FRAMES := 4
const PERF := {
	"perf.draw_calls": Performance.RENDER_TOTAL_DRAW_CALLS_IN_FRAME,
	"perf.nodes": Performance.OBJECT_NODE_COUNT,
	"perf.orphans": Performance.OBJECT_ORPHAN_NODE_COUNT,
	"perf.memory_mb": Performance.MEMORY_STATIC,
}

var _setup: Dictionary = JSON.parse_string(OS.get_environment("MANIX_PLAY"))
var _restore: Dictionary = {}
var _queue: Array[Array] = []
var _busy: bool = false
var _reply: Array = []
var _heard: int = 0
var _bye: bool = false
var _camera2: Camera2D
var _camera3: Camera3D
var _game_camera: Node
var _view: Vector3 = Vector3.ZERO # zoom, x, y


func _init() -> void:
	OS.low_processor_usage_mode = false # it would skip frames in which nothing moves
	# A movie takes its size from these settings, not from the window. With stretch mode
	# "viewport" they are also the size of the game, so they are put back before the game opens.
	var stretched: bool = ProjectSettings.get_setting("display/window/stretch/mode") == "viewport"
	for i: int in 2:
		var side: String = ["width", "height"][i]
		var key: String = "display/window/size/" + ("viewport_" + side if stretched else "window_" + side + "_override")
		if OS.has_feature("movie"):
			_restore[key] = ProjectSettings.get_setting(key)
			ProjectSettings.set_setting(key, int(_setup["size"][i]))
	EngineDebugger.register_message_capture("manix", _on_message)


func _initialize() -> void:
	for key: String in _restore:
		ProjectSettings.set_setting(key, _restore[key])
	if ProjectSettings.get_setting("display/window/stretch/mode") == "viewport" and _restore:
		var keys: Array = _restore.values()
		root.content_scale_size = Vector2i(int(keys[0]), int(keys[1]))
	EngineDebugger.send_message("manix:hello", [JSON.stringify({
		"display": DisplayServer.get_name(),
		"audio": AudioServer.get_driver_name(),
		"width": DisplayServer.window_get_size().x,
		"height": DisplayServer.window_get_size().y,
		"renderer": RenderingServer.get_current_rendering_method(),
		"driver": RenderingServer.get_current_rendering_driver_name(),
	})])
	_heard = Time.get_ticks_msec()
	var path: String = _setup["scene"]
	if path.is_empty():
		path = str(ProjectSettings.get_setting_with_override("application/run/main_scene"))
	var scene: PackedScene = load(path) as PackedScene
	var first: Node = scene.instantiate() if scene else null
	if first:
		root.add_child(first)
		current_scene = first
	else:
		push_error("the scene %s does not open" % path)


func _finalize() -> void:
	EngineDebugger.unregister_message_capture("manix")


func _on_message(message: String, data: Array) -> bool:
	_heard = Time.get_ticks_msec()
	match message:
		"do": _queue.append(data)
		"bye": _bye = true
		"alive": pass
		_: return false
	return true


func _process(_delta: float) -> bool:
	_follow()
	if _busy and Engine.get_process_frames() % 30 == 0:
		EngineDebugger.send_message("manix:alive", [Engine.get_process_frames()])
	while not _busy:
		if _reply:
			# Sent only now, so that errors of the frames it waited for come before it.
			var out: Variant = _reply[1]
			var failed: bool = out is Dictionary and (out as Dictionary).has("fail")
			var answer: Dictionary = {"frame": Engine.get_process_frames()}
			answer["fail" if failed else "value"] = out["fail"] if failed else out
			EngineDebugger.send_message("manix:done", [_reply[0], JSON.stringify(answer)])
			_reply = []
		if _bye: # only now does the other side have the last reply
			quit(0)
			return false
		if _queue:
			_run(_queue.pop_front())
			continue
		for i: int in 2048:
			EngineDebugger.line_poll() # looks at the connection once every 2048 calls
		OS.delay_usec(200)
		if Time.get_ticks_msec() - _heard > IDLE_LIMIT_MS:
			quit(3)
			return false
	return false


func _run(message: Array) -> void:
	_busy = true
	var out: Variant = await _do(message.slice(1))
	_reply = [message[0], out]
	_busy = false


func _do(a: Array) -> Variant:
	match a[0]:
		"state": return _state()
		"get": return _read(a[1])
		"until": return await _until(a[1], a[2], a[3], a[4])
		"step": await _frames(a[1])
		"tap": return await tap(a[1])
		"touch":
			var at: Vector2 = root.get_final_transform() * Vector2(a[1], a[2])
			_touch(at, true)
			await _frames(HOLD_FRAMES)
			_touch(at, false)
			await _frames(2)
		"drag": await _drag(Vector2(a[1], a[2]), Vector2(a[3], a[4]), a[5])
		"seed": return _seed(a[1])
		"shot": return await _shot(a[1])
		"camera": return await _move_camera(a[1], Vector2(a[2], a[3]), a[4])
		"camera_reset": _drop_camera()
		"hud": return _hud(a[1])
		"game": return await _game(a[1], a[2])
	return true


func _frames(count: int) -> void:
	for i: int in count:
		await process_frame


func _fail(text: String) -> Dictionary:
	return {"fail": text}


func _missing(text: String) -> Dictionary:
	return {"fail": text, "missing": true}


# ---- what the game offers ----

func _hooks(method: String) -> Array[Node]:
	return get_nodes_in_group("manix").filter(func(n: Node) -> bool: return n.has_method(method))


func _probes() -> Dictionary:
	var all: Dictionary = {}
	for hook: Node in _hooks("manix_state"):
		var state: Variant = hook.call("manix_state")
		if not state is Dictionary:
			return _fail("manix_state of %s gave %s, not a Dictionary" % [hook.get_path(), state])
		for key: Variant in state:
			if all.has(str(key)):
				return _fail("two nodes give the value '%s'. One is %s" % [key, hook.get_path()])
			all[str(key)] = state[key]
	return all


func _read(id: String) -> Variant:
	if PERF.has(id):
		var number: float = Performance.get_monitor(PERF[id])
		return snappedf(number / 1048576.0, 0.1) if id == "perf.memory_mb" else int(number)
	if id.begins_with("/"):
		var node: Node = root.get_node_or_null(id.get_slice(":", 0))
		var property: String = id.get_slice(":", 1)
		if node == null:
			return _missing("no node %s" % id.get_slice(":", 0))
		if not property in node:
			return _missing("%s has no property '%s'" % [node.get_path(), property])
		return node.get(property)
	var probes: Dictionary = _probes()
	if probes.has(id) or probes.has("fail"):
		return probes.get(id, probes)
	return _missing("no value '%s'. Known: %s, or /root/Node:property" % [id, ", ".join(probes.keys() + PERF.keys())])


func _until(id: String, op: String, want: String, limit: int) -> Variant:
	var value: Variant
	var last: Array = []
	for i: int in limit + 1:
		value = _read(id)
		var failed: bool = value is Dictionary and value.has("fail")
		if failed and (limit == 0 or not value.has("missing")):
			return value
		if failed and i == limit:
			var story: String = "is gone after %d frames, it was %s" % [limit, last[0]] if last else "never appeared in %d frames" % limit
			return _fail("%s %s: %s" % [id, story, value["fail"]])
		if not failed:
			var same: Variant = _compare(value, op, want)
			if same is Dictionary:
				return _fail("%s is %s, %s" % [id, value, same["fail"]])
			if same:
				return value
			last = [value]
		if i < limit:
			await process_frame
	return _fail("%s is %s%s, expected %s %s" % [id, value, " after %d frames" % limit if limit else "", op, want])


## Never says yes to things that cannot be compared: that would be a false pass.
func _compare(value: Variant, op: String, want: String) -> Variant:
	if value is int or value is float:
		if not want.is_valid_float() or not is_finite(value):
			return _fail("which cannot be compared with %s" % want)
		var b: float = want.to_float()
		var same: bool = value == want.to_int() if value is int and want.is_valid_int() else is_equal_approx(value, b)
		match op:
			"==": return same
			"!=": return not same
			">": return value > b and not same
			">=": return value > b or same
			"<": return value < b and not same
			"<=": return value < b or same
	if value is bool and not want in ["true", "false"]:
		return _fail("which cannot be compared with %s" % want)
	match op:
		"==": return str(value) == want
		"!=": return str(value) != want
	return _fail("which has no order, so only == and != work")


func _state() -> Dictionary:
	var buttons: Array[Dictionary] = []
	for node: Node in _touchable("*"):
		if node is Control and not node is BaseButton:
			continue
		buttons.append({"name": str(node.name), "class": node.get_class(), "path": str(node.get_path())})
		if node is BaseButton:
			buttons[-1].merge({"text": node.get("text"), "disabled": node.disabled})
	var commands: Dictionary = {}
	for hook: Node in get_nodes_in_group("manix"):
		for method: Dictionary in hook.get_method_list():
			if str(method["name"]).begins_with("manix_game_"):
				commands["game." + str(method["name"]).trim_prefix("manix_game_")] = true
	return {
		"scene": current_scene.scene_file_path if current_scene else "",
		"values": _probes(),
		"perf": PERF.keys().reduce(func(all: Dictionary, id: String) -> Dictionary: all[id] = _read(id); return all, {}),
		"buttons": buttons,
		"game_commands": commands.keys(),
	}


func _seed(value: int) -> String:
	seed(value)
	var hooks: Array[Node] = _hooks("manix_seed")
	for hook: Node in hooks:
		hook.call("manix_seed", value)
	return "global random numbers" + "".join(hooks.map(func(n: Node) -> String: return " and %s" % n.get_path()))


func _game(id: String, args: Array) -> Variant:
	var hooks: Array[Node] = _hooks("manix_game_" + id)
	if hooks.size() != 1:
		return _fail("%d nodes have game.%s. Known: %s" % [hooks.size(), id, ", ".join(_state()["game_commands"])])
	var out: Variant = await hooks[0].call("manix_game_" + id, args)
	if out is Dictionary and out.has("tap"):
		return await tap(out["tap"])
	return out


# ---- touching ----

func _touchable(pattern: String) -> Array[Node]:
	return root.find_children(pattern, "", true, false).filter(func(n: Node) -> bool:
		if n is CollisionObject2D or n is CollisionObject3D:
			return (n.input_ray_pickable if n is CollisionObject3D else n.input_pickable) and n.is_visible_in_tree()
		return (n is Control or n is TouchScreenButton) and n.is_visible_in_tree())


## Touches the middle of a node, given as itself or by name, and proves that this node got the
## touch. A game may call it too: `await get_tree().call("tap", node)`.
func tap(what: Variant) -> Variant:
	var target: Node = what as Node if what is Object else null
	if target == null:
		var name_: String = str(what)
		var found: Array[Node] = _touchable(name_.get_file()).filter(func(n: Node) -> bool:
			return str(n.get_path()).ends_with("/" + name_.trim_prefix("/")))
		if found.is_empty():
			var names: Array = _state()["buttons"].map(func(b: Dictionary) -> String: return b["name"])
			return _fail("no visible '%s'. Buttons on screen: %s" % [name_, ", ".join(names)])
		if found.size() > 1:
			return _fail("'%s' is not unique, write more of the path: %s" % [name_, ", ".join(found.map(func(n: Node) -> String: return str(n.get_path())))])
		target = found[0]
	var label: String = str(target.name)
	if target is BaseButton and target.disabled:
		return _fail("'%s' is disabled" % label)
	var at: Variant = _middle(target)
	if at == null:
		return _fail("'%s' is a %s behind the camera, or not something that can be touched" % [label, target.get_class()])
	if not Rect2(Vector2.ZERO, root.size).has_point(at):
		return _fail("'%s' is outside the screen, at %s of %s" % [label, at, root.size])
	var got: Array[String] = [] # names, because a touched thing may free itself
	var reached: Array[bool] = [false, false]
	var watched: Array[Array] = []
	for node: Node in _touchable("*"):
		if not node is TouchScreenButton:
			var note: Callable = func(event: InputEvent) -> void:
				if event is InputEventMouseButton and event.pressed:
					got.append(str(node.name))
					reached[0] = reached[0] or node == target
			# Bodies report the camera before the event, and where they were hit after it.
			var seen: Callable = note
			if node is CollisionObject3D:
				seen = func(_c: Node, e: InputEvent, _p: Vector3, _n: Vector3, _i: int) -> void: note.call(e)
			elif node is CollisionObject2D:
				seen = func(_v: Node, e: InputEvent, _i: int) -> void: note.call(e)
			watched.append([node, "gui_input" if node is Control else "input_event", seen])
	var is_button: bool = target is BaseButton or target is TouchScreenButton
	if is_button:
		watched.append([target, "pressed", func() -> void: reached[1] = true])
	for w: Array in watched:
		w[0].connect(w[1], w[2])
	_touch(at, true)
	await _frames(HOLD_FRAMES)
	_touch(at, false)
	await _frames(2)
	for w: Array in watched:
		if is_instance_valid(w[0]):
			w[0].disconnect(w[1], w[2])
	if reached[1] if is_button else reached[0]:
		return label
	if reached[0]:
		return _fail("'%s' got the touch but was not pressed" % label)
	return _fail("'%s' is visible, but the touch went to %s" % [label, "'%s'" % got[0] if got else "nothing"])


## Where the middle of a node is, in pixels of the window. Null if it has no such place.
func _middle(node: Node) -> Variant:
	var view: Viewport = node.get_viewport()
	for child: Node in node.get_children(): # a body's own origin is often at its feet
		if child is CollisionShape2D or child is CollisionShape3D:
			node = child
			break
	if node is Node3D:
		var eye: Camera3D = view.get_camera_3d()
		if eye == null or eye.is_position_behind(node.global_position):
			return null
		return view.get_screen_transform() * eye.unproject_position(node.global_position)
	if not node is CanvasItem:
		return null
	var middle: Vector2 = Vector2.ZERO
	if node is Control:
		middle = node.size / 2
	elif node is TouchScreenButton and node.texture_normal:
		middle = node.texture_normal.get_size() / 2
	return view.get_screen_transform() * node.get_global_transform_with_canvas() * middle


func _touch(at: Vector2, down: bool) -> void:
	var event: InputEventScreenTouch = InputEventScreenTouch.new()
	event.position = at
	event.pressed = down
	Input.parse_input_event(event)


func _drag(from: Vector2, to: Vector2, over: int) -> void:
	var window: Transform2D = root.get_final_transform()
	var last: Vector2 = window * from
	_touch(last, true)
	for i: int in over:
		await process_frame
		var event: InputEventScreenDrag = InputEventScreenDrag.new()
		event.position = window * from.lerp(to, float(i + 1) / over)
		event.relative = event.position - last
		last = event.position
		Input.parse_input_event(event)
	await process_frame
	_touch(last, false)
	await _frames(2)


# ---- pictures ----

func _shot(file: String) -> Variant:
	await RenderingServer.frame_post_draw
	var image: Image = root.get_texture().get_image()
	if image == null or image.is_empty():
		return _fail("the engine drew nothing")
	if root.use_hdr_2d and RenderingServer.get_current_rendering_method() != "gl_compatibility":
		image.linear_to_srgb()
	image.convert(Image.FORMAT_RGB8)
	var error: Error = image.save_png(file)
	if error:
		return _fail("cannot save %s: %s" % [file, error_string(error)])
	return {"width": image.get_width(), "height": image.get_height()}


func _hud(shown: bool) -> Variant:
	var hooks: Array[Node] = _hooks("manix_hud")
	for hook: Node in hooks:
		hook.call("manix_hud", shown)
	if hooks:
		return hooks.size()
	var nodes: Array[Node] = get_nodes_in_group("manix_hud")
	for node: Node in nodes:
		node.set("visible", shown)
	return nodes.size() if nodes else _fail("nothing to hide. Put the interface's top node in the group manix_hud")


## Moves to `zoom` with the point `at` in the middle: a place in the world in 2D, and in 3D a
## point of the picture as the game's own camera shows it.
func _move_camera(zoom: float, at: Vector2, over: int) -> Variant:
	var hooks: Array[Node] = _hooks("manix_camera")
	var middle: Vector2 = root.get_visible_rect().size / 2
	if hooks.is_empty() and not is_instance_valid(_camera2) and not is_instance_valid(_camera3):
		_game_camera = root.get_camera_3d()
		if _game_camera:
			_camera3 = Camera3D.new()
			root.add_child(_camera3)
			_camera3.make_current()
			_view = Vector3(1, middle.x, middle.y)
		else:
			_game_camera = root.get_camera_2d()
			var shown: Transform2D = root.canvas_transform
			var center: Vector2 = shown.affine_inverse() * middle
			_camera2 = Camera2D.new()
			root.add_child(_camera2)
			_camera2.make_current()
			_view = Vector3(shown.get_scale().x, center.x, center.y)
	elif _view == Vector3.ZERO:
		_view = Vector3(1, middle.x, middle.y)
	var from: Vector3 = _view
	for i: int in over:
		_view = from.lerp(Vector3(zoom, at.x, at.y), smoothstep(0.0, 1.0, float(i + 1) / over))
		for hook: Node in hooks:
			hook.call("manix_camera", _view.x, Vector2(_view.y, _view.z))
		_follow()
		await process_frame
	return true


func _follow() -> void:
	if is_instance_valid(_camera2):
		_camera2.zoom = Vector2.ONE * _view.x
		_camera2.global_position = Vector2(_view.y, _view.z)
	if not is_instance_valid(_camera3):
		return
	if not is_instance_valid(_game_camera):
		_drop_camera()
		return
	var game: Camera3D = _game_camera
	for key: String in ["keep_aspect", "cull_mask", "environment", "attributes", "h_offset", "v_offset", "projection", "size", "near", "far", "frustum_offset"]:
		_camera3.set(key, game.get(key))
	_camera3.fov = rad_to_deg(2 * atan(tan(deg_to_rad(game.fov) / 2) / _view.x))
	_camera3.size = game.size / _view.x
	var ray: Vector3 = game.project_ray_normal(Vector2(_view.y, _view.z))
	_camera3.global_transform = game.global_transform
	if game.projection == Camera3D.PROJECTION_PERSPECTIVE:
		_camera3.look_at(game.global_position + ray, game.global_basis.y)
	else:
		_camera3.global_position = game.project_ray_origin(Vector2(_view.y, _view.z))


func _drop_camera() -> void:
	for own: Node in [_camera2, _camera3]:
		if is_instance_valid(own):
			own.free()
	if is_instance_valid(_game_camera):
		_game_camera.call("make_current")
	else:
		root.canvas_transform = Transform2D.IDENTITY
	for hook: Node in _hooks("manix_camera"):
		hook.call("manix_camera", 1.0, root.get_visible_rect().size / 2)
	_view = Vector3.ZERO
