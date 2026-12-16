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
}
