#pragma once
// Reads the top-level members of the JSON objects the agent returns. Replaces substring
// searches, which matched keys inside nested objects and inside string values.
#include <cctype>
#include <map>
#include <string>

namespace sharescreen {
class JsonView {
public:
    enum class Kind { missing, string, boolean_true, boolean_false, null, number, nested };
    struct Value { Kind kind = Kind::missing; std::string text; };

    explicit JsonView(const std::string& json) : s(json) {
        skip();
        if (p >= s.size() || s[p] != '{') return;
        ++p;
        for (;;) {
            skip();
            if (p < s.size() && s[p] == '}') return;
            std::string key;
            if (!readString(key)) return;
            skip();
            if (p >= s.size() || s[p] != ':') return;
            ++p;
            skip();
            Value v;
            if (!readValue(v)) return;
            members.emplace(std::move(key), std::move(v));
            skip();
            if (p < s.size() && s[p] == ',') { ++p; continue; }
            return;
        }
    }
    // Text of a string member; empty for any other kind.
    std::string str(const std::string& key) const { auto v = get(key); return v.kind == Kind::string ? v.text : ""; }
    bool flag(const std::string& key) const { return get(key).kind == Kind::boolean_true; }
    bool has(const std::string& key) const { return members.count(key) != 0; }
    // Source text of a number member; empty for any other kind.
    std::string number(const std::string& key) const { auto v = get(key); return v.kind == Kind::number ? v.text : ""; }
    Value get(const std::string& key) const { auto i = members.find(key); return i == members.end() ? Value{} : i->second; }

private:
    const std::string& s;
    size_t p = 0;
    std::map<std::string, Value> members;

    void skip() { while (p < s.size() && (s[p] == ' ' || s[p] == '\t' || s[p] == '\r' || s[p] == '\n')) ++p; }
    static void utf8(std::string& out, unsigned c) {
        if (c < 0x80) out += char(c);
        else if (c < 0x800) { out += char(0xC0 | c >> 6); out += char(0x80 | (c & 0x3F)); }
        else if (c < 0x10000) { out += char(0xE0 | c >> 12); out += char(0x80 | (c >> 6 & 0x3F)); out += char(0x80 | (c & 0x3F)); }
        else { out += char(0xF0 | c >> 18); out += char(0x80 | (c >> 12 & 0x3F)); out += char(0x80 | (c >> 6 & 0x3F)); out += char(0x80 | (c & 0x3F)); }
    }
    bool hex4(unsigned& c) {
        if (p + 4 > s.size()) return false;
        c = 0;
        for (int i = 0; i < 4; i++) {
            char h = s[p++];
            c <<= 4;
            if (h >= '0' && h <= '9') c |= unsigned(h - '0');
            else if (h >= 'a' && h <= 'f') c |= unsigned(h - 'a' + 10);
            else if (h >= 'A' && h <= 'F') c |= unsigned(h - 'A' + 10);
            else return false;
        }
        return true;
    }
    bool readString(std::string& out) {
        if (p >= s.size() || s[p] != '"') return false;
        for (++p; p < s.size();) {
            char c = s[p++];
            if (c == '"') return true;
            if (c != '\\') { out += c; continue; }
            if (p >= s.size()) return false;
            char e = s[p++];
            switch (e) {
                case 'n': out += '\n'; break;
                case 'r': out += '\r'; break;
                case 't': out += '\t'; break;
                case 'b': out += '\b'; break;
                case 'f': out += '\f'; break;
                case 'u': {
                    unsigned c1;
                    if (!hex4(c1)) return false;
                    if (c1 >= 0xD800 && c1 < 0xDC00 && p + 6 <= s.size() && s[p] == '\\' && s[p + 1] == 'u') {
                        size_t back = p;
                        p += 2;
                        unsigned c2;
                        if (hex4(c2) && c2 >= 0xDC00 && c2 < 0xE000) c1 = 0x10000 + ((c1 - 0xD800) << 10) + (c2 - 0xDC00);
                        else p = back;
                    }
                    utf8(out, c1);
                    break;
                }
                default: out += e;
            }
        }
        return false;
    }
    bool skipNested() {
        int depth = 0;
        while (p < s.size()) {
            char c = s[p];
            if (c == '"') { std::string ignored; if (!readString(ignored)) return false; continue; }
            ++p;
            if (c == '{' || c == '[') depth++;
            else if ((c == '}' || c == ']') && --depth == 0) return true;
        }
        return false;
    }
    bool literal(const char* word) {
        size_t n = std::char_traits<char>::length(word);
        if (s.compare(p, n, word) != 0) return false;
        p += n;
        return true;
    }
    bool readValue(Value& v) {
        if (p >= s.size()) return false;
        char c = s[p];
        if (c == '"') { v.kind = Kind::string; return readString(v.text); }
        if (c == '{' || c == '[') { size_t start = p; v.kind = Kind::nested; if (!skipNested()) return false; v.text = s.substr(start, p - start); return true; }
        if (literal("true")) { v.kind = Kind::boolean_true; return true; }
        if (literal("false")) { v.kind = Kind::boolean_false; return true; }
        if (literal("null")) { v.kind = Kind::null; return true; }
        size_t start = p;
        while (p < s.size() && (std::isdigit((unsigned char)s[p]) || s[p] == '-' || s[p] == '+' || s[p] == '.' || s[p] == 'e' || s[p] == 'E')) ++p;
        if (p == start) return false;
        v.kind = Kind::number;
        v.text = s.substr(start, p - start);
        return true;
    }
};
}  // namespace sharescreen
