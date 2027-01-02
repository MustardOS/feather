"""Drive the public Libretro ABI with small, locally generated Flash movies."""
import ctypes as c
import os
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import struct
import sys
import tempfile
import time

class Game(c.Structure):
    _fields_ = [("path", c.c_char_p), ("data", c.c_void_p), ("size", c.c_size_t), ("meta", c.c_char_p)]

class Variable(c.Structure):
    _fields_ = [("key", c.c_char_p), ("value", c.c_char_p)]

advertised = {}
selected = {}
options_dirty = False
mouse_delta = 0
mouse_vertical = 0
last_image = None
held = set()
finished = 0

def movie(color, actions=b""):
    # SWF RECT in twips. The stage is 32 by 16 pixels, followed by a 30 Hz timeline.
    bits = "01011" + "".join(format(v, "011b") for v in (0, 640, 0, 320))
    rect = int(bits.ljust(56, "0"), 2).to_bytes(7, "big")
    # Define and start a short 11.025 kHz mono G.711 A-law square wave.
    wave = (bytes([0xa0]) * 12 + bytes([0x20]) * 12) * 40
    sound = struct.pack("<HBI", 1, 0x74, len(wave)) + wave
    tags = struct.pack("<HI", 14 << 6 | 63, len(sound)) + sound
    tags += struct.pack("<HHBH", 15 << 6 | 5, 1, 4, 2)
    if actions:
        tags += struct.pack("<HI", 12 << 6 | 63, len(actions) + 1) + actions + b"\0"
    body = rect + struct.pack("<HHH", 30 << 8, 1, (9 << 6) | 3) + color + tags + struct.pack("<HH", 1 << 6, 0)
    return b"FWS\x08" + struct.pack("<I", 8 + len(body)) + body

def fetch(url, target=b""):
    text = url + b"\0" + target + b"\0"
    return struct.pack("<BH", 0x83, len(text)) + text

def when(name, actions):
    text = b"\0" + name + b"\0"
    push = struct.pack("<BH", 0x96, len(text)) + text
    return push + b"\x1c\x12" + struct.pack("<BHh", 0x9d, 2, len(actions)) + actions

lib = c.CDLL(sys.argv[1])
lib.retro_load_game.argtypes = [c.POINTER(Game)]
lib.retro_load_game.restype = c.c_bool
frames = []
audio = []
save_directory = c.c_char_p()
@c.CFUNCTYPE(c.c_bool, c.c_uint, c.c_void_p)
def environment(command, data):
    global options_dirty, finished
    if command == 7:
        finished += 1
        return True
    if command == 3:
        c.cast(data, c.POINTER(c.c_bool))[0] = True
        return True
    if command == 16:
        entries = c.cast(data, c.POINTER(Variable))
        i = 0
        while entries[i].key:
            advertised[entries[i].key] = entries[i].value.split(b"; ")[1].split(b"|")
            i += 1
        return True
    if command == 15:
        variable = c.cast(data, c.POINTER(Variable)).contents
        variable.value = selected.get(variable.key)
        return variable.value is not None
    if command == 17:
        c.cast(data, c.POINTER(c.c_bool))[0] = options_dirty
        options_dirty = False
        return True
    if command == 31 and save_directory.value:
        c.cast(data, c.POINTER(c.c_char_p))[0] = save_directory
        return True
    return command == 10 and c.cast(data, c.POINTER(c.c_int))[0] == 1

@c.CFUNCTYPE(None, c.c_void_p, c.c_uint, c.c_uint, c.c_size_t)
def video(data, w, h, pitch):
    global last_image
    if data:
        # Libretro XRGB8888 leaves the upper byte unspecified (opaque on Mali BGRA).
        image = bytearray(c.string_at(data, pitch * h))
        image[3 if sys.byteorder == "little" else 0::4] = bytes(w * h)
        last_image = bytes(image)
    frames.append((w, h, pitch, struct.unpack_from("=I", last_image)[0]))

@c.CFUNCTYPE(c.c_size_t, c.POINTER(c.c_int16), c.c_size_t)
def sound(data, count):
    audio.append((count, any(data[:count * 2])))
    return count

@c.CFUNCTYPE(c.c_int16, c.c_uint, c.c_uint, c.c_uint, c.c_uint)
def input_state(port, device, index, button):
    if device == 2 and button in (0, 1):
        return (mouse_delta, mouse_vertical)[button]
    return device == 1 and button in held

def play(path, steps):
    game = Game(os.fsencode(path), None, 0, None)
    assert lib.retro_load_game(c.byref(game))
    for _ in range(steps):
        lib.retro_run()
    lib.retro_unload_game()

lib.retro_set_environment(environment)
assert set(advertised[b"feather_frame_buffer"]) == {str(i).encode() for i in range(7)}
assert set(advertised[b"feather_render_quality"]) == {b"Low", b"Medium", b"High", b"Best"}
assert b"Never" in advertised[b"feather_cursor_timeout"]
lib.retro_set_input_state(input_state)
lib.retro_set_video_refresh(video)
lib.retro_set_audio_sample_batch(sound)
lib.retro_init()
with tempfile.TemporaryDirectory() as folder, ThreadPoolExecutor(max_workers=1) as worker:
    path = Path(folder, "movie.swf")
    game = Game(os.fsencode(path), None, 0, None)
    path.write_bytes(b"invalid")
    assert not lib.retro_load_game(c.byref(game))
    for color in (b"\xff\x00\x00", b"\x00\x00\xff"):
        path.write_bytes(movie(color))
        assert lib.retro_load_game(c.byref(game))
        for reset in (False, True):
            if reset:
                lib.retro_reset()
            frames.clear()
            audio.clear()
            for _ in range(18):
                worker.submit(lib.retro_run).result(timeout=20)
            assert len(frames) == 18 and frames[-1] == (32, 16, 128, int.from_bytes(color, "big")), frames
            assert [n for n, _ in audio] == [800] * 18 and any(active for _, active in audio), audio
        lib.retro_unload_game()
    # A six-frame queue delays pictures by six calls and sound by five.
    runs = []
    for depth in (b"0", b"6"):
        selected[b"feather_frame_buffer"] = depth
        assert lib.retro_load_game(c.byref(game))
        frames.clear()
        audio.clear()
        for _ in range(20):
            worker.submit(lib.retro_run).result(timeout=20)
        if depth == b"6":
            assert all(pixel == 0 for _, _, _, pixel in frames[:6])
        runs.append(list(audio))
        lib.retro_unload_game()
    assert runs[1][:5] == [(800, False)] * 5
    assert runs[1][5:] == runs[0][:-5]

    selected[b"feather_frame_buffer"] = b"0"
    assert lib.retro_load_game(c.byref(game))
    for _ in range(18):
        lib.retro_run()
    clean = last_image
    mouse_delta = 1
    lib.retro_run()
    hand = last_image
    assert hand != clean and bytes.fromhex("ffffff00") in hand
    mouse_delta = 0
    pictures = set()
    for style in advertised[b"feather_cursor_style"]:
        for size in advertised[b"feather_cursor_size"]:
            selected.update({b"feather_cursor_style": style, b"feather_cursor_size": size})
            options_dirty = True
            lib.retro_run()
            pictures.add(last_image)
            assert struct.unpack_from("=I", last_image, (7 * 32 + 15) * 4)[0] == 0
    assert len(pictures) == 12
    # At the lower right only a clipped part of the sprite is visible.
    mouse_delta = mouse_vertical = 32767
    lib.retro_run()
    assert struct.unpack_from("=I", last_image, len(last_image) - 4)[0] == 0
    mouse_delta = mouse_vertical = 0
    hand = last_image
    selected.update({b"feather_cursor_timeout": b"1", b"feather_render_quality": b"High"})
    options_dirty = True
    lib.retro_run()
    assert last_image == hand
    time.sleep(1.05)
    lib.retro_run()
    assert last_image == clean
    mouse_delta = 1
    lib.retro_run()
    assert last_image != clean
    mouse_delta = 0
    selected[b"feather_cursor_timeout"] = b"Never"
    options_dirty = True
    # Select turns the D-pad into the pointer, and turns it back when pressed again.
    for moves in (True, False):
        held = {2}
        lib.retro_run()
        held = set()
        lib.retro_run()
        before = last_image
        held = {6}
        for _ in range(12):
            lib.retro_run()
        held = set()
        assert (last_image != before) == moves
    lib.retro_unload_game()

    # Values in a neighbouring .json file reach the movie, and the movie can end itself.
    leave = fetch(b"FSCommand:quit")
    path.write_bytes(movie(b"\xff\xff\xff", when(b"go", leave)))
    play(path, 6)
    assert not finished
    details = path.with_name(path.name + ".json")
    details.write_text('{"url": "https://example.com/movie.swf", "parameters": {"go": 1}}')
    play(path, 6)
    assert finished
    for broken in ("{", '{"url": 5}', '{"parameters": []}'):
        details.write_text(broken)
        assert not lib.retro_load_game(c.byref(game))
    details.unlink()

    # A movie can load files beside it and nothing from anywhere else.
    inside = Path(folder, "inside")
    inside.mkdir()
    for place, allowed in ((Path(folder, "next.swf"), False), (inside / "next.swf", True)):
        place.write_bytes(movie(b"\0\0\0", leave))
        for url in (b"next.swf",) if allowed else (b"../next.swf", place.as_uri().encode()):
            finished = 0
            main = inside / "main.swf"
            main.write_bytes(movie(b"\xff\xff\xff", fetch(url, b"_level1")))
            play(main, 30)
            assert bool(finished) == allowed, url
    save_directory.value = os.fsencode(folder)
    for vm in ("avm1", "avm2"):
        fixture = Path(__file__).resolve().parents[1] / f"vendor/ruffle/tests/tests/swfs/{vm}/shared_object/test.swf"
        game = Game(os.fsencode(fixture), None, 0, None)
        assert lib.retro_load_game(c.byref(game))
        for _ in range(12):
            worker.submit(lib.retro_run).result(timeout=20)
        lib.retro_unload_game()
    assert any(b"TCSO" in f.read_bytes()[:16] for f in Path(folder, "Feather").rglob("*.sol"))
lib.retro_deinit()
print("Pictures, sound, reset, frame buffer, cursor, buttons, neighbouring files, quitting and saves: pass")
