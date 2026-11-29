use common::color::ColorCode;

pub const THEME: Theme = CLASSIC_THEME;

#[allow(unused)]
const LEGACY_BLACK: ColorCode = ColorCode::BLACK;
#[allow(unused)]
const LEGACY_GREEN: ColorCode = ColorCode::new_rgb(0x00, 0xaa, 0x00);

#[allow(unused)]
const LEGACY_THEME: Theme = Theme {
    component_back: LEGACY_BLACK,
    component_fore: LEGACY_GREEN,
    border_color1: LEGACY_GREEN,
    border_color2: LEGACY_GREEN,
    border_flat: true,
    titlebar_back: LEGACY_BLACK,
    titlebar_fore: LEGACY_GREEN,
    titlebar_inactive_back: LEGACY_BLACK,
    titlebar_inactive_fore: ColorCode::new_rgb(0x00, 0x55, 0x00),
};

#[allow(unused)]
const CLASSIC_THEME: Theme = Theme {
    component_back: ColorCode::new_rgb(0xd4, 0xd0, 0xc8),
    component_fore: ColorCode::BLACK,
    border_color1: ColorCode::WHITE,
    border_color2: ColorCode::new_rgb(0x79, 0x75, 0x71),
    border_flat: false,
    titlebar_back: ColorCode::new_rgb(0x0a, 0x24, 0x6a),
    titlebar_fore: ColorCode::WHITE,
    titlebar_inactive_back: ColorCode::new_rgb(0x80, 0x80, 0x80),
    titlebar_inactive_fore: ColorCode::new_rgb(0xd4, 0xd0, 0xc8),
};

pub struct Theme {
    pub component_back: ColorCode,
    pub component_fore: ColorCode,
    pub border_color1: ColorCode, // left, top
    pub border_color2: ColorCode, // right, bottom
    pub border_flat: bool,
    pub titlebar_back: ColorCode,
    pub titlebar_fore: ColorCode,
    pub titlebar_inactive_back: ColorCode,
    pub titlebar_inactive_fore: ColorCode,
}
