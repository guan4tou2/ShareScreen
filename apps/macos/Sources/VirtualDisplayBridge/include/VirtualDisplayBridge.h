#pragma once
#include <stdint.h>
#include <stddef.h>
// Caller owns one handle, must destroy once. All operations run on the main thread.
// width x height are pixels: the three 16:9 sizes, or a width multiple of 16 and height multiple
// of 8 from 480 to 4096 with at most 3840x2160 pixels. hidpi asks for a 2x mode (points = pixels / 2).
void *ss_virtual_create(uint32_t width,uint32_t height,uint32_t fps,int hidpi,uint32_t *display_id,char *error,size_t capacity);
void ss_virtual_destroy(void *handle);
