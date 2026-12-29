#pragma once
// The manager window's calls into Rust: one JSON command in, one JSON answer out (0.15).
#include <memory>
#include <string>
#include "json_view.hpp"
namespace sharescreen::rpc {
using Action = char* (*)(const char*);
using Free = void (*)(char*);
// A JSON string literal: quotes, backslashes and control characters escaped.
inline std::string quote(const std::string& text) {
    std::string out = "\"";
    for (unsigned char c : text) {
        if (c == '"' || c == '\\') {
            out += '\\';
            out += (char)c;
        } else if (c == '\n') out += "\\n";
        else if (c == '\r') out += "\\r";
        else if (c == '\t') out += "\\t";
        else if (c >= 32) out += (char)c;
    }
    return out + '"';
}
struct Client {
    Action action = nullptr;
    Free release = nullptr;
    std::string call(const std::string& input) const {
        char* p = action ? action(input.c_str()) : nullptr;
        std::string result = p ? p : "{\"error\":\"無法取得結果\"}";
        if (p && release) release(p);
        return result;
    }
};
// Parses each answer once: the window reads many fields from the same status string.
inline const JsonView& view(const std::string& json) {
    static std::string last;
    static std::unique_ptr<JsonView> parsed;
    if (!parsed || json != last) {
        last = json;
        parsed = std::make_unique<JsonView>(last);
    }
    return *parsed;
}
inline std::string field(const std::string& json, const char* key) { return view(json).str(key); }
inline bool flag(const std::string& json, const char* key) { return view(json).flag(key); }
}  // namespace sharescreen::rpc
