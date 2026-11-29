use super::{
    fb,
    font::FONT,
    multi_layer::{self, LayerId},
};
use crate::{
    error::Result,
    sync::mutex::Mutex,
    util::{
        self,
        ansi::{AnsiColor, AnsiEscapeStream, AnsiEvent, CsiSequence, SgrAttr},
    },
};
use alloc::vec::Vec;
use common::{
    color::ColorCode,
    geometry::{Point, Rect, Size},
};
use core::time::Duration;

const TAB_WIDTH: usize = 8;
const CURSOR_BLINK_INTERVAL: Duration = Duration::from_millis(200);

// Linux default VGA palette
const PALETTE: [ColorCode; 16] = [
    ColorCode::new_rgb(0x00, 0x00, 0x00),
    ColorCode::new_rgb(0xaa, 0x00, 0x00),
    ColorCode::new_rgb(0x00, 0xaa, 0x00),
    ColorCode::new_rgb(0xaa, 0x55, 0x00),
    ColorCode::new_rgb(0x00, 0x00, 0xaa),
    ColorCode::new_rgb(0xaa, 0x00, 0xaa),
    ColorCode::new_rgb(0x00, 0xaa, 0xaa),
    ColorCode::new_rgb(0xaa, 0xaa, 0xaa),
    ColorCode::new_rgb(0x55, 0x55, 0x55),
    ColorCode::new_rgb(0xff, 0x55, 0x55),
    ColorCode::new_rgb(0x55, 0xff, 0x55),
    ColorCode::new_rgb(0xff, 0xff, 0x55),
    ColorCode::new_rgb(0x55, 0x55, 0xff),
    ColorCode::new_rgb(0xff, 0x55, 0xff),
    ColorCode::new_rgb(0x55, 0xff, 0xff),
    ColorCode::new_rgb(0xff, 0xff, 0xff),
];

static FB_CONSOLE: Mutex<FrameBufferConsole> = Mutex::new(FrameBufferConsole::new());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Color {
    Default,
    Indexed(u8),
    Rgb(ColorCode),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Attr {
    fore: Color,
    back: Color,
    bold: bool,
    faint: bool,
    underline: bool,
    reverse: bool,
    hidden: bool,
}

impl Attr {
    const DEFAULT: Self = Self {
        fore: Color::Default,
        back: Color::Default,
        bold: false,
        faint: false,
        underline: false,
        reverse: false,
        hidden: false,
    };

    // blank cells keep the colors (and reverse) but no other rendition
    fn erase(&self) -> Self {
        Self {
            bold: false,
            faint: false,
            underline: false,
            hidden: false,
            ..*self
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    c: char,
    attr: Attr,
}

#[derive(Debug, Clone, Copy)]
struct SavedCursor {
    x: usize,
    y: usize,
    attr: Attr,
}

#[derive(Debug, Clone, Copy)]
struct PendingScroll {
    top: usize,
    bottom: usize,
    lines: usize,
}

struct FrameBufferConsole {
    default_back_color: ColorCode,
    default_fore_color: ColorCode,
    screen_size: Size,
    target_layer_id: Option<LayerId>,
    ansi_escape_stream: AnsiEscapeStream,
    cols: usize,
    rows: usize,
    cells: Vec<Cell>,
    tab_stops: Vec<bool>,
    cursor_x: usize,
    cursor_y: usize,
    wrap_pending: bool,
    attr: Attr,
    saved: Option<SavedCursor>,
    scroll_top: usize,
    scroll_bottom: usize,
    autowrap: bool,
    cursor_visible: bool,
    cursor_blink_on: bool,
    cursor_drawn: bool,
    last_blink: Duration,
    pending_scroll: Option<PendingScroll>,
}

impl FrameBufferConsole {
    const fn new() -> Self {
        Self {
            default_back_color: ColorCode::default(),
            default_fore_color: ColorCode::default(),
            screen_size: Size::new(0, 0),
            target_layer_id: None,
            ansi_escape_stream: AnsiEscapeStream::new(),
            cols: 0,
            rows: 0,
            cells: Vec::new(),
            tab_stops: Vec::new(),
            cursor_x: 0,
            cursor_y: 0,
            wrap_pending: false,
            attr: Attr::DEFAULT,
            saved: None,
            scroll_top: 0,
            scroll_bottom: 0,
            autowrap: true,
            cursor_visible: true,
            cursor_blink_on: true,
            cursor_drawn: false,
            last_blink: Duration::ZERO,
            pending_scroll: None,
        }
    }

    fn is_ready(&self) -> bool {
        self.cols > 0 && self.rows > 0
    }

    fn init(&mut self, back_color: ColorCode, fore_color: ColorCode) -> Result<()> {
        self.default_back_color = back_color;
        self.default_fore_color = fore_color;
        self.resize()?;
        self.reset();
        Ok(())
    }

    fn set_target_layer_id(&mut self, layer_id: LayerId) -> Result<()> {
        self.target_layer_id = Some(layer_id);
        self.resize()?;
        self.redraw_all()
    }

    // keeps the top-left part of the screen
    fn resize(&mut self) -> Result<()> {
        self.screen_size = match &self.target_layer_id {
            Some(layer_id) => multi_layer::layer_info(*layer_id)?.size,
            None => fb::resolution()?,
        };

        let (f_w, f_h) = FONT.wh();
        let cols = self.screen_size.width / f_w;
        let rows = self.screen_size.height / f_h;
        let blank = Cell {
            c: ' ',
            attr: Attr::DEFAULT,
        };

        let mut cells = Vec::with_capacity(cols * rows);
        for y in 0..rows {
            for x in 0..cols {
                let cell = if x < self.cols && y < self.rows {
                    self.cells[y * self.cols + x]
                } else {
                    blank
                };
                cells.push(cell);
            }
        }

        self.cells = cells;
        self.cols = cols;
        self.rows = rows;
        self.tab_stops = (0..cols).map(|x| x % TAB_WIDTH == 0).collect();
        self.cursor_x = self.cursor_x.min(cols.saturating_sub(1));
        self.cursor_y = self.cursor_y.min(rows.saturating_sub(1));
        self.scroll_top = 0;
        self.scroll_bottom = rows.saturating_sub(1);
        self.pending_scroll = None;
        self.cursor_drawn = false;
        Ok(())
    }

    fn reset(&mut self) {
        self.attr = Attr::DEFAULT;
        self.saved = None;
        self.cursor_x = 0;
        self.cursor_y = 0;
        self.wrap_pending = false;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows.saturating_sub(1);
        self.autowrap = true;
        self.cursor_visible = true;
        self.tab_stops = (0..self.cols).map(|x| x % TAB_WIDTH == 0).collect();
        self.ansi_escape_stream = AnsiEscapeStream::new();
        self.erase_cells(0, self.cells.len());
        let _ = self.redraw_all();
    }

    fn write_str(&mut self, s: &str) -> Result<()> {
        if !self.is_ready() {
            return Ok(());
        }

        self.erase_cursor()?;
        for c in s.chars() {
            self.write_char(c)?;
        }
        self.flush_scroll()?;

        self.cursor_blink_on = true;
        self.last_blink = util::time::global_uptime();
        self.draw_cursor()
    }

    fn write_char(&mut self, c: char) -> Result<()> {
        match c {
            '\n' | '\x0b' | '\x0c' => {
                self.carriage_return();
                return self.line_feed();
            }
            '\r' => {
                self.carriage_return();
                return Ok(());
            }
            '\t' => {
                self.tab();
                return Ok(());
            }
            '\x08' => {
                self.wrap_pending = false;
                self.cursor_x = self.cursor_x.saturating_sub(1);
                return Ok(());
            }
            _ => (),
        }

        match self.ansi_escape_stream.push(c) {
            AnsiEvent::Print => self.put_char(c),
            AnsiEvent::Consumed => Ok(()),
            AnsiEvent::Esc(c) => self.exec_esc(c),
            AnsiEvent::Csi(seq) => self.exec_csi(seq),
        }
    }

    fn put_char(&mut self, c: char) -> Result<()> {
        if self.wrap_pending {
            self.wrap_pending = false;
            self.carriage_return();
            self.line_feed()?;
        }

        let (x, y) = (self.cursor_x, self.cursor_y);
        self.cells[y * self.cols + x] = Cell { c, attr: self.attr };
        self.draw_cell(x, y)?;

        if x + 1 < self.cols {
            self.cursor_x += 1;
        } else if self.autowrap {
            self.wrap_pending = true;
        }

        Ok(())
    }

    fn carriage_return(&mut self) {
        self.cursor_x = 0;
        self.wrap_pending = false;
    }

    fn line_feed(&mut self) -> Result<()> {
        self.wrap_pending = false;
        if self.cursor_y == self.scroll_bottom {
            self.scroll_up(self.scroll_top, self.scroll_bottom, 1)
        } else {
            if self.cursor_y + 1 < self.rows {
                self.cursor_y += 1;
            }
            Ok(())
        }
    }

    fn reverse_index(&mut self) -> Result<()> {
        self.wrap_pending = false;
        if self.cursor_y == self.scroll_top {
            self.scroll_down(self.scroll_top, self.scroll_bottom, 1)
        } else {
            self.cursor_y = self.cursor_y.saturating_sub(1);
            Ok(())
        }
    }

    fn tab(&mut self) {
        self.wrap_pending = false;
        let last = self.cols - 1;
        while self.cursor_x < last {
            self.cursor_x += 1;
            if self.tab_stops[self.cursor_x] {
                break;
            }
        }
    }

    fn move_cursor(&mut self, x: usize, y: usize) {
        self.wrap_pending = false;
        self.cursor_x = x.min(self.cols - 1);
        self.cursor_y = y.min(self.rows - 1);
    }

    fn exec_esc(&mut self, c: char) -> Result<()> {
        match c {
            '7' => self.save_cursor(),
            '8' => self.restore_cursor(),
            'D' => return self.line_feed(),
            'E' => {
                self.carriage_return();
                return self.line_feed();
            }
            'M' => return self.reverse_index(),
            'H' => self.tab_stops[self.cursor_x] = true,
            'c' => self.reset(),
            _ => (),
        }
        Ok(())
    }

    fn exec_csi(&mut self, seq: CsiSequence) -> Result<()> {
        let (x, y) = (self.cursor_x, self.cursor_y);
        let cols = self.cols;

        match seq {
            CsiSequence::CursorUp(n) => self.move_cursor(x, y.saturating_sub(n as usize)),
            CsiSequence::CursorDown(n) => self.move_cursor(x, y.saturating_add(n as usize)),
            CsiSequence::CursorRight(n) => self.move_cursor(x.saturating_add(n as usize), y),
            CsiSequence::CursorLeft(n) => self.move_cursor(x.saturating_sub(n as usize), y),
            CsiSequence::CursorNextLineHead(n) => {
                self.move_cursor(0, y.saturating_add(n as usize))
            }
            CsiSequence::CursorPrevLineHead(n) => {
                self.move_cursor(0, y.saturating_sub(n as usize))
            }
            CsiSequence::CursorColumn(n) => self.move_cursor(n as usize - 1, y),
            CsiSequence::CursorRow(n) => self.move_cursor(x, n as usize - 1),
            CsiSequence::CursorPosition { row, col } => {
                self.move_cursor(col as usize - 1, row as usize - 1)
            }
            CsiSequence::ScrollUp(n) => {
                self.scroll_up(self.scroll_top, self.scroll_bottom, n as usize)?
            }
            CsiSequence::ScrollDown(n) => {
                self.scroll_down(self.scroll_top, self.scroll_bottom, n as usize)?
            }
            CsiSequence::ClearScreenAfterCursor => {
                self.erase_and_draw(y * cols + x, self.cells.len())?
            }
            CsiSequence::ClearScreenBeforeCursor => self.erase_and_draw(0, y * cols + x + 1)?,
            CsiSequence::ClearScreenAll => self.erase_and_draw(0, self.cells.len())?,
            CsiSequence::ClearRowAfterCursor => self.erase_and_draw(y * cols + x, (y + 1) * cols)?,
            CsiSequence::ClearRowBeforeCursor => self.erase_and_draw(y * cols, y * cols + x + 1)?,
            CsiSequence::ClearRowAll => self.erase_and_draw(y * cols, (y + 1) * cols)?,
            CsiSequence::EraseChars(n) => {
                let end = (x + n as usize).min(cols);
                self.erase_and_draw(y * cols + x, y * cols + end)?
            }
            CsiSequence::InsertChars(n) => {
                let n = (n as usize).min(cols - x);
                let row = y * cols;
                self.cells.copy_within(row + x..row + cols - n, row + x + n);
                self.erase_and_draw(row + x, row + x + n)?;
                self.draw_range(row + x + n, row + cols)?;
            }
            CsiSequence::DeleteChars(n) => {
                let n = (n as usize).min(cols - x);
                let row = y * cols;
                self.cells.copy_within(row + x + n..row + cols, row + x);
                self.draw_range(row + x, row + cols - n)?;
                self.erase_and_draw(row + cols - n, row + cols)?;
            }
            CsiSequence::InsertLines(n) => {
                if (self.scroll_top..=self.scroll_bottom).contains(&y) {
                    self.scroll_down(y, self.scroll_bottom, n as usize)?;
                    self.carriage_return();
                }
            }
            CsiSequence::DeleteLines(n) => {
                if (self.scroll_top..=self.scroll_bottom).contains(&y) {
                    self.scroll_up(y, self.scroll_bottom, n as usize)?;
                    self.carriage_return();
                }
            }
            CsiSequence::SetScrollRegion { top, bottom } => {
                let top = (top.max(1) as usize - 1).min(self.rows - 1);
                let bottom = match bottom as usize {
                    0 => self.rows - 1,
                    b => (b - 1).min(self.rows - 1),
                };
                if top < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                    self.move_cursor(0, 0);
                }
            }
            CsiSequence::SaveCursor => self.save_cursor(),
            CsiSequence::RestoreCursor => self.restore_cursor(),
            CsiSequence::TabClear(0) => self.tab_stops[x] = false,
            CsiSequence::TabClear(3) => self.tab_stops.fill(false),
            CsiSequence::TabClear(_) => (),
            CsiSequence::DecPrivateMode { mode: 7, set } => {
                self.autowrap = set;
                if !set {
                    self.wrap_pending = false;
                }
            }
            CsiSequence::DecPrivateMode { mode: 25, set } => self.cursor_visible = set,
            CsiSequence::DecPrivateMode { .. } => (),
            CsiSequence::Sgr(params) => {
                for attr in params.sgr() {
                    self.exec_sgr(attr);
                }
            }
        }

        Ok(())
    }

    fn exec_sgr(&mut self, attr: SgrAttr) {
        let a = &mut self.attr;
        match attr {
            SgrAttr::Reset => *a = Attr::DEFAULT,
            SgrAttr::Bold => a.bold = true,
            SgrAttr::Faint => a.faint = true,
            SgrAttr::Underline => a.underline = true,
            SgrAttr::Reverse => a.reverse = true,
            SgrAttr::Hidden => a.hidden = true,
            SgrAttr::NormalIntensity => {
                a.bold = false;
                a.faint = false;
            }
            SgrAttr::NoUnderline => a.underline = false,
            SgrAttr::NoReverse => a.reverse = false,
            SgrAttr::NoHidden => a.hidden = false,
            SgrAttr::Fore(color) => a.fore = Color::from(color),
            SgrAttr::Back(color) => a.back = Color::from(color),
            SgrAttr::DefaultFore => a.fore = Color::Default,
            SgrAttr::DefaultBack => a.back = Color::Default,
            SgrAttr::Blink | SgrAttr::NoBlink | SgrAttr::Unsupported(_) => (),
        }
    }

    fn save_cursor(&mut self) {
        self.saved = Some(SavedCursor {
            x: self.cursor_x,
            y: self.cursor_y,
            attr: self.attr,
        });
    }

    fn restore_cursor(&mut self) {
        let saved = self.saved.unwrap_or(SavedCursor {
            x: 0,
            y: 0,
            attr: Attr::DEFAULT,
        });
        self.move_cursor(saved.x, saved.y);
        self.attr = saved.attr;
    }

    // cells

    fn erase_cells(&mut self, start: usize, end: usize) {
        let blank = Cell {
            c: ' ',
            attr: self.attr.erase(),
        };
        self.cells[start..end].fill(blank);
    }

    fn erase_and_draw(&mut self, start: usize, end: usize) -> Result<()> {
        let end = end.min(self.cells.len());
        if start >= end {
            return Ok(());
        }
        self.erase_cells(start, end);
        self.draw_range(start, end)
    }

    fn scroll_up(&mut self, top: usize, bottom: usize, n: usize) -> Result<()> {
        let cols = self.cols;
        let n = n.min(bottom - top + 1);
        self.cells
            .copy_within((top + n) * cols..(bottom + 1) * cols, top * cols);
        self.erase_cells((bottom + 1 - n) * cols, (bottom + 1) * cols);

        match &mut self.pending_scroll {
            Some(p) if p.top == top && p.bottom == bottom => p.lines += n,
            _ => {
                self.flush_scroll()?;
                self.pending_scroll = Some(PendingScroll {
                    top,
                    bottom,
                    lines: n,
                });
            }
        }
        Ok(())
    }

    fn scroll_down(&mut self, top: usize, bottom: usize, n: usize) -> Result<()> {
        self.flush_scroll()?;

        let cols = self.cols;
        let n = n.min(bottom - top + 1);
        self.cells
            .copy_within(top * cols..(bottom + 1 - n) * cols, (top + n) * cols);
        self.erase_cells(top * cols, (top + n) * cols);

        let (f_w, f_h) = FONT.wh();
        let moved = bottom + 1 - top - n;
        if moved > 0 {
            self.copy_rect(
                Point::new(0, top * f_h),
                Point::new(0, (top + n) * f_h),
                Size::new(cols * f_w, moved * f_h),
            )?;
        }
        self.draw_range(top * cols, (top + n) * cols)
    }

    // rendering

    fn flush_scroll(&mut self) -> Result<()> {
        let Some(PendingScroll { top, bottom, lines }) = self.pending_scroll.take() else {
            return Ok(());
        };

        let (f_w, f_h) = FONT.wh();
        let cols = self.cols;
        let lines = lines.min(bottom - top + 1);
        let moved = bottom + 1 - top - lines;
        if moved > 0 {
            self.copy_rect(
                Point::new(0, (top + lines) * f_h),
                Point::new(0, top * f_h),
                Size::new(cols * f_w, moved * f_h),
            )?;
        }
        self.draw_range((bottom + 1 - lines) * cols, (bottom + 1) * cols)
    }

    fn resolve(&self, attr: Attr) -> (ColorCode, ColorCode) {
        let mut fore = match attr.fore {
            Color::Default if attr.bold => brighten(self.default_fore_color),
            Color::Default => self.default_fore_color,
            Color::Indexed(n) if attr.bold && n < 8 => PALETTE[n as usize + 8],
            Color::Indexed(n) => indexed_color(n),
            Color::Rgb(c) => c,
        };
        let mut back = match attr.back {
            Color::Default => self.default_back_color,
            Color::Indexed(n) => indexed_color(n),
            Color::Rgb(c) => c,
        };

        if attr.faint {
            fore = ColorCode::new_rgb(fore.r / 2, fore.g / 2, fore.b / 2);
        }
        if attr.reverse {
            core::mem::swap(&mut fore, &mut back);
        }
        if attr.hidden {
            fore = back;
        }
        (fore, back)
    }

    fn draw_range(&mut self, start: usize, end: usize) -> Result<()> {
        self.flush_scroll()?;
        for i in start..end {
            self.draw_cell(i % self.cols, i / self.cols)?;
        }
        Ok(())
    }

    fn draw_cell(&mut self, x: usize, y: usize) -> Result<()> {
        self.flush_scroll()?;

        let (f_w, f_h) = FONT.wh();
        let cell = self.cells[y * self.cols + x];
        let (fore, back) = self.resolve(cell.attr);
        let point = Point::new(x * f_w, y * f_h);
        self.draw_char(point, cell.c, fore, back)?;

        if cell.attr.underline && !cell.attr.hidden {
            self.draw_rect(Rect::new(point.x, point.y + f_h - 1, f_w, 1), fore)?;
        }
        Ok(())
    }

    fn redraw_all(&mut self) -> Result<()> {
        self.pending_scroll = None;
        self.cursor_drawn = false;
        self.draw_range(0, self.cells.len())?;
        self.draw_cursor()
    }

    fn draw_cursor(&mut self) -> Result<()> {
        if !self.cursor_visible || !self.cursor_blink_on || !self.is_ready() {
            return Ok(());
        }

        let (f_w, f_h) = FONT.wh();
        let (x, y) = (self.cursor_x, self.cursor_y);
        let (fore, _) = self.resolve(self.cells[y * self.cols + x].attr);
        let h = if f_h < 10 { 1 } else { 2 };
        self.draw_rect(Rect::new(x * f_w, y * f_h + f_h - h, f_w, h), fore)?;
        self.cursor_drawn = true;
        Ok(())
    }

    fn erase_cursor(&mut self) -> Result<()> {
        if !self.cursor_drawn {
            return Ok(());
        }
        self.cursor_drawn = false;
        self.draw_cell(self.cursor_x, self.cursor_y)
    }

    fn blink(&mut self) -> Result<()> {
        if !self.cursor_visible || !self.is_ready() {
            return Ok(());
        }

        let now = util::time::global_uptime();
        if now.is_zero() || now.saturating_sub(self.last_blink) < CURSOR_BLINK_INTERVAL {
            return Ok(());
        }
        self.last_blink = now;

        self.cursor_blink_on = !self.cursor_blink_on;
        if self.cursor_blink_on {
            self.draw_cursor()
        } else {
            self.erase_cursor()
        }
    }

    // drawing targets

    fn draw_rect(&self, rect: Rect, color: ColorCode) -> Result<()> {
        if let Some(layer_id) = &self.target_layer_id {
            multi_layer::draw_layer(*layer_id, |l| l.draw_rect(rect, color))?;
        } else {
            fb::draw_rect(rect, color)?;
        }

        Ok(())
    }

    fn copy_rect(&self, src: Point, dst: Point, size: Size) -> Result<()> {
        if let Some(layer_id) = &self.target_layer_id {
            multi_layer::draw_layer(*layer_id, |l| l.copy_rect(src, dst, size))?;
        } else {
            fb::copy_rect(src, dst, size)?;
        }

        Ok(())
    }

    fn draw_char(
        &self,
        point: Point,
        c: char,
        fore_color: ColorCode,
        back_color: ColorCode,
    ) -> Result<()> {
        if let Some(layer_id) = &self.target_layer_id {
            multi_layer::draw_layer(*layer_id, |l| l.draw_char(point, c, fore_color, back_color))?;
        } else {
            fb::draw_char(point, c, fore_color, back_color)?;
        }

        Ok(())
    }
}

impl From<AnsiColor> for Color {
    fn from(color: AnsiColor) -> Self {
        match color {
            AnsiColor::Indexed(n) => Self::Indexed(n),
            AnsiColor::Rgb(r, g, b) => Self::Rgb(ColorCode::new_rgb(r, g, b)),
        }
    }
}

fn brighten(c: ColorCode) -> ColorCode {
    match PALETTE.iter().position(|p| *p == c) {
        Some(i) if i < 8 => PALETTE[i + 8],
        _ => c,
    }
}

fn indexed_color(n: u8) -> ColorCode {
    const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

    match n {
        0..=15 => PALETTE[n as usize],
        16..=231 => {
            let n = (n - 16) as usize;
            ColorCode::new_rgb(
                CUBE_LEVELS[n / 36],
                CUBE_LEVELS[n / 6 % 6],
                CUBE_LEVELS[n % 6],
            )
        }
        _ => {
            let v = 8 + (n - 232) * 10; // grayscale ramp
            ColorCode::new_rgb(v, v, v)
        }
    }
}

pub fn init(back_color: ColorCode, fore_color: ColorCode) -> Result<()> {
    FB_CONSOLE.try_lock()?.init(back_color, fore_color)
}

pub fn set_target_layer_id(layer_id: LayerId) -> Result<()> {
    FB_CONSOLE.try_lock()?.set_target_layer_id(layer_id)
}

pub fn write_str(s: &str) -> Result<()> {
    let _ = FB_CONSOLE.try_lock()?.write_str(s);
    Ok(())
}

pub fn blink_cursor() -> Result<()> {
    FB_CONSOLE.try_lock()?.blink()
}
