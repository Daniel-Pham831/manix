extends Node2D
## A small game for the tests of `manix play`: splash, menu, a timed round, sound, a save file,
## seeded randomness and stars that are touched through physics picking.

const ROUND: float = 6.0
const SAVE: String = "user://best.txt"

var screen: String = "splash"
var score: int = 0
var best: int = 0
var left: float = ROUND
var clock: float = 0.0
var spawn: float = 0.0
var rng: RandomNumberGenerator = RandomNumberGenerator.new()
var click: AudioStreamPlayer = AudioStreamPlayer.new()


func _ready() -> void:
	if FileAccess.file_exists(SAVE):
		best = FileAccess.get_file_as_string(SAVE).to_int()
	click.stream = beep()
	add_child(click)
	show_screen("splash")
	get_tree().create_timer(0.5).timeout.connect(show_screen.bind("menu"))


func manix_state() -> Dictionary:
	return {"screen": screen, "score": score, "best": best, "left": snappedf(left, 0.001), "stars": stars().size(), "slider": $Hud/Slider.value}


func manix_seed(value: int) -> void:
	rng.seed = value


func manix_game_catch(_args: Array) -> Variant:
	var low: Star = null
	for star: Star in stars():
		if star.position.y > 100 and star.position.y < 850 and (low == null or star.position.y > low.position.y):
			low = star
	return {"tap": low} if low else {"fail": "no star in reach"}


func manix_game_autoplay(args: Array) -> int:
	var caught: int = 0
	for i: int in int(args[0]):
		var out: Variant = manix_game_catch([])
		if out.has("tap") and await get_tree().call("tap", out["tap"]) is String:
			caught += 1
		await get_tree().process_frame
	return caught


func manix_game_wait_for_timer(_args: Array) -> Signal:
	return get_tree().create_timer(0.25).timeout


func stars() -> Array[Node]:
	return get_children().filter(func(n: Node) -> bool: return n is Star and not n.is_queued_for_deletion())


func start() -> void:
	click.play()
	score = 0
	left = ROUND
	spawn = 0.0
	show_screen("game")


func show_screen(to: String) -> void:
	screen = to
	$Hud/Menu.visible = screen == "menu"
	$Hud/Result.visible = screen == "result"


func _process(delta: float) -> void:
	clock += delta
	queue_redraw()
	if screen != "game":
		return
	left = maxf(left - delta, 0.0)
	spawn -= delta
	if spawn <= 0.0:
		spawn = rng.randf_range(0.2, 0.4)
		var star: Star = Star.new()
		star.position = Vector2(rng.randf_range(80, 460), -50)
		star.speed = rng.randf_range(250, 400)
		star.touched.connect(on_star)
		add_child(star)
	$Hud/Score.text = str(score)
	if left <= 0.0:
		finish()


func on_star() -> void:
	click.play()
	score += 10


func finish() -> void:
	best = maxi(best, score)
	FileAccess.open(SAVE, FileAccess.WRITE).store_string(str(best))
	$Hud/Result/Best.text = "Best %d" % best
	stars().map(func(s: Node) -> void: s.queue_free())
	show_screen("result")


func _draw() -> void:
	draw_rect(Rect2(-2000, -2000, 6000, 6000), Color(0.08, 0.06, 0.2))
	for i: int in 40:
		draw_circle(Vector2(fmod(i * 137.0, 540.0), fmod(i * 211.0 + clock * 40.0, 960.0)), 3.0, Color(0.6, 0.6, 1.0))


func beep() -> AudioStreamWAV:
	var data: PackedByteArray = PackedByteArray()
	data.resize(4410 * 2)
	for i: int in 4410:
		data.encode_s16(i * 2, int(sin(i * 0.13) * 20000))
	var wav: AudioStreamWAV = AudioStreamWAV.new()
	wav.format = AudioStreamWAV.FORMAT_16_BITS
	wav.mix_rate = 44100
	wav.data = data
	return wav
