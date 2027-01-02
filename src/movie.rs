use crate::{
    files::{Details, Files},
    input::{Input, KEYS, SHIFT, describe},
    memory::Watch,
    options::Options,
    screen::Screen,
};
use ruffle_core::backend::audio::*;
use ruffle_core::backend::navigator::NullExecutor;
use ruffle_core::events::{LogicalKey, MouseButton, NamedKey, PlayerEvent, TextControlCode};
use ruffle_core::external::FsCommandProvider;
use ruffle_core::tag_utils::movie_from_path;
use ruffle_core::{FloatDuration, Player, PlayerBuilder, impl_audio_mixer_backend};
use ruffle_render::quality::StageQuality;
use ruffle_render_wgpu::backend::{WgpuRenderBackend, create_wgpu_instance, request_adapter_and_device};
use ruffle_render_wgpu::{descriptors::Descriptors, wgpu};
use std::{
    any::Any,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

pub const SAMPLE_RATE: usize = 48000;
pub const FPS: usize = 60;
const STEP: Duration = Duration::from_nanos(1_000_000_000 / FPS as u64);
const MOST_SKIPPED: u32 = 5;

struct Audio {
    mixer: AudioMixer,
}
impl AudioBackend for Audio {
    impl_audio_mixer_backend!(mixer);
    fn play(&mut self) {}
    fn pause(&mut self) {}
    fn set_frame_rate(&mut self, _: f64) {}
}

struct Commands(Arc<AtomicBool>);
impl FsCommandProvider for Commands {
    fn on_fs_command(&self, command: &str, _: &str) -> bool {
        let quit = command.eq_ignore_ascii_case("quit");
        if quit {
            self.0.store(true, Relaxed);
        }
        quit
    }
}

pub struct Movie {
    player: Arc<Mutex<Player>>,
    executor: NullExecutor,
    quit: Arc<AtomicBool>,
    audio: AudioMixerProxy,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>,
    input: Input,
    ahead: bool,
    skip_drawing: bool,
    skipped: u32,
    behind: Duration,
    waiting: Option<wgpu::SubmissionIndex>,
    memory: Watch,
}

fn renderer<'a>(player: &'a mut MutexGuard<Player>) -> &'a mut WgpuRenderBackend<Screen> {
    <dyn Any>::downcast_mut(player.renderer_mut()).expect("Feather's own renderer")
}

// A software Vulkan ICD can be present alongside a real GLES GPU.
// Keep CPU adapters in reserve until both hardware paths have been tried.
fn open_renderer(width: u32, height: u32) -> Result<WgpuRenderBackend<Screen>, String> {
    let mut software = Vec::new();
    let mut errors = Vec::new();
    let finish = |instance, adapter: wgpu::Adapter, device: wgpu::Device, queue| {
        let info = adapter.get_info();
        let screen = Screen::new(&device, width, height);
        let descriptors = Arc::new(Descriptors::new(instance, adapter, device, queue));
        let backend = WgpuRenderBackend::new(descriptors, screen).map_err(|e| e.to_string())?;
        eprintln!("Feather: {:?} / {:?} / {}", info.backend, info.device_type, info.name);
        Ok::<_, String>(backend)
    };

    for api in [wgpu::Backends::VULKAN, wgpu::Backends::GL] {
        let attempt = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let instance = create_wgpu_instance(api, Default::default(), None);
            let (adapter, device, queue) = pollster::block_on(request_adapter_and_device(
                api, &instance, None, wgpu::PowerPreference::LowPower,
            )).map_err(|e| e.to_string())?;
            if adapter.get_info().device_type == wgpu::DeviceType::Cpu {
                software.push((instance, adapter, device, queue));
                return Ok(None);
            }
            finish(instance, adapter, device, queue).map(Some)
        }));
        match attempt {
            Ok(Ok(Some(renderer))) => return Ok(renderer),
            Ok(Ok(None)) => (),
            Ok(Err(error)) => {
                eprintln!("Feather: {api:?} unavailable: {error}");
                errors.push(format!("{api:?}: {error}"));
            }
            Err(_) => errors.push(format!("{api:?}: renderer initialization failed")),
        }
    }
    for (instance, adapter, device, queue) in software {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            finish(instance, adapter, device, queue)
        })) {
            Ok(Ok(renderer)) => return Ok(renderer),
            Ok(Err(error)) => errors.push(error),
            Err(_) => errors.push("Software renderer initialization failed".into()),
        }
    }
    Err(errors.join("; "))
}

impl Movie {
    pub fn open(path: &Path, save_dir: Option<PathBuf>, options: &Options) -> Result<Self, String> {
        let memory = Watch::new();
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        let details = Details::beside(&path)?;
        let mut swf = movie_from_path(&path, None).map_err(|e| e.to_string())?;
        swf.append_parameters(details.parameters);
        let w = swf.width().to_pixels();
        let h = swf.height().to_pixels();
        if w <= 0.0 || h <= 0.0 {
            return Err("this movie has an empty stage".into());
        }
        let fit = (f64::from(options.limit.0) / w).min(f64::from(options.limit.1) / h);
        let scale = if options.fit { fit } else { fit.min(1.0) };
        let width = (w * scale).round().max(1.0) as u32;
        let height = (h * scale).round().max(1.0) as u32;
        let renderer = open_renderer(width, height)?;
        let mixer = AudioMixer::new(2, SAMPLE_RATE as u32);
        let audio = mixer.proxy();
        let executor = NullExecutor::new();
        let folder = path.parent().unwrap_or(Path::new("/")).to_owned();
        let quit = Arc::new(AtomicBool::new(false));
        let mut builder = PlayerBuilder::new()
            .with_video(ruffle_video_software::backend::SoftwareVideoBackend::new())
            .with_renderer(renderer)
            .with_audio(Audio { mixer })
            .with_navigator(Files::new(folder, &executor))
            .with_fs_commands(Box::new(Commands(quit.clone())))
            .with_movie(swf)
            .with_viewport_dimensions(width, height, 1.0)
            .with_quality(options.quality)
            .with_page_url(details.url.clone())
            .with_spoofed_url(details.url)
            .with_autoplay(true);
        if let Some(dir) = save_dir {
            builder = builder.with_storage(Box::new(crate::storage::Saves(dir)));
        }
        Ok(Self {
            player: builder.build(),
            executor,
            quit,
            audio,
            width,
            height,
            pixels: vec![0; (width * height) as usize],
            input: Input::default(),
            ahead: options.buffer_frames > 0,
            skip_drawing: options.skip_drawing,
            skipped: 0,
            behind: Duration::ZERO,
            waiting: None,
            memory,
        })
    }

    pub fn finished(&self) -> bool {
        self.quit.load(Relaxed)
    }

    pub fn step(&mut self, input: Input, samples: &mut [i16]) -> bool {
        let started = Instant::now();
        self.tick(input, samples);
        let changed = self.render();
        self.behind = (self.behind + started.elapsed()).saturating_sub(STEP).min(STEP * 4);
        changed
    }

    fn tick(&mut self, input: Input, samples: &mut [i16]) {
        self.executor.run();
        let mut player = self.player.lock().unwrap();
        let changed = self.input.keys ^ input.keys;
        for index in (0..KEYS.len()).filter(|index| changed & 1 << index != 0) {
            let key = describe(index);
            if input.keys & 1 << index == 0 {
                player.handle_event(PlayerEvent::KeyUp { key });
                continue;
            }
            player.handle_event(PlayerEvent::KeyDown { key });
            let control = match key.logical_key {
                LogicalKey::Character(c) => {
                    let shift = input.keys & 1 << SHIFT != 0;
                    let codepoint = if shift { c.to_ascii_uppercase() } else { c };
                    player.handle_event(PlayerEvent::TextInput { codepoint });
                    continue;
                }
                LogicalKey::Named(NamedKey::Backspace) => TextControlCode::Backspace,
                LogicalKey::Named(NamedKey::Delete) => TextControlCode::Delete,
                LogicalKey::Named(NamedKey::Enter) => TextControlCode::Enter,
                LogicalKey::Named(NamedKey::ArrowLeft) => TextControlCode::MoveLeft,
                LogicalKey::Named(NamedKey::ArrowRight) => TextControlCode::MoveRight,
                _ => continue,
            };
            player.handle_event(PlayerEvent::TextControl { code: control });
        }
        let position = |v: i16, n: u32| ((f64::from(v) + 32767.0) / 65534.0).clamp(0.0, 1.0) * f64::from(n - 1);
        let (x, y) = (position(input.x, self.width), position(input.y, self.height));
        if (input.x, input.y) != (self.input.x, self.input.y) {
            player.handle_event(PlayerEvent::MouseMove { x, y });
        }
        for (button, was, is) in [
            (MouseButton::Left, self.input.click, input.click),
            (MouseButton::Right, self.input.right_click, input.right_click),
        ] {
            if was != is {
                player.handle_event(if is {
                    PlayerEvent::MouseDown { x, y, button, index: None }
                } else {
                    PlayerEvent::MouseUp { x, y, button }
                });
            }
        }
        self.input = input;
        player.tick(FloatDuration::from_secs(1.0 / FPS as f64));
        self.audio.mix(samples);
        let (tidy, grown) = self.memory.look();
        if tidy {
            player.tidy_pictures();
        }
        if grown {
            player.collect_garbage();
            self.memory.trim();
        }
    }

    pub fn set_quality(&mut self, quality: StageQuality) {
        self.player.lock().unwrap().set_quality(quality);
    }

    pub fn set_skip_drawing(&mut self, skip: bool) {
        self.skip_drawing = skip;
    }

    fn may_draw(&self) -> bool {
        let slack = if self.ahead { STEP / 2 } else { Duration::ZERO };
        !self.skip_drawing || self.behind <= slack || self.skipped >= MOST_SKIPPED
    }

    fn render(&mut self) -> bool {
        let draw = self.may_draw();
        let mut player = self.player.lock().unwrap();
        let mut develop = |player: &mut MutexGuard<Player>, shot| {
            let renderer = renderer(player);
            renderer.target().develop(renderer.device(), shot, &mut self.pixels);
        };
        let mut changed = false;
        if let Some(shot) = self.waiting.take() {
            develop(&mut player, shot);
            changed = true;
        }
        if !player.needs_render() {
            return changed;
        }
        if !draw {
            self.skipped += 1;
            return changed;
        }
        self.skipped = 0;
        player.render();
        match renderer(&mut player).target().take_shot() {
            Some(shot) if !self.ahead => {
                develop(&mut player, shot);
                changed = true;
            }
            shot => self.waiting = shot,
        }
        changed
    }
}
