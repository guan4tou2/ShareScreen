#pragma once
#include <algorithm>
#include <cstdint>
#include <cstring>

#include "aspect_fit.hpp"

// Pure geometry and pixel code for drawing the sender's cursor over the video.
// No Windows headers: the same file is compiled and checked on the build host.
namespace sharescreen {
constexpr int kCursorMaxEdge = 48;
constexpr int kArrowWidth = 12;
constexpr int kArrowHeight = 19;

struct CursorRect {
    int x, y, width, height;
    bool empty() const { return width <= 0 || height <= 0; }
};

inline int64_t floor_div(int64_t a, int64_t b) { return a / b - ((a % b != 0) && ((a < 0) != (b < 0)) ? 1 : 0); }
inline int64_t ceil_div(int64_t a, int64_t b) { return -floor_div(-a, b); }

// Client rectangle covered by a cursor picture whose hot spot is at stream
// pixel (x, y). The picture scales with the video, so it keeps its size
// relative to the Mac desktop on any receiving panel.
inline CursorRect cursor_rect(const ContentRect &content, int x, int y, int width, int height, int hot_x, int hot_y,
                              int source_width = 1920, int source_height = 1080) {
    if (content.width < 1 || content.height < 1 || source_width < 1 || source_height < 1 || width < 1 || height < 1 ||
        width > kCursorMaxEdge || height > kCursorMaxEdge || hot_x < 0 || hot_y < 0 || hot_x >= width ||
        hot_y >= height || x < -kCursorMaxEdge || y < -kCursorMaxEdge || x > source_width + kCursorMaxEdge ||
        y > source_height + kCursorMaxEdge)
        return {0, 0, 0, 0};
    const int64_t left = content.x + floor_div(int64_t(x - hot_x) * content.width, source_width);
    const int64_t top = content.y + floor_div(int64_t(y - hot_y) * content.height, source_height);
    const int64_t right = content.x + ceil_div(int64_t(x - hot_x + width) * content.width, source_width);
    const int64_t bottom = content.y + ceil_div(int64_t(y - hot_y + height) * content.height, source_height);
    return {int(left), int(top), int(std::max<int64_t>(1, right - left)), int(std::max<int64_t>(1, bottom - top))};
}

// Part of `rect` inside a width x height surface.
inline CursorRect clip_rect(const CursorRect &rect, int width, int height) {
    const int left = std::max(rect.x, 0), top = std::max(rect.y, 0);
    const int right = std::min(rect.x + rect.width, width), bottom = std::min(rect.y + rect.height, height);
    if (rect.empty() || right <= left || bottom <= top) return {0, 0, 0, 0};
    return {left, top, right - left, bottom - top};
}

// Blends a premultiplied BGRA cursor picture over an opaque BGRX patch.
// `full` is the unclipped cursor rectangle and `patch` the visible part of it
// that `destination` holds (rows of `stride` bytes). Nearest-neighbour scaling.
inline void blend_cursor(uint8_t *destination, int stride, const CursorRect &patch, const CursorRect &full,
                         const uint8_t *source, int source_width, int source_height) {
    if (!destination || !source || patch.empty() || full.empty() || source_width < 1 || source_height < 1 ||
        stride < patch.width * 4)
        return;
    for (int row = 0; row < patch.height; row++) {
        const int source_y = std::min<int64_t>(source_height - 1,
                                               int64_t(row + patch.y - full.y) * source_height / full.height);
        if (source_y < 0) continue;
        uint8_t *out = destination + size_t(row) * stride;
        for (int column = 0; column < patch.width; column++, out += 4) {
            const int source_x = std::min<int64_t>(source_width - 1,
                                                   int64_t(column + patch.x - full.x) * source_width / full.width);
            if (source_x < 0) continue;
            const uint8_t *in = source + (size_t(source_y) * source_width + source_x) * 4;
            const unsigned alpha = in[3];
            if (alpha == 0) continue;
            for (int channel = 0; channel < 3; channel++) {
                const unsigned value = in[channel] + (out[channel] * (255 - alpha) + 127) / 255;
                out[channel] = uint8_t(std::min(255u, value));
            }
            out[3] = 255;
        }
    }
}

// Shown until the sender delivers its own picture: a black arrow with a white
// outline, hot spot at the top-left tip. `out` holds kArrowWidth*kArrowHeight*4 bytes.
inline void default_arrow(uint8_t *out) {
    static const char *const shape[kArrowHeight] = {
        "X           ", "XX          ", "XoX         ", "XooX        ", "XoooX       ",
        "XooooX      ", "XoooooX     ", "XooooooX    ", "XoooooooX   ", "XooooooooX  ",
        "XoooooooooX ", "XooooooXXXXX", "XoooXooX    ", "XooX XooX   ", "XoX  XooX   ",
        "XX    XooX  ", "X     XooX  ", "       XooX ", "       XXX  ",
    };
    for (int y = 0; y < kArrowHeight; y++)
        for (int x = 0; x < kArrowWidth; x++) {
            uint8_t *pixel = out + (size_t(y) * kArrowWidth + x) * 4;
            const char kind = shape[y][x];
            const uint8_t colour = kind == 'X' ? 255 : 0;
            pixel[0] = pixel[1] = pixel[2] = kind == ' ' ? 0 : colour;
            pixel[3] = kind == ' ' ? 0 : 255;
        }
}

// A sender-supplied picture is usable only with these properties.
inline bool valid_cursor_image(int width, int height, int hot_x, int hot_y, size_t length) {
    return width >= 1 && height >= 1 && width <= kCursorMaxEdge && height <= kCursorMaxEdge && hot_x >= 0 &&
           hot_y >= 0 && hot_x < width && hot_y < height && length == size_t(width) * size_t(height) * 4;
}
}  // namespace sharescreen
