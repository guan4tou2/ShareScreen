#pragma once
// Windows -> Mac share decisions that need no Windows headers (host-tested).
namespace sharescreen {
// An unchanged desktop is not encoded again, except once every `fps` captures (one second):
// the Mac viewer cannot ask for a key frame, so a picture it failed to decode still recovers.
// `unchanged` counts captures in a row with no new desktop picture, this one included.
inline bool encode_unchanged(unsigned unchanged, unsigned fps) {
    return fps > 0 && unchanged > 0 && unchanged % fps == 0;
}
}
