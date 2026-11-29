#ifndef _INPUT_H
#define _INPUT_H

#include <stdint.h>

#define MOUSE_BUTTON_LEFT 0x1
#define MOUSE_BUTTON_RIGHT 0x2
#define MOUSE_BUTTON_MIDDLE 0x4

typedef struct {
    uint8_t buttons;
    uint8_t is_abs;
    uint8_t _reserved[2];
    int32_t x;
    int32_t y;
} mouse_event;

// key_event.code (non-printable keys)
#define KEY_CODE_ESC 0
#define KEY_CODE_F1 1
#define KEY_CODE_F2 2
#define KEY_CODE_F3 3
#define KEY_CODE_F4 4
#define KEY_CODE_F5 5
#define KEY_CODE_F6 6
#define KEY_CODE_F7 7
#define KEY_CODE_F8 8
#define KEY_CODE_F9 9
#define KEY_CODE_F10 10
#define KEY_CODE_F11 11
#define KEY_CODE_F12 12
#define KEY_CODE_INSERT 16
#define KEY_CODE_HOME 17
#define KEY_CODE_PAGE_UP 18
#define KEY_CODE_DELETE 19
#define KEY_CODE_END 20
#define KEY_CODE_PAGE_DOWN 21
#define KEY_CODE_CURSOR_RIGHT 22
#define KEY_CODE_CURSOR_LEFT 23
#define KEY_CODE_CURSOR_DOWN 24
#define KEY_CODE_CURSOR_UP 25
#define KEY_CODE_LCTRL 43
#define KEY_CODE_LALT 45
#define KEY_CODE_SPACE 46
#define KEY_CODE_RALT 48
#define KEY_CODE_RCTRL 50
#define KEY_CODE_LSHIFT 51
#define KEY_CODE_TAB 53
#define KEY_CODE_BACKSPACE 54
#define KEY_CODE_ENTER 55
#define KEY_CODE_RSHIFT 56

typedef struct {
    uint16_t code;
    uint8_t pressed;
    uint8_t _reserved;
    uint32_t c;
} key_event;

#endif
