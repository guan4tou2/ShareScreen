#include "../receiver_policy.hpp"
#include <cstdio>
#include <cstdlib>
#include <vector>

static void require(bool value, const char *what) {
    if (!value) {
        std::fprintf(stderr, "FAIL cursor overlay: %s\n", what);
        std::exit(1);
    }
}

using sharescreen::ContentRect;
using sharescreen::CursorRect;

int main() {
    require(!sharescreen::stalled_decode(0,0,5000), "idle decoder stays on GPU");
    require(!sharescreen::stalled_decode(1,50,799), "allow buffering");
    require(sharescreen::stalled_decode(1,50,800), "single static frame timeout");
    require(sharescreen::stalled_decode(8,50,60), "busy decoder packet limit");
    auto old = sharescreen::painted_cursor({-3,3,12,19},1920,1080);
    require(old.x==0 && old.width==9, "retain visible area for hide repaint");
    require(sharescreen::painted_cursor({},1920,1080).empty(), "hide clears previous area");
    // 1:1 panel: the picture lands with its hot spot on the reported pixel.
    const ContentRect hd = sharescreen::aspect_fit(1920, 1080);
    CursorRect r = sharescreen::cursor_rect(hd, 100, 200, 12, 19, 0, 0);
    require(r.x == 100 && r.y == 200 && r.width == 12 && r.height == 19, "1:1 origin hot spot");
    r = sharescreen::cursor_rect(hd, 100, 200, 32, 32, 16, 16);
    require(r.x == 84 && r.y == 184 && r.width == 32 && r.height == 32, "1:1 centred hot spot");

    // 4K panel: twice the size, still anchored on the hot spot.
    const ContentRect uhd = sharescreen::aspect_fit(3840, 2160);
    r = sharescreen::cursor_rect(uhd, 100, 200, 12, 19, 0, 0);
    require(r.x == 200 && r.y == 400 && r.width == 24 && r.height == 38, "2x scale");

    // Letterboxed panel: offset by the bars.
    const ContentRect boxed = sharescreen::aspect_fit(1920, 1200);
    r = sharescreen::cursor_rect(boxed, 0, 0, 12, 19, 0, 0);
    require(r.x == 0 && r.y == 60, "letterbox offset");

    // Smaller panel: never collapses to nothing, covers the scaled picture.
    const ContentRect small = sharescreen::aspect_fit(1280, 720);
    r = sharescreen::cursor_rect(small, 1919, 1079, 12, 19, 0, 0);
    require(r.x == 1279 && r.y == 719 && r.width == 9 && r.height == 13, "downscale covers");
    r = sharescreen::cursor_rect(small, 3, 3, 1, 1, 0, 0);
    require(r.width >= 1 && r.height >= 1, "one pixel survives downscale");

    // Hot spot left of / above the picture origin gives negative coordinates, floored.
    r = sharescreen::cursor_rect(small, 0, 0, 32, 32, 16, 16);
    require(r.x == -11 && r.y == -11 && r.width == 22 && r.height == 22, "negative origin floors");

    // Invalid input is an empty rectangle, never a huge one.
    require(sharescreen::cursor_rect(hd, 0, 0, 49, 10, 0, 0).empty(), "too wide");
    require(sharescreen::cursor_rect(hd, 0, 0, 10, 10, 10, 0).empty(), "hot spot outside");
    require(sharescreen::cursor_rect(hd, 5000, 0, 10, 10, 0, 0).empty(), "position far outside");
    require(sharescreen::cursor_rect(hd, -49, 0, 10, 10, 0, 0).empty(), "position far left");
    require(sharescreen::cursor_rect({0, 0, 0, 0}, 0, 0, 10, 10, 0, 0).empty(), "no content");
    require(!sharescreen::cursor_rect(hd, 1920 + 48, 1080 + 48, 10, 10, 0, 0).empty(), "margin accepted");

    // Clipping to the client area.
    CursorRect c = sharescreen::clip_rect({-11, -11, 22, 22}, 1280, 720);
    require(c.x == 0 && c.y == 0 && c.width == 11 && c.height == 11, "clip top-left");
    c = sharescreen::clip_rect({1275, 715, 22, 22}, 1280, 720);
    require(c.x == 1275 && c.y == 715 && c.width == 5 && c.height == 5, "clip bottom-right");
    require(sharescreen::clip_rect({1280, 0, 10, 10}, 1280, 720).empty(), "fully outside");
    require(sharescreen::clip_rect({0, 0, 0, 0}, 1280, 720).empty(), "empty stays empty");

    // Blending: opaque replaces, transparent keeps, half blends, premultiplied.
    const uint8_t source[4 * 4] = {
        10, 20, 30, 255,  // opaque
        0,  0,  0,  0,    // transparent
        64, 64, 64, 128,  // half-covered grey (premultiplied)
        255, 255, 255, 255,
    };
    std::vector<uint8_t> patch(4 * 4, 200);
    const CursorRect full{0, 0, 4, 1};
    sharescreen::blend_cursor(patch.data(), 16, full, full, source, 4, 1);
    require(patch[0] == 10 && patch[1] == 20 && patch[2] == 30 && patch[3] == 255, "opaque");
    require(patch[4] == 200 && patch[5] == 200 && patch[6] == 200, "transparent keeps");
    require(patch[8] == 164 && patch[9] == 164 && patch[10] == 164, "half blends");  // 64 + 200*127/255 ≈ 164
    require(patch[12] == 255, "white");

    // Clipped patch samples the matching part of the picture: only the last two source pixels.
    std::vector<uint8_t> clipped(2 * 4, 200);
    sharescreen::blend_cursor(clipped.data(), 8, {2, 0, 2, 1}, full, source, 4, 1);
    require(clipped[0] == 164 && clipped[4] == 255, "clipped offset");

    // Upscaling repeats source pixels; nothing is written outside the patch.
    std::vector<uint8_t> scaled(8 * 4 + 4, 200);
    sharescreen::blend_cursor(scaled.data(), 32, {0, 0, 8, 1}, {0, 0, 8, 1}, source, 4, 1);
    require(scaled[0] == 10 && scaled[4] == 10 && scaled[8] == 200 && scaled[24] == 255 && scaled[28] == 255, "2x repeat");
    require(scaled[32] == 200, "no overrun");

    // Degenerate arguments are ignored.
    sharescreen::blend_cursor(nullptr, 16, full, full, source, 4, 1);
    sharescreen::blend_cursor(patch.data(), 8, full, full, source, 4, 1);  // stride too small

    // The built-in arrow: tip opaque, outside transparent, has both colours.
    uint8_t arrow[sharescreen::kArrowWidth * sharescreen::kArrowHeight * 4];
    sharescreen::default_arrow(arrow);
    require(arrow[3] == 255 && arrow[0] == 255, "arrow tip is white outline");
    require(arrow[(sharescreen::kArrowWidth - 1) * 4 + 3] == 0, "top-right transparent");
    int black = 0, white = 0, clear = 0;
    for (int i = 0; i < sharescreen::kArrowWidth * sharescreen::kArrowHeight; i++) {
        if (arrow[i * 4 + 3] == 0) clear++;
        else if (arrow[i * 4] == 0) black++;
        else white++;
    }
    require(black > 30 && white > 40 && clear > 60, "arrow has fill, outline and transparency");

    require(sharescreen::valid_cursor_image(48, 48, 47, 47, 48 * 48 * 4), "largest picture");
    require(!sharescreen::valid_cursor_image(48, 48, 48, 0, 48 * 48 * 4), "hot spot at edge");
    require(!sharescreen::valid_cursor_image(49, 1, 0, 0, 49 * 4), "too wide picture");
    require(!sharescreen::valid_cursor_image(2, 2, 0, 0, 15), "short picture");
    require(!sharescreen::valid_cursor_image(0, 2, 0, 0, 0), "zero width");

    std::puts("PASS cursor overlay: placement, scaling, clipping, blending, default arrow and validation");
    return 0;
}
