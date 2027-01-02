//! Feather's Libretro ABI. All frontend callbacks run on the calling Libretro thread.
mod cursor;
mod files;
mod input;
mod memory;
mod movie;
mod options;
mod screen;
mod session;
mod storage;
use movie::{FPS, SAMPLE_RATE};
use session::Session;
use std::os::unix::ffi::OsStrExt;
use std::{
    ffi::{CStr, CString, c_char, c_void},
    panic::{AssertUnwindSafe, catch_unwind},
    path::Path,
    sync::{LazyLock, Mutex},
};

type Env = extern "C" fn(u32, *mut c_void) -> bool;
type Video = extern "C" fn(*const c_void, u32, u32, usize);
type Audio = extern "C" fn(i16, i16);
type Batch = extern "C" fn(*const i16, usize) -> usize;
type Poll = extern "C" fn();
type Input = extern "C" fn(u32, u32, u32, u32) -> i16;
#[derive(Default, Copy, Clone)]
struct Callbacks {
    env: Option<Env>,
    video: Option<Video>,
    audio: Option<Audio>,
    batch: Option<Batch>,
    poll: Option<Poll>,
    input: Option<Input>,
}
static CALLBACKS: LazyLock<Mutex<Callbacks>> = LazyLock::new(|| Mutex::new(Callbacks::default()));
static GAME: Mutex<Option<Session>> = Mutex::new(None);
static SIZE: Mutex<(u32, u32)> = Mutex::new((640, 480));
static PAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
use std::sync::atomic::Ordering::Relaxed;
static REQUEST_AUDIO_LATENCY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static CAN_DUPE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static POINTER: Mutex<input::Pointer> = Mutex::new(input::Pointer::new());
macro_rules! setter {
    ($name:ident,$field:ident,$ty:ty) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn $name(f: Option<$ty>) {
            CALLBACKS.lock().unwrap().$field = f;
        }
    };
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_set_environment(env: Option<Env>) {
    CALLBACKS.lock().unwrap().env = env;
    if let Some(env) = env {
        options::register(env);
    }
}
setter!(retro_set_video_refresh, video, Video);
setter!(retro_set_audio_sample, audio, Audio);
setter!(retro_set_audio_sample_batch, batch, Batch);
setter!(retro_set_input_poll, poll, Poll);
setter!(retro_set_input_state, input, Input);

#[repr(C)]
struct Message {
    text: *const c_char,
    frames: u32,
}
#[repr(C)]
pub struct SystemInfo {
    name: *const c_char,
    version: *const c_char,
    extensions: *const c_char,
    fullpath: bool,
    block_extract: bool,
}
#[repr(C)]
pub struct Geometry {
    width: u32,
    height: u32,
    max_width: u32,
    max_height: u32,
    aspect: f32,
}
#[repr(C)]
pub struct Timing {
    fps: f64,
    sample_rate: f64,
}
#[repr(C)]
pub struct AvInfo {
    geometry: Geometry,
    timing: Timing,
}
#[repr(C)]
pub struct GameInfo {
    path: *const c_char,
    data: *const c_void,
    size: usize,
    meta: *const c_char,
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_api_version() -> u32 {
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_get_region() -> u32 {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_init() {
    PAD.store(true, Relaxed);
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_deinit() {
    retro_unload_game();
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_set_controller_port_device(port: u32, device: u32) {
    if port == 0 {
        PAD.store(device & 255 == 1, Relaxed);
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn retro_get_system_info(out: *mut SystemInfo) {
    if let Some(out) = unsafe { out.as_mut() } {
        *out = SystemInfo {
            name: c"Feather".as_ptr(),
            version: c"0.2.1".as_ptr(),
            extensions: c"swf".as_ptr(),
            fullpath: true,
            block_extract: false,
        };
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn retro_get_system_av_info(out: *mut AvInfo) {
    if let Some(out) = unsafe { out.as_mut() } {
        let (width, height) = *SIZE.lock().unwrap();
        *out = AvInfo {
            geometry: Geometry {
                width,
                height,
                max_width: width,
                max_height: height,
                aspect: width as f32 / height as f32,
            },
            timing: Timing {
                fps: FPS as f64,
                sample_rate: SAMPLE_RATE as f64,
            },
        };
    }
}
fn callbacks() -> Callbacks {
    *CALLBACKS.lock().unwrap()
}
fn open(path: &Path) -> bool {
    let mut directory: *const c_char = std::ptr::null();
    let save_dir = callbacks().env.and_then(|env| {
        if env(31, (&mut directory as *mut *const c_char).cast()) && !directory.is_null() {
            let bytes = unsafe { CStr::from_ptr(directory) }.to_bytes();
            if !bytes.is_empty() {
                return Some(Path::new(std::ffi::OsStr::from_bytes(bytes)).join("Feather"));
            }
        }
        None
    });
    let options = options::Options::read(callbacks().env);
    let error = match catch_unwind(AssertUnwindSafe(|| Session::open(path.to_owned(), save_dir, options))) {
        Ok(Ok(movie)) => {
            REQUEST_AUDIO_LATENCY.store(options.buffer_frames > 0, Relaxed);
            *SIZE.lock().unwrap() = (movie.width, movie.height);
            *POINTER.lock().unwrap() = input::Pointer::new();
            *GAME.lock().unwrap() = Some(movie);
            return true;
        }
        Ok(Err(error)) => error,
        Err(_) => "Ruffle failed to start".to_owned(),
    };
    report(&error);
    false
}
fn report(error: &str) {
    eprintln!("Feather: {error}");
    let text = CString::new(format!("Flash could not start: {error}")).unwrap_or_default();
    if let Some(env) = callbacks().env {
        let mut message = Message { text: text.as_ptr(), frames: 360 };
        env(6, (&mut message as *mut Message).cast());
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn retro_load_game(game: *const GameInfo) -> bool {
    let Some(info) = (unsafe { game.as_ref() }) else {
        return false;
    };
    if info.path.is_null() {
        return false;
    }
    let mut format = 1u32; // RETRO_PIXEL_FORMAT_XRGB8888
    if !callbacks()
        .env
        .is_some_and(|env| env(10, (&mut format as *mut u32).cast()))
    {
        return false;
    }
    let mut can_dupe = false;
    let supported = callbacks().env.is_some_and(|env| env(3, (&mut can_dupe as *mut bool).cast()));
    CAN_DUPE.store(supported && can_dupe, Relaxed);
    let path = unsafe { CStr::from_ptr(info.path) };
    open(Path::new(std::ffi::OsStr::from_bytes(path.to_bytes())))
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_unload_game() {
    GAME.lock().unwrap().take();
    *SIZE.lock().unwrap() = (640, 480);
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_reset() {
    let path = GAME.lock().unwrap().as_ref().map(|s| s.path.clone());
    if let Some(path) = path {
        open(&path);
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_run() {
    if REQUEST_AUDIO_LATENCY.swap(false, Relaxed)
        && let Some(env) = callbacks().env
    {
        let mut milliseconds = 100u32;
        env(63, (&mut milliseconds as *mut u32).cast());
    }
    let cb = callbacks();
    if let Some(poll) = cb.poll {
        poll();
    }
    let updated = options::updated(cb.env).then(|| options::Options::read(cb.env));
    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut game = GAME.lock().unwrap();
        if let Some(m) = game.as_mut() {
            if let Some(updated) = updated {
                m.options = updated;
            }
            let mut pointer = POINTER.lock().unwrap();
            let read = |device, index, id| cb.input.map_or(0, |f| f(0, device, index, id));
            let input = pointer.read(&m.options, PAD.load(Relaxed), m.width as f32 / m.height as f32, read);
            m.step(input)?;
            if m.frame.finished {
                return Err(());
            }
            if let Some(video) = cb.video {
                let cursor = pointer
                    .active
                    .filter(|last| m.options.cursor_timeout.is_none_or(|timeout| last.elapsed() < timeout))
                    .map(|_| cursor::Cursor { position: (input.x, input.y), style: m.options.cursor_style, percent: m.options.cursor_percent });
                if CAN_DUPE.load(Relaxed) && !m.frame.changed && m.last_cursor == Some(cursor) {
                    video(std::ptr::null(), m.width, m.height, m.width as usize * 4);
                } else {
                    cursor::present(&mut m.frame.pixels, m.width, m.height, cursor, video);
                }
                m.last_cursor = Some(cursor);
            }
            if let Some(batch) = cb.batch {
                let mut samples = m.frame.samples.as_slice();
                while !samples.is_empty() {
                    let used = batch(samples.as_ptr(), samples.len() / 2);
                    if used == 0 || used >= samples.len() / 2 {
                        break;
                    }
                    samples = &samples[used * 2..];
                }
            } else if let Some(audio) = cb.audio {
                for pair in m.frame.samples.chunks_exact(2) {
                    audio(pair[0], pair[1]);
                }
            }
        }
        Ok::<(), ()>(())
    }));
    if !matches!(result, Ok(Ok(()))) {
        retro_unload_game();
        if let Some(env) = cb.env {
            env(7, std::ptr::null_mut());
        }
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_load_game_special(_: u32, _: *const GameInfo, _: usize) -> bool {
    false
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_serialize_size() -> usize {
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_serialize(_: *mut c_void, _: usize) -> bool {
    false
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_unserialize(_: *const c_void, _: usize) -> bool {
    false
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_cheat_reset() {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_cheat_set(_: u32, _: bool, _: *const c_char) {}
#[unsafe(no_mangle)]
pub extern "C" fn retro_get_memory_data(_: u32) -> *mut c_void {
    std::ptr::null_mut()
}
#[unsafe(no_mangle)]
pub extern "C" fn retro_get_memory_size(_: u32) -> usize {
    0
}
