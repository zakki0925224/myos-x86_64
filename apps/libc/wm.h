#ifndef _WM_H
#define _WM_H

#include <stdint.h>

#include "input.h"

#define WM_SERVER_PATH "/wm"
#define WM_CLIENT_PATH_PREFIX "/wm."
#define WM_EVENT_PATH_SUFFIX ".ev"
#define WM_TITLE_LEN 64

#define WM_MSG_CREATE_WINDOW 1
#define WM_MSG_DESTROY_WINDOW 2
#define WM_MSG_ADD_CONTENT 3
#define WM_MSG_REMOVE_CONTENT 4

#define WM_EVENT_CLOSE 1
#define WM_EVENT_KEY 2

typedef struct {
    uint32_t type;
    int32_t pid;
    int32_t window_id;
    int32_t layer_id;
    uint64_t x;
    uint64_t y;
    uint64_t width;
    uint64_t height;
    char title[WM_TITLE_LEN];
} wm_msg;

typedef struct {
    uint32_t type;
    int32_t window_id;
    key_event key;  // WM_EVENT_KEY
} wm_event;

#endif
