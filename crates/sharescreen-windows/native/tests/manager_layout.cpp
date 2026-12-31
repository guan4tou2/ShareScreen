// Host test for the manager window's flow layout, theme choice and JSON quoting (Task 5.1).
#include "../manager_layout.hpp"
#include "../manager_rpc.hpp"
#include "../manager_theme.hpp"
#include <atomic>
#include <cassert>
#include <cstdio>
#include <thread>
#include <vector>
int main() {
    using namespace sharescreen;
    // The Mac's order: General, Files, Input, Display, About, Diagnostics, 12 apart.
    assert(layout::settingsTop(layout::settingsGeneral) == 104);
    assert(layout::settingsTop(layout::settingsFiles) == 266);
    assert(layout::settingsTop(layout::settingsInput) == 464);
    assert(layout::settingsTop(layout::settingsDisplay) == 841);
    assert(layout::settingsTop(layout::settingsAbout) == 957);
    assert(layout::settingsTop(layout::settingsDiag) == 1087);
    assert(layout::settingsEnd() == 1297);
    // Collapsed cards keep their title row and pull the cards after them up.
    {
        const bool open[layout::settingsCount] = {false, true, false, true, false, false};
        const auto column = layout::settingsColumnFor(open);
        assert(column.tops[layout::settingsFiles] == 266);  // General cannot collapse.
        assert(column.tops[layout::settingsDisplay] == 841);
        assert(column.tops[layout::settingsAbout] == 841 + layout::settingsCollapsedHeight + 12);
        assert(column.tops[layout::settingsDiag] ==
               column.tops[layout::settingsAbout] + layout::settingsCollapsedHeight + 12);
        assert(column.end == column.tops[layout::settingsDiag] + layout::settingsCollapsedHeight + 12);
    }
    // Cards follow each other 12 apart and never overlap.
    {
        const layout::SettingsSection order[] = {layout::settingsGeneral, layout::settingsFiles,
                                                 layout::settingsInput, layout::settingsDisplay,
                                                 layout::settingsAbout, layout::settingsDiag};
        for (int i = 0; i + 1 < layout::settingsCount; ++i)
            assert(layout::settingsTop(order[i]) + layout::settingsCardHeight[order[i]] + 12 ==
                   layout::settingsTop(order[i + 1]));
    }
    // Home rows reproduce the hand-typed positions they replace, and never overlap.
    assert(layout::homeTop(layout::homePeers) == 268 && layout::homeTop(layout::homeManual) == 316);
    assert(layout::homeTop(layout::homeAddress) == 363 && layout::homeTop(layout::homeInfo) == 406);
    assert(layout::homeInfoAutomatic() == 358);
    for (int i = 0; i + 1 < layout::homeRowCount; ++i)
        assert(layout::homeTop(layout::HomeRow(i)) + layout::homeRowHeight[i] <=
               layout::homeTop(layout::HomeRow(i + 1)));
    assert(layout::homeTop(layout::homePeers) + layout::homeRowHeight[layout::homePeers] <=
           layout::homeTop(layout::homeManual));
    // Equal columns: same as the inline formula they replace, and they fill the row exactly.
    for (unsigned dpi : {96u, 120u, 144u}) {
        for (int right : {540, 760, 1013, 1920}) {
            const int width = layout::scale(right, dpi);
            for (int count : {3, 4, 5}) {
                const int left = layout::scale(20, dpi), gap = layout::scale(4, dpi);
                const auto row = layout::hstack(left, width - 2 * left, gap, count);
                assert((int)row.size() == count);
                const int span = width - 2 * left + gap;
                for (int i = 0; i < count; ++i) {
                    assert(row[i].x == left + span * i / count);
                    assert(row[i].width == left + span * (i + 1) / count - row[i].x - gap);
                    assert(row[i].width > 0);
                    if (i) assert(row[i].x == row[i - 1].x + row[i - 1].width + gap);
                }
                assert(row.back().x + row.back().width == width - left);
            }
        }
    }
    assert(layout::hstack(0, 100, 4, 0).empty());
    // 100%, 125% and 150%: rounds like MulDiv.
    assert(layout::scale(10, 96) == 10 && layout::scale(10, 120) == 13 && layout::scale(10, 144) == 15);
    assert(layout::scale(1, 120) == 1 && layout::scale(2, 120) == 3 && layout::scale(-2, 120) == -3);
    assert(layout::scale(1037, 144) == 1556);
    // Theme: one dark palette whatever Windows' app theme is; high contrast uses system colours.
    assert(theme::choose(false).palette == &WorkspaceUI::darkPalette && theme::choose(false).dark);
    assert(!theme::choose(false).systemColors);
    assert(!theme::choose(true).dark && theme::choose(true).systemColors);
    assert(theme::rgb24(0x2F6FE0) == 0xE06F2Ful);
    // Task 5.3: the send confirmation names the real size.
    assert(theme::sizeLabel(0) == L"0 KB" && theme::sizeLabel(1) == L"1 KB");
    assert(theme::sizeLabel(812 * 1024) == L"812 KB");
    assert(theme::sizeLabel(13107200) == L"12.5 MiB" && theme::sizeLabel(256ull << 20) == L"256.0 MiB");
    // Commands built for Rust stay valid JSON.
    assert(rpc::quote("a\"b\\c\nd\te\x01") == "\"a\\\"b\\\\c\\nd\\te\"");
    rpc::Client empty;
    assert(rpc::field(empty.call("{}"), "error") == "無法取得結果");
    assert(rpc::flag("{\"ok\":true}", "ok") && !rpc::flag("{\"x\":{\"ok\":true}}", "ok"));
    // Task 5.2: notices from many threads coalesce into one queued message.
    {
        rpc::StateNotice notice;
        std::atomic<int> posted{0};
        std::vector<std::thread> threads;
        for (int t = 0; t < 8; ++t)
            threads.emplace_back([&] {
                for (int i = 0; i < 1000; ++i) notice.request([&] { posted.fetch_add(1); return true; });
            });
        for (auto& t : threads) t.join();
        assert(posted == 1);
        notice.handled();
        assert(notice.request([] { return true; }));
        notice.handled();
        // A failed post (window gone) does not block later notices.
        assert(!notice.request([] { return false; }));
        assert(notice.request([] { return true; }));
    }
    assert(rpc::refreshInterval(true) == 1000 && rpc::refreshInterval(false) == 5000);
    std::puts("manager layout ok");
}
