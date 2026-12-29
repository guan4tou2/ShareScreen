#pragma once
#include "cursor_overlay.hpp"

namespace sharescreen {
// The worker wakes even if a static desktop never sends another IDR.
inline bool stalled_decode(unsigned queued, uint64_t since_ms, uint64_t now_ms) {
    return queued >= 8 || (queued > 0 && now_ms - since_ms >= 750);
}

// Preserve the actual painted area until the next successful present.
// A hidden cursor still needs the previous area invalidated once.
inline CursorRect painted_cursor(const CursorRect &cursor, int width, int height) {
    return cursor.empty() ? CursorRect{} : clip_rect(cursor, width, height);
}

// Same rule as sharescreen_protocol::frames::standard_size / free_size: the three 16:9 sizes,
// or (0.15) any width multiple of 16 and height multiple of 8 from 480 to 4096 with no more
// pixels than 3840x2160.
inline bool receivable_size(unsigned w, unsigned h) {
    if ((w == 1920 && h == 1080) || (w == 2560 && h == 1440) || (w == 3840 && h == 2160)) return true;
    return w >= 480 && w <= 4096 && h >= 480 && h <= 4096 && w % 16 == 0 && h % 8 == 0 &&
           (unsigned long long)w * h <= 3840ull * 2160ull;
}

// Nearest neighbour keeps a picture drawn at its own size exact; anything scaled is smoothed.
inline bool smooth_scaling(int source_width, int source_height, int width, int height) {
    return source_width != width || source_height != height;
}

inline uint8_t clamp_byte(int v) { return (uint8_t)(v < 0 ? 0 : v > 255 ? 255 : v); }
// One BT.709 pixel to BGRA, 8.8 fixed point. Studio range spreads Y 16-235 and chroma 16-240
// over 0-255; full range (0.15, only when the sender says so) uses the values as they are.
inline void yuv_to_bgra(int y, int u, int v, bool full, uint8_t *out) {
    u -= 128;
    v -= 128;
    if (full) {
        out[0] = clamp_byte((256 * y + 475 * u + 128) >> 8);
        out[1] = clamp_byte((256 * y - 48 * u - 120 * v + 128) >> 8);
        out[2] = clamp_byte((256 * y + 403 * v + 128) >> 8);
    } else {
        y -= 16;
        out[0] = clamp_byte((298 * y + 541 * u + 128) >> 8);
        out[1] = clamp_byte((298 * y - 55 * u - 136 * v + 128) >> 8);
        out[2] = clamp_byte((298 * y + 459 * v + 128) >> 8);
    }
    out[3] = 255;
}
}
