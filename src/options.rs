use crate::{
    Env,
    cursor::Style,
    input::{Action, BUTTONS, KEYS},
};
use ruffle_render::quality::StageQuality;
use std::{
    ffi::{CStr, CString, c_char},
    ptr,
    sync::LazyLock,
    time::Duration,
};

const HANDHELD: bool = cfg!(feature = "handheld");
const GET_VARIABLE: u32 = 15;
const SET_VARIABLES: u32 = 16;
const GET_VARIABLE_UPDATE: u32 = 17;
const GET_CORE_OPTIONS_VERSION: u32 = 52;
const SET_CORE_OPTIONS_V2: u32 = 67;

type Text = &'static CStr;

struct Choice {
    key: Text,
    name: Text,
    help: Text,
    category: Text,
    values: Vec<(Text, Text)>,
    default: Text,
}

#[repr(C)]
struct Variable {
    key: *const c_char,
    value: *const c_char,
}
#[repr(C)]
struct Category {
    key: *const c_char,
    name: *const c_char,
    help: *const c_char,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Value {
    value: *const c_char,
    label: *const c_char,
}
#[repr(C)]
struct Definition {
    key: *const c_char,
    name: *const c_char,
    name_in_category: *const c_char,
    help: *const c_char,
    help_in_category: *const c_char,
    category: *const c_char,
    values: [Value; 128],
    default: *const c_char,
}
#[repr(C)]
struct Definitions {
    categories: *const Category,
    definitions: *const Definition,
}

const CATEGORIES: [(Text, Text, Text); 4] = [
    (c"picture", c"Picture", c"Drawing size, quality and speed."),
    (c"controls", c"Buttons", c"What each button sends to the movie."),
    (c"movement", c"D-pad and sticks", c"Arrow keys, WASD or pointer, and the pointer's speed."),
    (c"cursor", c"Cursor", c"Look and size of the pointer on screen."),
];

const BUTTON_NAMES: [(Text, Text); 12] = [
    (c"feather_button_b", c"B"),
    (c"feather_button_a", c"A"),
    (c"feather_button_y", c"Y"),
    (c"feather_button_x", c"X"),
    (c"feather_button_l", c"L"),
    (c"feather_button_r", c"R"),
    (c"feather_button_l2", c"L2"),
    (c"feather_button_r2", c"R2"),
    (c"feather_button_select", c"Select"),
    (c"feather_button_start", c"Start"),
    (c"feather_button_l3", c"L3"),
    (c"feather_button_r3", c"R3"),
];

const BUFFER: Text = c"feather_frame_buffer";
const QUALITY: Text = c"feather_render_quality";
const LIMIT: Text = c"feather_picture_size";
const FIT: Text = c"feather_picture_scale";
const SKIP: Text = c"feather_skip_drawing";
const SIZE: Text = c"feather_cursor_size";
const STYLE: Text = c"feather_cursor_style";
const TIMEOUT: Text = c"feather_cursor_timeout";
const DPAD: Text = c"feather_dpad";
const LEFT: Text = c"feather_left_stick";
const RIGHT: Text = c"feather_right_stick";
const SPEED: Text = c"feather_pointer_speed";

const NOTHING: Text = c"Nothing";
const CLICK: Text = c"Left click";
const RIGHT_CLICK: Text = c"Right click";
const SWITCH: Text = c"Switch D-pad";

fn action_name(action: Action) -> Text {
    match action {
        Action::Nothing => NOTHING,
        Action::Click => CLICK,
        Action::RightClick => RIGHT_CLICK,
        Action::SwitchDpad => SWITCH,
        Action::Key(key) => KEYS[usize::from(key)].name.unwrap_or(NOTHING),
    }
}

fn plain(values: &[Text]) -> Vec<(Text, Text)> {
    values.iter().map(|value| (*value, *value)).collect()
}

static CHOICES: LazyLock<Vec<Choice>> = LazyLock::new(|| {
    let moves = [c"Pointer", c"Arrow keys", c"WASD", NOTHING];
    let mut choices = vec![
        Choice {
            key: QUALITY,
            name: c"Rendering quality",
            help: c"Smoothness of edges and scaled pictures. Higher levels take longer to draw.",
            category: c"picture",
            values: plain(&[c"Low", c"Medium", c"High", c"Best"]),
            default: if HANDHELD { c"Low" } else { c"High" },
        },
        Choice {
            key: LIMIT,
            name: c"Largest picture (Restart)",
            help: c"The movie is drawn as large as it fits in this size.",
            category: c"picture",
            values: plain(&[
                c"320x240", c"480x320", c"640x480", c"720x480", c"720x720", c"1024x768", c"1280x720", c"1280x960",
                c"1920x1080",
            ]),
            default: if HANDHELD { c"640x480" } else { c"1280x960" },
        },
        Choice {
            key: FIT,
            name: c"Drawing size (Restart)",
            help: c"Movie size draws small movies at their own size. Largest picture draws them bigger, so lines and text \
                    stay sharp, and takes longer.",
            category: c"picture",
            values: plain(&[c"Movie size", c"Largest picture"]),
            default: c"Movie size",
        },
        Choice {
            key: BUFFER,
            name: c"Frame buffer (Restart)",
            help: c"Frames prepared ahead to hide slow moments. Each one adds 1/60 of a second between a press and \
                    the picture.",
            category: c"picture",
            values: plain(&[c"0", c"1", c"2", c"3", c"4", c"5", c"6"]),
            default: if HANDHELD { c"3" } else { c"0" },
        },
        Choice {
            key: SKIP,
            name: c"Skip drawing when slow",
            help: c"Repeats the last picture after a slow one, so sound and game speed stay steady.",
            category: c"picture",
            values: plain(&[c"Enabled", c"Disabled"]),
            default: if HANDHELD { c"Enabled" } else { c"Disabled" },
        },
        Choice {
            key: DPAD,
            name: c"D-pad",
            help: c"The Switch D-pad button changes between this and the pointer while playing.",
            category: c"movement",
            values: plain(&[c"Arrow keys", c"WASD", c"Pointer", NOTHING]),
            default: c"Arrow keys",
        },
        Choice {
            key: LEFT,
            name: c"Left stick",
            help: c"What the left stick controls.",
            category: c"movement",
            values: plain(&moves),
            default: c"Pointer",
        },
        Choice {
            key: RIGHT,
            name: c"Right stick",
            help: c"What the right stick controls.",
            category: c"movement",
            values: plain(&moves),
            default: c"Pointer",
        },
        Choice {
            key: SPEED,
            name: c"Pointer speed",
            help: c"How fast the D-pad and sticks move the pointer.",
            category: c"movement",
            values: plain(&[c"50%", c"75%", c"100%", c"125%", c"150%", c"200%"]),
            default: c"100%",
        },
        Choice {
            key: STYLE,
            name: c"Cursor style",
            help: c"Shape of the pointer.",
            category: c"cursor",
            values: plain(&[c"Finger", c"Arrow", c"Crosshair"]),
            default: c"Finger",
        },
        Choice {
            key: SIZE,
            name: c"Cursor size",
            help: c"Size of the pointer.",
            category: c"cursor",
            values: plain(&[c"75%", c"100%", c"150%", c"200%"]),
            default: c"100%",
        },
        Choice {
            key: TIMEOUT,
            name: c"Hide idle cursor",
            help: c"Hides the pointer after it has been still for a while.",
            category: c"cursor",
            values: vec![
                (c"Never", c"Never"),
                (c"1", c"1 second"),
                (c"2", c"2 seconds"),
                (c"3", c"3 seconds"),
                (c"5", c"5 seconds"),
                (c"10", c"10 seconds"),
                (c"15", c"15 seconds"),
                (c"30", c"30 seconds"),
            ],
            default: c"Never",
        },
    ];
    let mut actions = vec![NOTHING, CLICK, RIGHT_CLICK, SWITCH];
    actions.extend(KEYS.iter().filter_map(|key| key.name));
    for ((key, name), (_, action)) in BUTTON_NAMES.into_iter().zip(BUTTONS) {
        choices.push(Choice {
            key,
            name,
            help: c"Key or mouse button sent to the movie. Switch D-pad turns the D-pad into the pointer and back.",
            category: c"controls",
            values: plain(&actions),
            default: action_name(action),
        });
    }
    choices
});

pub fn register(env: Env) {
    let mut version = 0u32;
    if !env(GET_CORE_OPTIONS_VERSION, (&mut version as *mut u32).cast()) || version < 2 {
        register_variables(env);
        return;
    }
    let mut categories: Vec<_> = CATEGORIES
        .iter()
        .map(|(key, name, help)| Category { key: key.as_ptr(), name: name.as_ptr(), help: help.as_ptr() })
        .collect();
    categories.push(Category { key: ptr::null(), name: ptr::null(), help: ptr::null() });
    let empty = Value { value: ptr::null(), label: ptr::null() };
    let mut definitions: Vec<_> = CHOICES
        .iter()
        .map(|choice| {
            let mut values = [empty; 128];
            for (slot, (value, label)) in values.iter_mut().zip(&choice.values) {
                *slot = Value { value: value.as_ptr(), label: label.as_ptr() };
            }
            Definition {
                key: choice.key.as_ptr(),
                name: choice.name.as_ptr(),
                name_in_category: ptr::null(),
                help: choice.help.as_ptr(),
                help_in_category: ptr::null(),
                category: choice.category.as_ptr(),
                values,
                default: choice.default.as_ptr(),
            }
        })
        .collect();
    definitions.push(Definition {
        key: ptr::null(),
        name: ptr::null(),
        name_in_category: ptr::null(),
        help: ptr::null(),
        help_in_category: ptr::null(),
        category: ptr::null(),
        values: [empty; 128],
        default: ptr::null(),
    });
    let mut all = Definitions { categories: categories.as_ptr(), definitions: definitions.as_ptr() };
    env(SET_CORE_OPTIONS_V2, (&mut all as *mut Definitions).cast());
}

fn register_variables(env: Env) {
    let texts: Vec<CString> = CHOICES
        .iter()
        .map(|choice| {
            let mut text = [choice.name.to_bytes(), b"; ", choice.default.to_bytes()].concat();
            for (value, _) in choice.values.iter().filter(|(value, _)| *value != choice.default) {
                text.push(b'|');
                text.extend(value.to_bytes());
            }
            CString::new(text).unwrap_or_default()
        })
        .collect();
    let mut variables: Vec<_> = CHOICES
        .iter()
        .zip(&texts)
        .map(|(choice, text)| Variable { key: choice.key.as_ptr(), value: text.as_ptr() })
        .collect();
    variables.push(Variable { key: ptr::null(), value: ptr::null() });
    env(SET_VARIABLES, variables.as_mut_ptr().cast());
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Move {
    Nothing,
    Arrows,
    Wasd,
    Pointer,
}

#[derive(Clone, Copy)]
pub struct Options {
    pub buffer_frames: usize,
    pub quality: StageQuality,
    pub limit: (u32, u32),
    pub fit: bool,
    pub skip_drawing: bool,
    pub cursor_style: Style,
    pub cursor_percent: usize,
    pub cursor_timeout: Option<Duration>,
    pub dpad: Move,
    pub left_stick: Move,
    pub right_stick: Move,
    pub pointer_speed: f32,
    pub buttons: [Action; 12],
}

fn value(env: Option<Env>, key: Text) -> String {
    let choice = CHOICES.iter().find(|choice| choice.key == key).expect("a registered option");
    let mut variable = Variable { key: key.as_ptr(), value: ptr::null() };
    let found = env.is_some_and(|env| env(GET_VARIABLE, (&mut variable as *mut Variable).cast()));
    let text = if found && !variable.value.is_null() {
        unsafe { CStr::from_ptr(variable.value) }
    } else {
        choice.default
    };
    let known = choice.values.iter().any(|(value, _)| *value == text);
    if known { text } else { choice.default }.to_string_lossy().into_owned()
}

impl Options {
    pub fn read(env: Option<Env>) -> Self {
        let get = |key| value(env, key);
        let number = |key| get(key).trim_end_matches('%').parse::<usize>().unwrap_or(0);
        let movement = |key| match get(key).as_str() {
            "Arrow keys" => Move::Arrows,
            "WASD" => Move::Wasd,
            "Pointer" => Move::Pointer,
            _ => Move::Nothing,
        };
        let action = |name: &str| match name {
            "Left click" => Action::Click,
            "Right click" => Action::RightClick,
            "Switch D-pad" => Action::SwitchDpad,
            _ => KEYS
                .iter()
                .position(|key| key.name.is_some_and(|key| key.to_bytes() == name.as_bytes()))
                .map_or(Action::Nothing, |key| Action::Key(key as u8)),
        };
        let limit = get(LIMIT);
        let (width, height) = limit.split_once('x').unwrap_or(("640", "480"));
        Self {
            buffer_frames: number(BUFFER),
            quality: match get(QUALITY).as_str() {
                "Low" => StageQuality::Low,
                "Medium" => StageQuality::Medium,
                "Best" => StageQuality::Best,
                _ => StageQuality::High,
            },
            limit: (width.parse().unwrap_or(640), height.parse().unwrap_or(480)),
            fit: get(FIT) == "Largest picture",
            skip_drawing: get(SKIP) == "Enabled",
            cursor_style: match get(STYLE).as_str() {
                "Arrow" => Style::Arrow,
                "Crosshair" => Style::Crosshair,
                _ => Style::Finger,
            },
            cursor_percent: number(SIZE),
            cursor_timeout: Some(number(TIMEOUT)).filter(|n| *n > 0).map(|n| Duration::from_secs(n as u64)),
            dpad: movement(DPAD),
            left_stick: movement(LEFT),
            right_stick: movement(RIGHT),
            pointer_speed: number(SPEED) as f32 / 100.0,
            buttons: BUTTON_NAMES.map(|(key, _)| action(&get(key))),
        }
    }
}

pub fn updated(env: Option<Env>) -> bool {
    let mut changed = false;
    env.is_some_and(|env| env(GET_VARIABLE_UPDATE, (&mut changed as *mut bool).cast())) && changed
}
