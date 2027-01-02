//! Keep the non-Send Flash VM and its graphics context on one thread even when
//! a frontend loads a game on its main thread and runs frames on another.
use crate::input::Input;
use crate::movie::{FPS, Movie, SAMPLE_RATE};
use crate::options::Options;
use ruffle_render::quality::StageQuality;
use std::{mem, path::PathBuf, sync::mpsc, thread};

pub struct Frame {
    pub changed: bool,
    pub finished: bool,
    pub pixels: Vec<u32>,
    pub samples: Vec<i16>,
}
impl Frame {
    fn blank(pixel_count: usize) -> Self {
        Self {
            changed: false,
            finished: false,
            pixels: vec![0; pixel_count],
            samples: vec![0; SAMPLE_RATE / FPS * 2],
        }
    }
}

struct Step {
    quality: StageQuality,
    skip_drawing: bool,
    input: Input,
    samples: Vec<i16>,
    pixels: Vec<u32>,
}

pub struct Session {
    pub options: Options,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    requests: Option<mpsc::Sender<Step>>,
    frames: mpsc::Receiver<Frame>,
    worker: Option<thread::JoinHandle<()>>,
    pub frame: Frame,
    spare_pixels: Vec<u32>,
    pub last_cursor: Option<Option<crate::cursor::Cursor>>,
}

impl Session {
    pub fn open(path: PathBuf, saves: Option<PathBuf>, options: Options) -> Result<Self, String> {
        let (requests, steps) = mpsc::channel::<Step>();
        let (send, frames) = mpsc::channel();
        let (ready, loaded) = mpsc::channel();
        let movie_path = path.clone();
        let worker = thread::Builder::new()
            .name("Feather player".into())
            .spawn(move || {
                let mut movie = match Movie::open(&movie_path, saves, &options) {
                    Ok(m) => m,
                    Err(e) => {
                        let _ = ready.send(Err(e));
                        return;
                    }
                };
                let pixel_count = movie.pixels.len();
                for _ in 1..options.buffer_frames {
                    if send.send(Frame::blank(pixel_count)).is_err() {
                        return;
                    }
                }
                if ready.send(Ok((movie.width, movie.height))).is_err() {
                    return;
                }
                let mut quality = options.quality;
                for mut step in steps {
                    if quality != step.quality {
                        quality = step.quality;
                        movie.set_quality(quality);
                    }
                    movie.set_skip_drawing(step.skip_drawing);
                    let changed = movie.step(step.input, &mut step.samples);
                    if changed {
                        mem::swap(&mut movie.pixels, &mut step.pixels);
                    }
                    let frame = Frame {
                        changed,
                        finished: movie.finished(),
                        pixels: step.pixels,
                        samples: step.samples,
                    };
                    if send.send(frame).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let (width, height) = loaded
            .recv()
            .map_err(|_| "Ruffle stopped during startup")??;
        Ok(Self {
            options,
            path,
            width,
            height,
            requests: Some(requests),
            frames,
            worker: Some(worker),
            last_cursor: None,
            frame: Frame::blank(width as usize * height as usize),
            spare_pixels: vec![0; width as usize * height as usize],
        })
    }
    pub fn step(&mut self, input: Input) -> Result<(), ()> {
        let pixels = mem::take(&mut self.spare_pixels);
        self.requests
            .as_ref()
            .ok_or(())?
            .send(Step {
                quality: self.options.quality,
                skip_drawing: self.options.skip_drawing,
                input,
                // Recycle the last delivered audio block with the next render request.
                samples: mem::take(&mut self.frame.samples),
                pixels,
            })
            .map_err(|_| ())?;
        let mut completed = self.frames.recv().map_err(|_| ())?;
        if completed.changed {
            mem::swap(&mut self.frame.pixels, &mut completed.pixels);
        }
        self.spare_pixels = completed.pixels;
        self.frame.changed = completed.changed;
        self.frame.finished = completed.finished;
        self.frame.samples = completed.samples;
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.requests.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
