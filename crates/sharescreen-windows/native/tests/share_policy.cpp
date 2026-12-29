// Host test for share_policy.hpp.
#include <cassert>
#include <cstdio>
#include "../share_policy.hpp"

int main() {
    using sharescreen::encode_unchanged;
    // 30 fps: frames 1..29 of a still desktop are skipped, the 30th is encoded, and so on.
    for (unsigned n = 1; n < 30; n++) assert(!encode_unchanged(n, 30));
    assert(encode_unchanged(30, 30) && encode_unchanged(60, 30));
    assert(!encode_unchanged(31, 30));
    assert(!encode_unchanged(0, 30) && !encode_unchanged(5, 0));
    std::puts("share_policy ok");
}
