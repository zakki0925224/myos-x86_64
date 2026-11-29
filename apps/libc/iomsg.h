#ifndef _IOMSG_H
#define _IOMSG_H

#include <stddef.h>
#include <stdint.h>

#define IOMSG_CMD_REMOVE_LAYER 0x80000000
#define IOMSG_CMD_CREATE_LAYER 0x80000003
#define IOMSG_CMD_MOVE_LAYER 0x80000004
#define IOMSG_CMD_GET_SCREEN_SIZE 0x80000005
#define IOMSG_CMD_RAISE_LAYER 0x80000006
#define IOMSG_CMD_CLAIM_LAYER_MANAGER 0x80000007

#define LAYER_FLAG_ALWAYS_ON_TOP 0x1
#define LAYER_FLAG_LIVE 0x2

typedef struct {
    uint32_t cmd_id;
    uint32_t payload_size;
} iomsg_header;

typedef struct {
    iomsg_header header;
} __attribute__((aligned(8))) _iomsg_with_header_only;

typedef struct {
    iomsg_header header;
    int layer_id;
} __attribute__((aligned(8))) _iomsg_with_layer_id;

typedef _iomsg_with_layer_id iomsg_remove_layer;
typedef _iomsg_with_header_only iomsg_reply_remove_layer;
typedef _iomsg_with_layer_id iomsg_reply_create_layer;

typedef struct {
    iomsg_header header;
    size_t x;
    size_t y;
    size_t width;
    size_t height;
    const void* framebuf;
    uint32_t flags;
    uint8_t pixel_format; // LAYER_FLAG_LIVE only
    char _reserved[3];
} __attribute__((aligned(8))) iomsg_create_layer;

typedef struct {
    iomsg_header header;
    int layer_id;
    char _reserved[4];
    size_t x;
    size_t y;
} __attribute__((aligned(8))) iomsg_move_layer;

typedef _iomsg_with_layer_id iomsg_raise_layer;
typedef _iomsg_with_header_only iomsg_claim_layer_manager;

typedef _iomsg_with_header_only iomsg_get_screen_size;

typedef struct {
    iomsg_header header;
    size_t width;
    size_t height;
} __attribute__((aligned(8))) iomsg_reply_get_screen_size;

#endif
