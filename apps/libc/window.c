#include "window.h"

#include "stdio.h"
#include "stdlib.h"
#include "string.h"
#include "syscalls.h"
#include "wm.h"

static int wm_state = 0;  // 0: not tried, 1: connected, -1: no wm
static int wm_server_fd = -1;
static int wm_live_fd = -1;
static int wm_event_fd = -1;
static int next_window_id = 0;

static int wm_connect(void) {
    if (wm_state != 0) {
        return wm_state;
    }

    wm_state = -1;

    int server_fd = sys_open(WM_SERVER_PATH, OPEN_FLAG_WRITE);
    if (server_fd < 0) {
        return wm_state;
    }

    char path[32];
    snprintf(path, sizeof(path), "%s%d", WM_CLIENT_PATH_PREFIX, (int)sys_getpid());
    sys_mkfifo(path);
    int live_fd = sys_open(path, OPEN_FLAG_WRITE);
    if (live_fd < 0) {
        sys_unlink(path);
        sys_close(server_fd);
        return wm_state;
    }

    char event_path[40];
    snprintf(event_path, sizeof(event_path), "%s%s", path, WM_EVENT_PATH_SUFFIX);
    sys_mkfifo(event_path);
    wm_event_fd = sys_open(event_path, OPEN_FLAG_READ | OPEN_FLAG_NONBLOCK);

    wm_server_fd = server_fd;
    wm_live_fd = live_fd;
    wm_state = 1;
    return wm_state;
}

static void wm_send(uint32_t type, const component_descriptor* cdesc, int layer_id, size_t width, size_t height, const char* title) {
    if (wm_state != 1) {
        return;
    }

    wm_msg msg;
    memset(&msg, 0, sizeof(msg));
    msg.type = type;
    msg.pid = sys_getpid();
    msg.window_id = cdesc->window_id;
    msg.layer_id = layer_id;
    msg.x = cdesc->x;
    msg.y = cdesc->y;
    msg.width = width;
    msg.height = height;
    if (title != NULL) {
        strncpy(msg.title, title, WM_TITLE_LEN - 1);
    }

    sys_write(wm_server_fd, &msg, sizeof(msg));
}

int get_window_event(wm_event* event) {
    if (event == NULL || wm_event_fd < 0) {
        return 0;
    }

    int len = sys_read(wm_event_fd, event, sizeof(wm_event));
    if (len < 0) {
        return -1;
    }
    return len == sizeof(wm_event) ? 1 : 0;
}

int remove_component(component_descriptor* cdesc) {
    if (cdesc == NULL) {
        return -1;
    }

    if (cdesc->layer_id >= 0) {
        if (remove_layer(cdesc->layer_id) == -1) {
            return -1;
        }
        wm_send(WM_MSG_REMOVE_CONTENT, cdesc, cdesc->layer_id, 0, 0, NULL);
    } else {
        wm_send(WM_MSG_DESTROY_WINDOW, cdesc, -1, 0, 0, NULL);
    }

    free(cdesc);
    return 0;
}

component_descriptor* create_component_window(const char* title, size_t x_pos, size_t y_pos, size_t width, size_t height) {
    component_descriptor* cdesc = (component_descriptor*)malloc(sizeof(component_descriptor));
    if (cdesc == NULL) {
        return NULL;
    }

    cdesc->layer_id = -1;
    cdesc->window_id = next_window_id++;
    cdesc->x = x_pos;
    cdesc->y = y_pos;

    wm_connect();
    wm_send(WM_MSG_CREATE_WINDOW, cdesc, -1, width, height, title);
    return cdesc;
}

component_descriptor* create_component_image(component_descriptor* cdesc, size_t image_width, size_t image_height, uint8_t pixel_format, const void* framebuf) {
    if (cdesc == NULL || cdesc->layer_id >= 0 || framebuf == NULL) {
        return NULL;
    }

    component_descriptor* new_cdesc = (component_descriptor*)malloc(sizeof(component_descriptor));
    if (new_cdesc == NULL) {
        return NULL;
    }

    int layer_id = create_live_layer(cdesc->x, cdesc->y, image_width, image_height, pixel_format, framebuf, 0);
    if (layer_id < 0) {
        free(new_cdesc);
        return NULL;
    }

    *new_cdesc = *cdesc;
    new_cdesc->layer_id = layer_id;
    wm_send(WM_MSG_ADD_CONTENT, cdesc, layer_id, image_width, image_height, NULL);
    return new_cdesc;
}

static int send_create_layer(size_t x, size_t y, size_t width, size_t height, const void* framebuf, uint32_t flags, uint8_t pixel_format) {
    iomsg_create_layer msg = {
        .header = {.cmd_id = IOMSG_CMD_CREATE_LAYER,
                   .payload_size = sizeof(iomsg_create_layer) - sizeof(iomsg_header)},
        .x = x,
        .y = y,
        .width = width,
        .height = height,
        .framebuf = framebuf,
        .flags = flags,
        .pixel_format = pixel_format,
    };
    iomsg_reply_create_layer reply;

    if (sys_iomsg(&msg, &reply, sizeof(reply)) == -1) {
        return -1;
    }

    if (reply.header.cmd_id != IOMSG_CMD_CREATE_LAYER) {
        return -1;
    }

    return reply.layer_id;
}

int create_layer(size_t x, size_t y, size_t width, size_t height, const void* framebuf, uint32_t flags) {
    return send_create_layer(x, y, width, height, framebuf, flags & ~LAYER_FLAG_LIVE, 0);
}

int create_live_layer(size_t x, size_t y, size_t width, size_t height, uint8_t pixel_format, const void* framebuf, uint32_t flags) {
    return send_create_layer(x, y, width, height, framebuf, flags | LAYER_FLAG_LIVE, pixel_format);
}

int move_layer(int layer_id, size_t x, size_t y) {
    iomsg_move_layer msg = {
        .header = {.cmd_id = IOMSG_CMD_MOVE_LAYER,
                   .payload_size = sizeof(iomsg_move_layer) - sizeof(iomsg_header)},
        .layer_id = layer_id,
        .x = x,
        .y = y,
    };
    iomsg_header reply;

    if (sys_iomsg(&msg, &reply, sizeof(reply)) == -1) {
        return -1;
    }

    return reply.cmd_id == IOMSG_CMD_MOVE_LAYER ? 0 : -1;
}

int remove_layer(int layer_id) {
    iomsg_remove_layer msg = {
        .header = {.cmd_id = IOMSG_CMD_REMOVE_LAYER, .payload_size = sizeof(int)},
        .layer_id = layer_id,
    };
    iomsg_reply_remove_layer reply;

    if (sys_iomsg(&msg, &reply, sizeof(reply)) == -1) {
        return -1;
    }

    return reply.header.cmd_id == IOMSG_CMD_REMOVE_LAYER ? 0 : -1;
}

int raise_layer(int layer_id) {
    iomsg_raise_layer msg = {
        .header = {.cmd_id = IOMSG_CMD_RAISE_LAYER,
                   .payload_size = sizeof(iomsg_raise_layer) - sizeof(iomsg_header)},
        .layer_id = layer_id,
    };
    iomsg_header reply;

    if (sys_iomsg(&msg, &reply, sizeof(reply)) == -1) {
        return -1;
    }

    return reply.cmd_id == IOMSG_CMD_RAISE_LAYER ? 0 : -1;
}

int claim_layer_manager(void) {
    iomsg_claim_layer_manager msg = {
        .header = {.cmd_id = IOMSG_CMD_CLAIM_LAYER_MANAGER, .payload_size = 0},
    };
    iomsg_header reply;

    if (sys_iomsg(&msg, &reply, sizeof(reply)) == -1) {
        return -1;
    }

    return reply.cmd_id == IOMSG_CMD_CLAIM_LAYER_MANAGER ? 0 : -1;
}

int get_screen_size(size_t* width, size_t* height) {
    iomsg_get_screen_size msg = {
        .header = {.cmd_id = IOMSG_CMD_GET_SCREEN_SIZE, .payload_size = 0},
    };
    iomsg_reply_get_screen_size reply;

    if (sys_iomsg(&msg, &reply, sizeof(reply)) == -1) {
        return -1;
    }

    if (reply.header.cmd_id != IOMSG_CMD_GET_SCREEN_SIZE) {
        return -1;
    }

    *width = reply.width;
    *height = reply.height;
    return 0;
}
