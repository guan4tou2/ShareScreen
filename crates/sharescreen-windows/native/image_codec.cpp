// Converts clipboard images between PNG (what ShareScreen sends) and CF_DIB (what most Windows
// apps put on and read from the clipboard). GDI+ does the decoding and encoding.
#include <windows.h>
#include <objidl.h>
#include <gdiplus.h>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <cwchar>

namespace {
bool started() {
    static const bool ok = [] {
        ULONG_PTR token = 0;
        Gdiplus::GdiplusStartupInput input;
        return Gdiplus::GdiplusStartup(&token, &input, nullptr) == Gdiplus::Ok;
    }();
    return ok;
}

bool encoder(const wchar_t* mime, CLSID& clsid) {
    UINT count = 0, size = 0;
    if (Gdiplus::GetImageEncodersSize(&count, &size) != Gdiplus::Ok || size == 0) return false;
    auto* list = static_cast<Gdiplus::ImageCodecInfo*>(std::malloc(size));
    if (!list) return false;
    bool found = false;
    if (Gdiplus::GetImageEncoders(count, size, list) == Gdiplus::Ok) {
        for (UINT i = 0; i < count && !found; i++) {
            if (std::wcscmp(list[i].MimeType, mime) == 0) {
                clsid = list[i].Clsid;
                found = true;
            }
        }
    }
    std::free(list);
    return found;
}

IStream* streamFrom(const uint8_t* bytes, size_t len, const void* prefix = nullptr, size_t prefixLen = 0) {
    IStream* stream = nullptr;
    if (CreateStreamOnHGlobal(nullptr, TRUE, &stream) != S_OK) return nullptr;
    ULONG written = 0;
    if ((prefixLen && (stream->Write(prefix, (ULONG)prefixLen, &written) != S_OK || written != prefixLen)) ||
        stream->Write(bytes, (ULONG)len, &written) != S_OK || written != len) {
        stream->Release();
        return nullptr;
    }
    LARGE_INTEGER zero{};
    stream->Seek(zero, STREAM_SEEK_SET, nullptr);
    return stream;
}

// Encodes `image` with the encoder for `mime`; drops `skip` leading bytes of the result.
int save(Gdiplus::Image& image, const wchar_t* mime, size_t skip, uint8_t** out, size_t* outLen) {
    CLSID clsid;
    if (!encoder(mime, clsid)) return 0;
    IStream* stream = nullptr;
    if (CreateStreamOnHGlobal(nullptr, TRUE, &stream) != S_OK) return 0;
    int ok = 0;
    STATSTG stat{};
    if (image.Save(stream, &clsid, nullptr) == Gdiplus::Ok && stream->Stat(&stat, STATFLAG_NONAME) == S_OK &&
        stat.cbSize.QuadPart > skip && stat.cbSize.QuadPart < 512ull * 1024 * 1024) {
        const size_t total = (size_t)stat.cbSize.QuadPart;
        auto* buffer = static_cast<uint8_t*>(std::malloc(total));
        LARGE_INTEGER zero{};
        ULONG read = 0;
        if (buffer && stream->Seek(zero, STREAM_SEEK_SET, nullptr) == S_OK &&
            stream->Read(buffer, (ULONG)total, &read) == S_OK && read == total) {
            std::memmove(buffer, buffer + skip, total - skip);
            *out = buffer;
            *outLen = total - skip;
            ok = 1;
        } else {
            std::free(buffer);
        }
    }
    stream->Release();
    return ok;
}

bool sane(Gdiplus::Image& image) {
    return image.GetLastStatus() == Gdiplus::Ok && image.GetWidth() >= 1 && image.GetHeight() >= 1 &&
           image.GetWidth() <= 8192 && image.GetHeight() <= 8192;
}
}  // namespace

extern "C" {
// CF_DIB bytes (BITMAPINFOHEADER, optional colour table or masks, pixels) to PNG.
int ss_dib_to_png(const uint8_t* dib, size_t len, uint8_t** out, size_t* outLen) {
    if (!dib || !out || !outLen || len < sizeof(BITMAPINFOHEADER) || len > 256u * 1024 * 1024 || !started()) return 0;
    BITMAPINFOHEADER header;
    std::memcpy(&header, dib, sizeof header);
    if (header.biSize < sizeof(BITMAPINFOHEADER) || header.biSize > len) return 0;
    DWORD table = header.biClrUsed ? header.biClrUsed : (header.biBitCount <= 8 ? 1u << header.biBitCount : 0);
    DWORD offset = header.biSize + table * sizeof(RGBQUAD);
    if (header.biSize == sizeof(BITMAPINFOHEADER) && header.biCompression == BI_BITFIELDS) offset += 3 * sizeof(DWORD);
    if (offset > len) return 0;
    BITMAPFILEHEADER file{};
    file.bfType = 0x4D42;
    file.bfSize = (DWORD)(sizeof file + len);
    file.bfOffBits = (DWORD)(sizeof file + offset);
    IStream* stream = streamFrom(dib, len, &file, sizeof file);
    if (!stream) return 0;
    int ok = 0;
    {
        Gdiplus::Bitmap image(stream);
        if (sane(image)) ok = save(image, L"image/png", 0, out, outLen);
    }
    stream->Release();
    return ok;
}

// PNG to CF_DIB bytes: the BMP encoding without its 14-byte file header.
int ss_png_to_dib(const uint8_t* png, size_t len, uint8_t** out, size_t* outLen) {
    static const uint8_t signature[8] = {0x89, 'P', 'N', 'G', '\r', '\n', 0x1A, '\n'};
    if (!png || !out || !outLen || len < 33 || std::memcmp(png, signature, 8) != 0 || !started()) return 0;
    IStream* stream = streamFrom(png, len);
    if (!stream) return 0;
    int ok = 0;
    {
        Gdiplus::Bitmap image(stream);
        if (sane(image)) ok = save(image, L"image/bmp", sizeof(BITMAPFILEHEADER), out, outLen);
    }
    stream->Release();
    return ok;
}

void ss_image_free(uint8_t* bytes) { std::free(bytes); }
}
