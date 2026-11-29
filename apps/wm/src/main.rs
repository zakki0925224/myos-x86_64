#![no_std]
#![no_main]

#[macro_use]
extern crate alloc;

mod bmp;
mod font;
mod theme;
mod window;

use alloc::{string::String, vec::Vec};
use bmp::Bitmap;
use core::mem::size_of;
use font::Font;
use libc_rs::*;
use window::Window;

const DEFAULT_CURSOR_PATH: &str = "/mnt/initramfs/sys/mouse_pointer.bmp";

const EVENT_ZERO: mouse_event = mouse_event {
    buttons: 0,
    is_abs: 0,
    _reserved: [0; 2],
    x: 0,
    y: 0,
};

fn load_cursor(path: &str) -> core::result::Result<Bitmap, String> {
    let file = File::open(path).map_err(|_| String::from("failed to open cursor image"))?;
    let mut data = vec![0; file.size()];
    file.read(&mut data)
        .map_err(|_| String::from("failed to read cursor image"))?;
    Bitmap::parse(&data).map_err(|e| format!("failed to parse cursor image: {}", e))
}

struct Cursor {
    layer: Layer,
    x: isize,
    y: isize,
    max_x: isize,
    max_y: isize,
}

impl Cursor {
    fn new(image: &Bitmap, screen_w: usize, screen_h: usize) -> Result<Self> {
        let x = screen_w / 2;
        let y = screen_h / 2;
        let layer = Layer::create(x, y, image.width, image.height, &image.pixels, true)?;

        Ok(Self {
            layer,
            x: x as isize,
            y: y as isize,
            max_x: screen_w as isize - 1,
            max_y: screen_h as isize - 1,
        })
    }

    fn apply(&mut self, e: &mouse_event) {
        if e.is_abs != 0 {
            self.x = e.x as isize;
            self.y = e.y as isize;
        } else {
            self.x += e.x as isize;
            self.y += e.y as isize;
        }

        self.x = self.x.clamp(0, self.max_x);
        self.y = self.y.clamp(0, self.max_y);
    }

    fn commit(&self) {
        let _ = self.layer.move_to(self.x as usize, self.y as usize);
    }

    fn pos(&self) -> (usize, usize) {
        (self.x as usize, self.y as usize)
    }
}

struct Client {
    pid: i32,
    live: Fd,
    path: String,
    events: Option<Fd>,
    event_path: String,
}

struct Drag {
    pid: i32,
    id: i32,
    dx: usize,
    dy: usize,
}

struct Wm {
    font: Option<Font>,
    screen_w: usize,
    screen_h: usize,
    windows: Vec<Window>, // back to front
    clients: Vec<Client>,
    pending: Vec<u8>,
    buttons: u8,
    drag: Option<Drag>,
    keyboard: Fd,
    focus: Option<(i32, i32)>, // (pid, window id)
    grabbed: bool,
}

impl Wm {
    fn find(&self, pid: i32, id: i32) -> Option<usize> {
        self.windows.iter().position(|w| w.pid == pid && w.id == id)
    }

    fn ensure_client(&mut self, pid: i32) -> bool {
        if self.clients.iter().any(|c| c.pid == pid) {
            return true;
        }

        let path = format!("{}{}", wm_path(WM_CLIENT_PATH_PREFIX), pid);
        let event_path = format!("{}{}", path, wm_path(WM_EVENT_PATH_SUFFIX));
        let Ok(live) = Fd::open(&path, OPEN_FLAG_READ | OPEN_FLAG_NONBLOCK) else {
            return false;
        };
        let events = Fd::open(&event_path, OPEN_FLAG_WRITE).ok();

        self.clients.push(Client {
            pid,
            live,
            path,
            events,
            event_path,
        });
        true
    }

    fn set_focus(&mut self, target: Option<(i32, i32)>) {
        let font = self.font.as_ref();
        for w in self.windows.iter_mut() {
            w.set_active(font, target == Some((w.pid, w.id)));
        }
        self.focus = target;

        let grab = target.is_some();
        if grab != self.grabbed {
            let cmd: &[u8] = if grab { b"grab" } else { b"release" };
            if self.keyboard.write(cmd).is_ok() {
                self.grabbed = grab;
            }
        }
    }

    fn drop_client(&mut self, index: usize) {
        let client = self.clients.remove(index);
        self.windows.retain(|w| w.pid != client.pid);
        if self.drag.as_ref().is_some_and(|d| d.pid == client.pid) {
            self.drag = None;
        }
        if self.focus.is_some_and(|(pid, _)| pid == client.pid) {
            self.set_focus(None);
        }
        let _ = unlink(&client.path);
        let _ = unlink(&client.event_path);
    }

    fn send_event(&self, pid: i32, event: wm_event) {
        let Some(events) = self
            .clients
            .iter()
            .find(|c| c.pid == pid)
            .and_then(|c| c.events.as_ref())
        else {
            return;
        };

        let bytes = unsafe {
            core::slice::from_raw_parts(
                &event as *const wm_event as *const u8,
                size_of::<wm_event>(),
            )
        };
        let _ = events.write(bytes);
    }

    fn handle_msg(&mut self, msg: &wm_msg) {
        if !self.ensure_client(msg.pid) {
            return;
        }

        match msg.type_ {
            WM_MSG_CREATE_WINDOW => {
                let title_len = msg
                    .title
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(msg.title.len());
                let title_bytes: Vec<u8> =
                    msg.title[..title_len].iter().map(|&c| c as u8).collect();
                let title = String::from_utf8_lossy(&title_bytes);

                match Window::create(
                    self.font.as_ref(),
                    msg.pid,
                    msg.window_id,
                    &title,
                    msg.x as usize,
                    msg.y as usize,
                    msg.width as usize,
                    msg.height as usize,
                ) {
                    Ok(w) => {
                        self.windows.push(w);
                        self.set_focus(Some((msg.pid, msg.window_id)));
                    }
                    Err(e) => println!("wm: failed to create window: {:?}", e),
                }
            }
            WM_MSG_DESTROY_WINDOW => {
                if let Some(i) = self.find(msg.pid, msg.window_id) {
                    self.windows.remove(i);
                    if self.focus == Some((msg.pid, msg.window_id)) {
                        self.set_focus(None);
                    }
                }
            }
            WM_MSG_ADD_CONTENT => {
                if let Some(i) = self.find(msg.pid, msg.window_id) {
                    self.windows[i].add_content(msg.layer_id, msg.height as usize);
                }
            }
            WM_MSG_REMOVE_CONTENT => {
                if let Some(w) = self
                    .windows
                    .iter_mut()
                    .find(|w| w.has_content(msg.layer_id))
                {
                    w.remove_content(msg.layer_id);
                }
            }
            _ => println!("wm: unknown message type: {}", msg.type_),
        }
    }

    fn read_server(&mut self, server: &Fd) {
        let mut buf = [0u8; 1024];
        while let Ok(n) = server.read(&mut buf) {
            if n == 0 {
                break;
            }
            self.pending.extend_from_slice(&buf[..n]);
        }

        let msg_len = size_of::<wm_msg>();
        let mut offset = 0;
        while self.pending.len() - offset >= msg_len {
            let msg = unsafe {
                core::ptr::read_unaligned(self.pending[offset..].as_ptr() as *const wm_msg)
            };
            self.handle_msg(&msg);
            offset += msg_len;
        }
        self.pending.drain(..offset);
    }

    fn raise_to_front(&mut self, index: usize) -> usize {
        let w = self.windows.remove(index);
        w.raise();
        self.windows.push(w);
        self.windows.len() - 1
    }

    fn handle_mouse(&mut self, e: &mouse_event, cursor: (usize, usize)) {
        let left = MOUSE_BUTTON_LEFT as u8;
        let pressed = e.buttons & left != 0 && self.buttons & left == 0;
        let released = e.buttons & left == 0 && self.buttons & left != 0;
        self.buttons = e.buttons;

        let (cx, cy) = cursor;
        if pressed {
            let Some(i) = self.windows.iter().rposition(|w| w.contains(cx, cy)) else {
                self.set_focus(None);
                return;
            };

            let i = self.raise_to_front(i);
            let target = (self.windows[i].pid, self.windows[i].id);
            self.set_focus(Some(target));

            let w = &self.windows[i];
            if w.in_close_button(cx, cy) {
                self.send_event(w.pid, window_event(WM_EVENT_CLOSE, w.id));
            } else if w.in_titlebar(cy) {
                self.drag = Some(Drag {
                    pid: w.pid,
                    id: w.id,
                    dx: cx - w.x,
                    dy: cy - w.y,
                });
            }
        }

        if released {
            self.drag = None;
        }
    }

    fn forward_keys(&self, keys: &[key_event]) {
        let Some((pid, id)) = self.focus else {
            return;
        };
        for key in keys {
            let mut event = window_event(WM_EVENT_KEY, id);
            event.key = *key;
            self.send_event(pid, event);
        }
    }

    fn apply_drag(&mut self, cursor: (usize, usize)) {
        let Some(drag) = &self.drag else {
            return;
        };
        let Some(i) = self.find(drag.pid, drag.id) else {
            self.drag = None;
            return;
        };

        let x = cursor
            .0
            .saturating_sub(drag.dx)
            .min(self.screen_w.saturating_sub(16));
        let y = cursor
            .1
            .saturating_sub(drag.dy)
            .min(self.screen_h.saturating_sub(16));
        self.windows[i].move_to(x, y);
    }
}

fn window_event(type_: u32, window_id: i32) -> wm_event {
    let mut event: wm_event = unsafe { core::mem::zeroed() };
    event.type_ = type_;
    event.window_id = window_id;
    event
}

fn wm_path(bytes: &[u8]) -> &str {
    core::str::from_utf8(bytes).unwrap().trim_end_matches('\0')
}

fn open_server() -> Result<(Fd, Fd)> {
    let path = wm_path(WM_SERVER_PATH);
    if mkfifo(path).is_err() {
        unlink(path)?;
        mkfifo(path)?;
    }
    let read = Fd::open(path, OPEN_FLAG_READ | OPEN_FLAG_NONBLOCK)?;
    let keep = Fd::open(path, OPEN_FLAG_WRITE)?;
    Ok((read, keep))
}

fn fail(msg: &str, err: LibcError) -> ! {
    println!("wm: {}: {:?}", msg, err);
    unsafe { exit(-1) }
}

#[unsafe(no_mangle)]
pub fn _start() {
    let args = parse_args!();
    let cursor_path = args.get(1).copied().unwrap_or(DEFAULT_CURSOR_PATH);

    become_layer_manager().unwrap_or_else(|e| fail("failed to claim layer manager", e));
    let (screen_w, screen_h) =
        screen_size().unwrap_or_else(|e| fail("failed to get screen size", e));
    let mouse = Fd::open("/dev/mouse", OPEN_FLAG_NONE)
        .unwrap_or_else(|e| fail("failed to open /dev/mouse", e));
    let cursor_image = load_cursor(cursor_path).unwrap_or_else(|msg| {
        println!("wm: {}: {}", msg, cursor_path);
        unsafe { exit(-1) }
    });
    let mut cursor = Cursor::new(&cursor_image, screen_w, screen_h)
        .unwrap_or_else(|e| fail("failed to create cursor", e));

    let (server, _server_keep) =
        open_server().unwrap_or_else(|e| fail("failed to open server pipe", e));
    let keyboard = Fd::open("/dev/keyboard", OPEN_FLAG_NONE)
        .unwrap_or_else(|e| fail("failed to open /dev/keyboard", e));

    let mut wm = Wm {
        font: Font::load(),
        screen_w,
        screen_h,
        windows: Vec::new(),
        clients: Vec::new(),
        pending: Vec::new(),
        buttons: 0,
        drag: None,
        keyboard,
        focus: None,
        grabbed: false,
    };
    if wm.font.is_none() {
        println!("wm: failed to load font");
    }

    let mut events = [EVENT_ZERO; 16];
    let mut keys: [key_event; 16] = unsafe { core::mem::zeroed() };

    loop {
        const CLIENTS: usize = 3;
        let mut fds: Vec<pollfd> = vec![mouse.poll_in(), server.poll_in(), wm.keyboard.poll_in()];
        fds.extend(wm.clients.iter().map(|c| c.live.poll_in()));
        if let Err(e) = poll(&mut fds, -1) {
            fail("poll failed", e);
        }

        if fds[1].revents != 0 {
            wm.read_server(&server);
        }

        for i in (0..fds.len() - CLIENTS).rev() {
            if fds[i + CLIENTS].revents != 0 {
                wm.drop_client(i);
            }
        }

        if fds[2].revents != 0 {
            let n = wm.keyboard.read_events(&mut keys).unwrap_or(0);
            wm.forward_keys(&keys[..n]);
        }

        if fds[0].revents != 0 {
            let n = mouse.read_events(&mut events).unwrap_or(0);
            for e in &events[..n] {
                cursor.apply(e);
                wm.handle_mouse(e, cursor.pos());
            }
            wm.apply_drag(cursor.pos());
            cursor.commit();
        }
    }
}
