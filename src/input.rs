use crate::options::{Move, Options};
use ruffle_core::events::{KeyDescriptor, KeyLocation, LogicalKey, NamedKey, PhysicalKey as P};
use std::ffi::CStr;
use std::time::Instant;

const JOYPAD: u32 = 1;
const MOUSE: u32 = 2;
const KEYBOARD: u32 = 3;
const ANALOG: u32 = 5;
const POINTER: u32 = 6;
const DEADZONE: f32 = 0.15;
const RANGE: f32 = 32767.0;

pub struct Key {
    pub name: Option<&'static CStr>,
    code: u32,
    physical: P,
    logical: LogicalKey,
    location: KeyLocation,
}

const fn letter(name: &'static CStr, code: u32, physical: P) -> Key {
    Key {
        name: Some(name),
        code,
        physical,
        logical: LogicalKey::Character(code as u8 as char),
        location: KeyLocation::Standard,
    }
}
const fn named(name: &'static CStr, code: u32, physical: P, key: NamedKey) -> Key {
    Key { name: Some(name), code, physical, logical: LogicalKey::Named(key), location: KeyLocation::Standard }
}
const fn left(name: &'static CStr, code: u32, physical: P, key: NamedKey) -> Key {
    Key { name: Some(name), code, physical, logical: LogicalKey::Named(key), location: KeyLocation::Left }
}
const fn typed(code: u32, physical: P) -> Key {
    Key { name: None, ..letter(c"", code, physical) }
}

pub const UP: usize = 0;
pub const DOWN: usize = 1;
pub const LEFT: usize = 2;
pub const RIGHT: usize = 3;
pub const SHIFT: usize = 4;
const W: usize = 10;
const A: usize = 11;
const S: usize = 12;
const D: usize = 13;

pub static KEYS: [Key; 59] = [
    named(c"Up", 273, P::ArrowUp, NamedKey::ArrowUp),
    named(c"Down", 274, P::ArrowDown, NamedKey::ArrowDown),
    named(c"Left", 276, P::ArrowLeft, NamedKey::ArrowLeft),
    named(c"Right", 275, P::ArrowRight, NamedKey::ArrowRight),
    left(c"Shift", 304, P::ShiftLeft, NamedKey::Shift),
    left(c"Control", 306, P::ControlLeft, NamedKey::Control),
    letter(c"Space", 32, P::Space),
    named(c"Enter", 13, P::Enter, NamedKey::Enter),
    named(c"Escape", 27, P::Escape, NamedKey::Escape),
    named(c"Tab", 9, P::Tab, NamedKey::Tab),
    letter(c"W", 119, P::KeyW),
    letter(c"A", 97, P::KeyA),
    letter(c"S", 115, P::KeyS),
    letter(c"D", 100, P::KeyD),
    letter(c"Z", 122, P::KeyZ),
    letter(c"X", 120, P::KeyX),
    letter(c"C", 99, P::KeyC),
    letter(c"V", 118, P::KeyV),
    letter(c"B", 98, P::KeyB),
    letter(c"E", 101, P::KeyE),
    letter(c"F", 102, P::KeyF),
    letter(c"G", 103, P::KeyG),
    letter(c"H", 104, P::KeyH),
    letter(c"I", 105, P::KeyI),
    letter(c"J", 106, P::KeyJ),
    letter(c"K", 107, P::KeyK),
    letter(c"L", 108, P::KeyL),
    letter(c"M", 109, P::KeyM),
    letter(c"N", 110, P::KeyN),
    letter(c"O", 111, P::KeyO),
    letter(c"P", 112, P::KeyP),
    letter(c"Q", 113, P::KeyQ),
    letter(c"R", 114, P::KeyR),
    letter(c"T", 116, P::KeyT),
    letter(c"U", 117, P::KeyU),
    letter(c"Y", 121, P::KeyY),
    letter(c"0", 48, P::Digit0),
    letter(c"1", 49, P::Digit1),
    letter(c"2", 50, P::Digit2),
    letter(c"3", 51, P::Digit3),
    letter(c"4", 52, P::Digit4),
    letter(c"5", 53, P::Digit5),
    letter(c"6", 54, P::Digit6),
    letter(c"7", 55, P::Digit7),
    letter(c"8", 56, P::Digit8),
    letter(c"9", 57, P::Digit9),
    named(c"Backspace", 8, P::Backspace, NamedKey::Backspace),
    named(c"Delete", 127, P::Delete, NamedKey::Delete),
    named(c"Page Up", 280, P::PageUp, NamedKey::PageUp),
    named(c"Page Down", 281, P::PageDown, NamedKey::PageDown),
    typed(45, P::Minus),
    typed(61, P::Equal),
    typed(91, P::BracketLeft),
    typed(93, P::BracketRight),
    typed(59, P::Semicolon),
    typed(39, P::Quote),
    typed(44, P::Comma),
    typed(46, P::Period),
    typed(47, P::Slash),
];

pub fn describe(index: usize) -> KeyDescriptor {
    let key = &KEYS[index];
    KeyDescriptor { physical_key: key.physical, logical_key: key.logical, key_location: key.location }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Nothing,
    Key(u8),
    Click,
    RightClick,
    SwitchDpad,
}

pub const BUTTONS: [(u32, Action); 12] = [
    (0, Action::Key(6)),
    (8, Action::Key(15)),
    (1, Action::Key(14)),
    (9, Action::Key(16)),
    (10, Action::Key(SHIFT as u8)),
    (11, Action::Click),
    (12, Action::Key(8)),
    (13, Action::RightClick),
    (2, Action::SwitchDpad),
    (3, Action::Key(7)),
    (14, Action::Click),
    (15, Action::Nothing),
];

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Input {
    pub keys: u128,
    pub x: i16,
    pub y: i16,
    pub click: bool,
    pub right_click: bool,
}

#[derive(Clone, Copy)]
pub struct Pointer {
    x: f32,
    y: f32,
    dpad: bool,
    switch_held: bool,
    glide: u32,
    pub active: Option<Instant>,
}

impl Pointer {
    pub const fn new() -> Self {
        Self { x: 0.0, y: 0.0, dpad: false, switch_held: false, glide: 0, active: None }
    }

    pub fn read(&mut self, options: &Options, pad: bool, aspect: f32, read: impl Fn(u32, u32, u32) -> i16) -> Input {
        let mut input = Input::default();
        let button = |id| pad && read(JOYPAD, 0, id) != 0;
        let mut switch = false;
        for (index, key) in KEYS.iter().enumerate() {
            if read(KEYBOARD, 0, key.code) != 0 {
                input.keys |= 1 << index;
            }
        }
        for ((id, _), action) in BUTTONS.iter().zip(options.buttons) {
            if action != Action::Nothing && button(*id) {
                match action {
                    Action::Key(key) => input.keys |= 1 << key,
                    Action::Click => input.click = true,
                    Action::RightClick => input.right_click = true,
                    Action::SwitchDpad => switch = true,
                    Action::Nothing => (),
                }
            }
        }
        if switch && !self.switch_held {
            self.dpad = !self.dpad;
            self.active = Some(Instant::now());
        }
        self.switch_held = switch;

        let (mut dx, mut dy) = (0.0, 0.0);
        let held = |low: u32, high: u32| f32::from(i8::from(button(high)) - i8::from(button(low)));
        let dpad = (held(6, 7), held(4, 5));
        let role = match (options.dpad, self.dpad) {
            (Move::Pointer, true) => Move::Arrows,
            (_, true) => Move::Pointer,
            (role, false) => role,
        };
        self.glide = if dpad == (0.0, 0.0) || role != Move::Pointer { 0 } else { self.glide + 1 };
        let ease = (self.glide as f32 / 24.0).min(1.0) * 0.85 + 0.15;
        let mut apply = |role, (x, y): (f32, f32), gain: f32| match role {
            Move::Nothing => (),
            Move::Pointer => {
                dx += x * gain;
                dy += y * gain;
            }
            Move::Arrows | Move::Wasd => {
                let keys = if role == Move::Arrows { [LEFT, RIGHT, UP, DOWN] } else { [A, D, W, S] };
                for (key, on) in keys.into_iter().zip([x < -0.5, x > 0.5, y < -0.5, y > 0.5]) {
                    if on {
                        input.keys |= 1 << key;
                    }
                }
            }
        };
        apply(role, dpad, ease);
        if pad {
            for (index, role) in [(0, options.left_stick), (1, options.right_stick)] {
                let x = f32::from(read(ANALOG, index, 0)) / RANGE;
                let y = f32::from(read(ANALOG, index, 1)) / RANGE;
                let length = x.hypot(y);
                if role != Move::Nothing && length > DEADZONE {
                    let force = ((length - DEADZONE) / (1.0 - DEADZONE)).min(1.0);
                    apply(role, (x / length, y / length), force * (0.3 + 0.7 * force));
                }
            }
        }

        let speed = RANGE / 24.0 * options.pointer_speed;
        let mut move_x = dx * speed + f32::from(read(MOUSE, 0, 0)) * 96.0;
        let mut move_y = (dy * speed + f32::from(read(MOUSE, 0, 1)) * 96.0) * aspect;
        input.click |= read(MOUSE, 0, 2) != 0;
        input.right_click |= read(MOUSE, 0, 3) != 0;
        if read(POINTER, 0, 2) != 0 {
            self.x = f32::from(read(POINTER, 0, 0));
            self.y = f32::from(read(POINTER, 0, 1));
            (move_x, move_y) = (0.0, 0.0);
            self.active = None;
            input.click = true;
        } else if move_x != 0.0 || move_y != 0.0 || input.click || input.right_click {
            self.active = Some(Instant::now());
        }
        self.x = (self.x + move_x).clamp(-RANGE, RANGE);
        self.y = (self.y + move_y).clamp(-RANGE, RANGE);
        input.x = self.x as i16;
        input.y = self.y as i16;
        input
    }
}
