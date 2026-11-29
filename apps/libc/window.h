#ifndef _WINDOW_H
#define _WINDOW_H

#include <stddef.h>
#include <stdint.h>

#include "wm.h"

#define PIXEL_FORMAT_RGB 0
#define PIXEL_FORMAT_BGR 1
#define PIXEL_FORMAT_BGRA 2

typedef struct
{
    int layer_id;  // -1 for windows
    int window_id;
    size_t x;
    size_t y;
} component_descriptor;

int remove_component(component_descriptor* cdesc);
component_descriptor* create_component_window(const char* title, size_t x_pos, size_t y_pos, size_t width, size_t height);
int get_window_event(wm_event* event);
component_descriptor* create_component_image(component_descriptor* cdesc, size_t image_width, size_t image_height, uint8_t pixel_format, const void* framebuf);

int create_layer(size_t x, size_t y, size_t width, size_t height, const void* framebuf, uint32_t flags);
int create_live_layer(size_t x, size_t y, size_t width, size_t height, uint8_t pixel_format, const void* framebuf, uint32_t flags);
int move_layer(int layer_id, size_t x, size_t y);
int raise_layer(int layer_id);
int remove_layer(int layer_id);
int claim_layer_manager(void);
int get_screen_size(size_t* width, size_t* height);

#endif
