#pragma once
#include <stdint.h>
#include <stddef.h>
// Caller owns one handle, must destroy once. All operations run on the main thread.
void *ss_virtual_create(uint32_t width,uint32_t height,uint32_t fps,uint32_t *display_id,char *error,size_t capacity);
void ss_virtual_destroy(void *handle);
