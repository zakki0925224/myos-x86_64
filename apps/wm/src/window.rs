use crate::{font::Font, theme::THEME};
use alloc::{string::String, vec::Vec};
use common::{color::ColorCode, graphic_info::PixelFormat};
use libc_rs::*;

pub const LAYER_FORMAT: PixelFormat = PixelFormat::Bgr;

const BORDER_WIDTH: usize = 2;
const TITLEBAR_X: usize = 4;
const TITLEBAR_Y: usize = 4;
const TITLEBAR_H: usize = 18;
const TITLE_X: usize = 7;
const TITLE_Y: usize = 7;
const CONTENT_X: usize = 4;
const CONTENT_Y: usize = 25;
const CONTENT_GAP: usize = 4;
const CLOSE_BUTTON_RIGHT: usize = 22;
const CLOSE_BUTTON_Y: usize = 6;
const CLOSE_BUTTON_W: usize = 16;
const CLOSE_BUTTON_H: usize = 14;

struct Content {
    layer_id: i32,
    rel_y: usize,
}

pub struct Window {
    pub pid: i32,
    pub id: i32,
    frame: Layer,
    pixels: PixelBuf, // must outlive `frame` (live layer source)
    title: String,
    active: bool,
    contents: Vec<Content>,
    pub x: usize,
    pub y: usize,
    w: usize,
    h: usize,
    next_content_y: usize,
}

struct PixelBuf {
    ptr: *mut u32,
    len: usize,
}

impl PixelBuf {
    fn new(len: usize) -> Result<Self> {
        let ptr = unsafe { malloc((len * 4) as u64) } as *mut u32;
        if ptr.is_null() {
            return Err(LibcError::Failed);
        }
        Ok(Self { ptr, len })
    }

    fn as_mut_slice(&mut self) -> &mut [u32] {
        unsafe { core::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

impl Drop for PixelBuf {
    fn drop(&mut self) {
        unsafe { free(self.ptr as *mut _) };
    }
}

fn fill_rect(
    buf: &mut [u32],
    buf_w: usize,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    color: ColorCode,
) {
    let color = color.to_color_code(LAYER_FORMAT);
    let buf_h = buf.len() / buf_w;
    for py in y..(y + h).min(buf_h) {
        for px in x..(x + w).min(buf_w) {
            buf[py * buf_w + px] = color;
        }
    }
}

fn draw_component(buf: &mut [u32], buf_w: usize, x: usize, y: usize, w: usize, h: usize) {
    let color1 = THEME.border_color1;
    let color2 = if THEME.border_flat {
        THEME.border_color1
    } else {
        THEME.border_color2
    };
    let bw = BORDER_WIDTH;

    fill_rect(buf, buf_w, x, y, w, h, THEME.component_back);
    fill_rect(buf, buf_w, x + w - bw, y + bw, bw, h - bw, color2);
    fill_rect(buf, buf_w, x + bw, y + h - bw, w - bw, bw, color2);
    fill_rect(buf, buf_w, x, y, w - bw, bw, color1);
    fill_rect(buf, buf_w, x, y, bw, h - bw, color1);
}

fn draw_frame(buf: &mut [u32], font: Option<&Font>, w: usize, h: usize, title: &str, active: bool) {
    let (titlebar_back, titlebar_fore) = if active {
        (THEME.titlebar_back, THEME.titlebar_fore)
    } else {
        (THEME.titlebar_inactive_back, THEME.titlebar_inactive_fore)
    };

    draw_component(buf, w, 0, 0, w, h);
    fill_rect(
        buf,
        w,
        TITLEBAR_X,
        TITLEBAR_Y,
        w - TITLEBAR_X * 2,
        TITLEBAR_H,
        titlebar_back,
    );

    let bx = w.saturating_sub(CLOSE_BUTTON_RIGHT);
    let by = CLOSE_BUTTON_Y;
    draw_component(buf, w, bx, by, CLOSE_BUTTON_W, CLOSE_BUTTON_H);

    if let Some(font) = font {
        if h >= TITLE_Y + font.height {
            let max_x = bx.saturating_sub(4);
            font.draw_str(buf, w, TITLE_X, TITLE_Y, max_x, title, titlebar_fore);

            let gx = bx + CLOSE_BUTTON_W.saturating_sub(font.width) / 2;
            let gy = by + CLOSE_BUTTON_H.saturating_sub(font.height) / 2;
            let max_x = bx + CLOSE_BUTTON_W;
            font.draw_str(buf, w, gx, gy, max_x, "x", THEME.component_fore);
        }
    }
}

impl Window {
    pub fn create(
        font: Option<&Font>,
        pid: i32,
        id: i32,
        title: &str,
        x: usize,
        y: usize,
        w: usize,
        h: usize,
    ) -> Result<Self> {
        let w = w.max(CONTENT_X * 2);
        let h = h.max(CONTENT_Y + CONTENT_X);
        let mut pixels = PixelBuf::new(w * h)?;
        draw_frame(pixels.as_mut_slice(), font, w, h, title, false);
        let frame = unsafe {
            Layer::create_live(
                x,
                y,
                w,
                h,
                PIXEL_FORMAT_BGRA as u8,
                pixels.ptr as *const u8,
                false,
            )
        }?;

        Ok(Self {
            pid,
            id,
            frame,
            pixels,
            title: String::from(title),
            active: false,
            contents: Vec::new(),
            x,
            y,
            w,
            h,
            next_content_y: CONTENT_Y,
        })
    }

    pub fn set_active(&mut self, font: Option<&Font>, active: bool) {
        if self.active == active {
            return;
        }
        self.active = active;
        let (w, h) = (self.w, self.h);
        draw_frame(self.pixels.as_mut_slice(), font, w, h, &self.title, active);
    }

    pub fn contains(&self, px: usize, py: usize) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }

    pub fn in_titlebar(&self, py: usize) -> bool {
        py >= self.y && py < self.y + CONTENT_Y
    }

    pub fn in_close_button(&self, px: usize, py: usize) -> bool {
        let bx = self.x + self.w.saturating_sub(CLOSE_BUTTON_RIGHT);
        let by = self.y + CLOSE_BUTTON_Y;
        px >= bx && py >= by && px < bx + CLOSE_BUTTON_W && py < by + CLOSE_BUTTON_H
    }

    pub fn has_content(&self, layer_id: i32) -> bool {
        self.contents.iter().any(|c| c.layer_id == layer_id)
    }

    pub fn add_content(&mut self, layer_id: i32, height: usize) {
        let rel_y = self.next_content_y;
        self.next_content_y += height + CONTENT_GAP;
        self.contents.push(Content { layer_id, rel_y });

        let _ = move_layer_by_id(layer_id, self.x + CONTENT_X, self.y + rel_y);
        let _ = raise_layer_by_id(layer_id);
    }

    pub fn remove_content(&mut self, layer_id: i32) {
        self.contents.retain(|c| c.layer_id != layer_id);
    }

    pub fn move_to(&mut self, x: usize, y: usize) {
        if (x, y) == (self.x, self.y) {
            return;
        }

        self.x = x;
        self.y = y;
        let _ = self.frame.move_to(x, y);
        for c in &self.contents {
            let _ = move_layer_by_id(c.layer_id, x + CONTENT_X, y + c.rel_y);
        }
    }

    pub fn raise(&self) {
        let _ = self.frame.raise();
        for c in &self.contents {
            let _ = raise_layer_by_id(c.layer_id);
        }
    }
}
