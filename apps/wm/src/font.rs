use crate::window::LAYER_FORMAT;
use common::color::ColorCode;

const FONT_BIN: &[u8] = include_bytes!("../../../third-party/font.psf");
const PSF2_MAGIC: u32 = 0x864ab572;
const PSF2_HAS_UNICODE_TABLE: u32 = 0x1;
const UNICODE_SEPARATOR: u8 = 0xff;
const UNICODE_SEQUENCE_START: u8 = 0xfe;

pub struct Font {
    pub width: usize,
    pub height: usize,
    header_size: usize,
    glyph_size: usize,
    glyph_count: usize,
    ascii: [u16; 128],
}

fn read_u32(offset: usize) -> u32 {
    u32::from_le_bytes(FONT_BIN[offset..offset + 4].try_into().unwrap())
}

fn utf8_len(lead: u8) -> usize {
    match lead {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    }
}

impl Font {
    pub fn load() -> Option<Self> {
        if FONT_BIN.len() < 32 || read_u32(0) != PSF2_MAGIC {
            return None;
        }

        let header_size = read_u32(8) as usize;
        let flags = read_u32(12);
        let glyph_count = read_u32(16) as usize;
        let glyph_size = read_u32(20) as usize;
        let height = read_u32(24) as usize;
        let width = read_u32(28) as usize;

        let mut ascii = [u16::MAX; 128];
        if flags & PSF2_HAS_UNICODE_TABLE == 0 {
            for (i, slot) in ascii.iter_mut().enumerate().take(glyph_count) {
                *slot = i as u16;
            }
        } else {
            let mut glyph = 0;
            let mut i = header_size + glyph_size * glyph_count;
            let mut in_sequence = false;
            while i < FONT_BIN.len() && glyph < glyph_count {
                let b = FONT_BIN[i];
                if b == UNICODE_SEPARATOR {
                    glyph += 1;
                    in_sequence = false;
                    i += 1;
                } else if b == UNICODE_SEQUENCE_START {
                    in_sequence = true;
                    i += 1;
                } else {
                    if !in_sequence && b < 0x80 && ascii[b as usize] == u16::MAX {
                        ascii[b as usize] = glyph as u16;
                    }
                    i += utf8_len(b);
                }
            }
        }

        Some(Self {
            width,
            height,
            header_size,
            glyph_size,
            glyph_count,
            ascii,
        })
    }

    fn glyph(&self, c: char) -> Option<&'static [u8]> {
        let code = c as usize;
        let index = if code < 128 {
            self.ascii[code]
        } else {
            u16::MAX
        };
        let index = if index == u16::MAX {
            self.ascii[b'?' as usize]
        } else {
            index
        } as usize;
        if index >= self.glyph_count {
            return None;
        }

        let offset = self.header_size + self.glyph_size * index;
        FONT_BIN.get(offset..offset + self.glyph_size)
    }

    pub fn draw_str(
        &self,
        buf: &mut [u32],
        buf_w: usize,
        x: usize,
        y: usize,
        max_x: usize,
        s: &str,
        color: ColorCode,
    ) {
        let color = color.to_color_code(LAYER_FORMAT);
        let row_bytes = self.width.div_ceil(8);
        let mut cx = x;

        for c in s.chars() {
            if cx + self.width > max_x {
                break;
            }
            let Some(glyph) = self.glyph(c) else {
                continue;
            };

            for row in 0..self.height {
                for col in 0..self.width {
                    let byte = glyph[row * row_bytes + col / 8];
                    if byte & (0x80 >> (col % 8)) != 0 {
                        if let Some(px) = buf.get_mut((y + row) * buf_w + cx + col) {
                            *px = color;
                        }
                    }
                }
            }
            cx += self.width;
        }
    }
}
