#pragma once
#include <algorithm>
#include <cstdint>

namespace sharescreen {
struct ContentRect { int x, y, width, height; };

// Bound the offscreen 32-bit canvas, including high-resolution receiving panels.
inline bool backing_store_fits(int width, int height) {
    return width > 0 && height > 0 && width <= 32768 && height <= 32768 &&
        uint64_t(width) * uint64_t(height) * 4 <= 256ull * 1024 * 1024;
}

// Client coordinates, integer pixels; distribute odd padding within one pixel.
inline ContentRect aspect_fit(int width, int height, int source_width = 1920, int source_height = 1080) {
    if (width < 1 || height < 1 || source_width < 1 || source_height < 1 ||
        width > 32768 || height > 32768 || source_width > 32768 || source_height > 32768)
        return {0, 0, 0, 0};
    int w, h;
    if (int64_t(width) * source_height <= int64_t(height) * source_width) {
        w = width;
        h = std::max(1, int(int64_t(width) * source_height / source_width));
    } else {
        h = height;
        w = std::max(1, int(int64_t(height) * source_width / source_height));
    }
    return {(width - w) / 2, (height - h) / 2, w, h};
}
}
