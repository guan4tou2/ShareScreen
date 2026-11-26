#include "../aspect_fit.hpp"
#include <cstdio>
#include <cstdlib>

static void require(bool value) { if (!value) { std::fputs("FAIL aspect-fit geometry\n", stderr); std::exit(1); } }
int main() {
    require(sharescreen::backing_store_fits(1920, 1080));
    require(sharescreen::backing_store_fits(3840, 2160));
    require(sharescreen::backing_store_fits(7680, 4320));
    require(sharescreen::backing_store_fits(8192, 8192));
    require(!sharescreen::backing_store_fits(8192, 8193));
    require(!sharescreen::backing_store_fits(32768, 32768));
    require(!sharescreen::backing_store_fits(0, 1080));
    require(!sharescreen::backing_store_fits(-1, 1080));
    require(!sharescreen::backing_store_fits(2147483647, 2147483647));
    auto hd = sharescreen::aspect_fit(1920, 1080);
    require(hd.x == 0 && hd.y == 0 && hd.width == 1920 && hd.height == 1080);
    auto wide = sharescreen::aspect_fit(3440, 1440);
    require(wide.x == 440 && wide.y == 0 && wide.width == 2560 && wide.height == 1440);
    auto tall = sharescreen::aspect_fit(1080, 1920);
    require(tall.x == 0 && tall.y == 656 && tall.width == 1080 && tall.height == 607);
    auto other = sharescreen::aspect_fit(1920, 1200);
    require(other.x == 0 && other.y == 60 && other.width == 1920 && other.height == 1080);
    require(sharescreen::aspect_fit(0, 1080).width == 0);
    require(sharescreen::aspect_fit(-1, 1080).width == 0);
    require(sharescreen::aspect_fit(32769, 1080).width == 0);
    require(sharescreen::aspect_fit(1920, 1080, 0).width == 0);
    int dimensions[] = {1, 2, 3, 607, 719, 1080, 1097, 1440, 1920, 2160, 3440, 3840, 32768};
    for (int w : dimensions) for (int h : dimensions) {
        auto r = sharescreen::aspect_fit(w, h);
        require(r.width > 0 && r.height > 0 && r.x >= 0 && r.y >= 0);
        require(r.x + r.width <= w && r.y + r.height <= h);
        require(std::abs((w - r.width) - 2 * r.x) <= 1 && std::abs((h - r.height) - 2 * r.y) <= 1);
        require(r.width == w || r.height == h);
        // At most one output pixel of aspect-ratio rounding, including tiny targets.
        require(std::abs(int64_t(r.width) * 1080 - int64_t(r.height) * 1920) < 1920);
    }
    std::puts("PASS aspect-fit: HD, ultrawide, portrait, 16:10, tiny/odd/4K/max-size and invalid targets");
}
