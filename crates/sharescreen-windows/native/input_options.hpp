#pragma once
#include <algorithm>
#include <atomic>
#include <cstdint>
namespace sharescreen {
// One atomic pair, pointer in tenths and wheel in twentieths.
inline std::atomic<unsigned> gains{10 | (20 << 8)};
struct GainAxis {
    int remainder=0;
    int apply(int delta, int factor, int denominator) {
        auto total=std::int64_t(delta)*factor+remainder;
        remainder=int(total%denominator);
        return int(std::clamp<std::int64_t>(total/denominator,-32767,32767));
    }
};
inline std::atomic<unsigned> inputOptions{0};
constexpr unsigned accelerate=1, reverseWheel=2, swapCtrlWin=4;
inline int edgeDelta(int delta,unsigned options) {
    if (!(options & accelerate) || (delta>-8 && delta<8)) return delta;
    return int(std::clamp<std::int64_t>(std::int64_t(delta)*3/2,-32767,32767));
}
inline int remoteKey(int vk,unsigned options) {
    if (!(options & swapCtrlWin)) return vk;
    switch (vk) {
        case 17: case 162: return 91;
        case 163: return 92;
        case 91: return 162;
        case 92: return 163;
        default: return vk;
    }
}
inline int wheelDelta(int wheel,unsigned options) {
    return options & reverseWheel ? -wheel : wheel;
}
}
