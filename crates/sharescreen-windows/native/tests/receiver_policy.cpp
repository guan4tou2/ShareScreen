// Host test for the receiver's size rule and YUV conversion (no Windows headers).
#include <cassert>
#include <cstdint>
#include <cstdio>
#include "../receiver_policy.hpp"

int main() {
    using sharescreen::receivable_size;
    assert(receivable_size(1920, 1080) && receivable_size(2560, 1440) && receivable_size(3840, 2160));
    assert(receivable_size(1920, 1200) && receivable_size(2560, 1080) && receivable_size(1072, 1920) && !receivable_size(1080, 1920));
    assert(receivable_size(3440, 1440));
    assert(!receivable_size(1816, 1136 + 1));  // height not a multiple of 8
    assert(!receivable_size(1912, 1080));      // width not a multiple of 16
    assert(!receivable_size(4096, 2160));      // more pixels than 4K
    assert(!receivable_size(464, 1080) && !receivable_size(5120, 1440) && !receivable_size(0, 0));
    uint8_t px[4];
    // Studio: 16 is black, 235 is white.
    sharescreen::yuv_to_bgra(16, 128, 128, false, px);
    assert(px[0] == 0 && px[1] == 0 && px[2] == 0 && px[3] == 255);
    sharescreen::yuv_to_bgra(235, 128, 128, false, px);
    assert(px[0] == 255 && px[1] == 255 && px[2] == 255);
    // Full: 0 is black, 255 is white, and 16 stays dark grey instead of black.
    sharescreen::yuv_to_bgra(0, 128, 128, true, px);
    assert(px[0] == 0 && px[1] == 0 && px[2] == 0);
    sharescreen::yuv_to_bgra(255, 128, 128, true, px);
    assert(px[0] == 255 && px[1] == 255 && px[2] == 255);
    sharescreen::yuv_to_bgra(16, 128, 128, true, px);
    assert(px[0] == 16 && px[1] == 16 && px[2] == 16);
    // Full-range red (BT.709 Y=54, Cb=99, Cr=255) comes back near 255,0,0.
    sharescreen::yuv_to_bgra(54, 99, 255, true, px);
    assert(px[2] >= 250 && px[1] <= 6 && px[0] <= 6);
    // Cursor pictures: exact at their own size, smoothed when scaled.
    assert(!sharescreen::smooth_scaling(32, 32, 32, 32));
    assert(sharescreen::smooth_scaling(32, 32, 48, 48) && sharescreen::smooth_scaling(32, 32, 32, 36));
    std::puts("receiver_policy ok");
}
