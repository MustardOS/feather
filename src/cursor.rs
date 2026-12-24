use crate::Video;

const HAND: [&[u8; 16]; 17] = [
    b"   ##           ",
    b"  #ww#          ",
    b"  #ww#          ",
    b"  #ww#          ",
    b"  #ww###        ",
    b"  #ww#ww###     ",
    b"  #ww#ww#ww###  ",
    b"  #wwwww#ww#ww# ",
    b"###wwwwwwwwwww# ",
    b"#ww#wwwwwwwwww# ",
    b" #wwwwwwwwwwww# ",
    b"  #wwwwwwwwwww# ",
    b"   #wwwwwwwww#  ",
    b"    #wwwwwwww#  ",
    b"     #wwwwww#   ",
    b"     #wwwwww#   ",
    b"     ########   ",
];

const ARROW: [&[u8; 16]; 17] = [
    b"#               ",
    b"##              ",
    b"#w#             ",
    b"#ww#            ",
    b"#www#           ",
    b"#wwww#          ",
    b"#wwwww#         ",
    b"#wwwwww#        ",
    b"#wwwwwww#       ",
    b"#wwwwwwww#      ",
    b"#wwww######     ",
    b"#ww#w#          ",
    b"#w# #w#         ",
    b"##  #ww#        ",
    b"#    #ww#       ",
    b"      ##        ",
    b"                ",
];

const CROSSHAIR: [&[u8; 16]; 17] = [
    b"      ###       ",
    b"      #w#       ",
    b"      #w#       ",
    b"      #w#       ",
    b"      #w#       ",
    b"      ###       ",
    b"######   ###### ",
    b"#wwww# # #wwww# ",
    b"######   ###### ",
    b"      ###       ",
    b"      #w#       ",
    b"      #w#       ",
    b"      #w#       ",
    b"      #w#       ",
    b"      ###       ",
    b"                ",
    b"                ",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Finger,
    Arrow,
    Crosshair,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub position: (i16, i16),
    pub style: Style,
    pub percent: usize,
}

// Save only the clipped rectangle under the cursor and restore it after the callback.
pub fn present(pixels: &mut [u32], width: u32, height: u32, cursor: Option<Cursor>, video: Video) {
    let pitch = width as usize * 4;
    let Some(cursor) = cursor else {
        video(pixels.as_ptr().cast(), width, height, pitch);
        return;
    };
    let (sprite, hot_x, hot_y) = match cursor.style {
        Style::Finger => (&HAND, 3, 0),
        Style::Arrow => (&ARROW, 0, 0),
        Style::Crosshair => (&CROSSHAIR, 7, 7),
    };
    let scale = cursor.percent;
    // Sample relative to the hotspot so shrinking a sprite cannot skip its tip.
    let scaled = |n: usize| (n * scale).div_ceil(100) as i64;
    let position = |v: i16, extent: u32| (i64::from(v) + 32768) * i64::from(extent - 1) / 65535;
    let cx = position(cursor.position.0, width);
    let cy = position(cursor.position.1, height);
    let left = cx - (hot_x * scale as i64 + 50) / 100;
    let top = cy - (hot_y * scale as i64 + 50) / 100;
    let sample = |coord: usize, center: i64, hot: i64, extent: usize| {
        (hot + ((coord as i64 - center) * 100).div_euclid(scale as i64))
            .clamp(0, extent as i64 - 1) as usize
    };
    let x0 = left.max(0) as usize;
    let y0 = top.max(0) as usize;
    let x1 = (left + scaled(sprite[0].len())).min(i64::from(width)) as usize;
    let y1 = (top + scaled(sprite.len())).min(i64::from(height)) as usize;
    let span = x1 - x0;
    let mut saved = [0u32; (16 * 2) * (17 * 2)]; // Largest size is 200%.
    for y in y0..y1 {
        let offset = (y - y0) * span;
        let start = y * width as usize + x0;
        let row = &mut pixels[start..start + span];
        saved[offset..offset + span].copy_from_slice(row);
        let mask = sprite[sample(y, cy, hot_y, sprite.len())];
        for (i, pixel) in row.iter_mut().enumerate() {
            match mask[sample(x0 + i, cx, hot_x, mask.len())] {
                b'w' => *pixel = 0xffffff,
                b'#' => *pixel = 0,
                _ => (),
            }
        }
    }
    video(pixels.as_ptr().cast(), width, height, pitch);
    for y in y0..y1 {
        let start = y * width as usize + x0;
        let offset = (y - y0) * span;
        pixels[start..start + span].copy_from_slice(&saved[offset..offset + span]);
    }
}
