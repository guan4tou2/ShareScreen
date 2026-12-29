#pragma once

#include <d3d11_4.h>
#include <d2d1_1.h>
#include <dxgi1_5.h>
#include <wrl/client.h>
#include "receiver_policy.hpp"

// Window-thread-owned. The decoder uses the same D3D device through Media
// Foundation's device manager. Its output samples stay alive until presented.
//
// The swap chain lives on its own borderless child window (0.15) so it can use the flip model:
// two buffers, FLIP_DISCARD and, where the system allows it, tearing. Presents then skip the DWM
// copy a blt-model swap chain needs. A flip-model HWND can never draw with GDI again, so the
// parent keeps GDI for the software path: when the GPU fails, deleting the presenter destroys
// the child and the parent's own WM_PAINT shows through.
class GpuPresenter {
    UINT sourceWidth=1920,sourceHeight=1080,sourceFPS=30;
    using ColorSpace = D3D11_VIDEO_PROCESSOR_COLOR_SPACE;
    template<class T> using ComPtr = Microsoft::WRL::ComPtr<T>;

    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11VideoDevice> video;
    ComPtr<ID3D11VideoContext> context;
    ComPtr<IMFDXGIDeviceManager> manager;
    ComPtr<IDXGISwapChain1> swap_chain;
    ComPtr<ID3D11VideoProcessorEnumerator> enumerator;
    ComPtr<ID3D11VideoProcessor> processor;
    ComPtr<ID3D11VideoProcessorOutputView> target;
    ComPtr<ID2D1Bitmap1> video_bitmap;
    ComPtr<ID2D1DeviceContext> drawing;
    ComPtr<ID2D1Bitmap1> drawing_target;
    ComPtr<ID2D1Bitmap1> cursor_bitmap;
    UINT width = 0, height = 0, input_height = 0;
    uint64_t cursor_revision = 0;
    uint64_t converted_id = 0;
    HWND surface_window = nullptr;
    bool tearing = false;

    // Hit tests fall through to the parent, which owns input, the hidden cursor and GDI.
    static LRESULT CALLBACK surface_proc(HWND window, UINT msg, WPARAM w, LPARAM l) {
        switch (msg) {
            case WM_NCHITTEST: return HTTRANSPARENT;
            case WM_ERASEBKGND: return 1;
            case WM_PAINT: ValidateRect(window, nullptr); return 0;
            default: return DefWindowProcW(window, msg, w, l);
        }
    }
    HRESULT ensure_surface(HWND parent, UINT w, UINT h) {
        if (surface_window) {
            return SetWindowPos(surface_window, nullptr, 0, 0, int(w), int(h), SWP_NOZORDER | SWP_NOACTIVATE)
                ? S_OK : HRESULT_FROM_WIN32(GetLastError());
        }
        WNDCLASSW cls{};
        cls.lpfnWndProc = surface_proc;
        cls.hInstance = GetModuleHandleW(nullptr);
        cls.lpszClassName = L"ShareScreenReceiverSurface";
        if (!RegisterClassW(&cls) && GetLastError() != ERROR_CLASS_ALREADY_EXISTS) return HRESULT_FROM_WIN32(GetLastError());
        surface_window = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, cls.lpszClassName, L"", WS_CHILD | WS_VISIBLE | WS_DISABLED,
                                         0, 0, int(w), int(h), parent, nullptr, cls.hInstance, nullptr);
        return surface_window ? S_OK : HRESULT_FROM_WIN32(GetLastError());
    }

    HRESULT configure(HWND window, UINT w, UINT h, UINT source_height) {
        if (processor && width == w && height == h && input_height == source_height) return S_OK;
        drawing->SetTarget(nullptr);
        drawing_target.Reset();
        target.Reset();
        video_bitmap.Reset();
        processor.Reset();
        enumerator.Reset();
        converted_id = 0;
        HRESULT hr;
        if (FAILED(hr = ensure_surface(window, w, h))) return hr;
        if (swap_chain) {
            hr = swap_chain->ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, tearing ? DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING : 0);
        } else {
            ComPtr<IDXGIDevice> dxgi;
            ComPtr<IDXGIAdapter> adapter;
            ComPtr<IDXGIFactory2> factory;
            if (FAILED(hr = device.As(&dxgi)) || FAILED(hr = dxgi->GetAdapter(&adapter)) ||
                FAILED(hr = adapter->GetParent(IID_PPV_ARGS(&factory)))) return hr;
            ComPtr<IDXGIFactory5> factory5;
            BOOL allow = FALSE;
            tearing = SUCCEEDED(factory.As(&factory5)) &&
                      SUCCEEDED(factory5->CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, &allow, sizeof(allow))) && allow;
            DXGI_SWAP_CHAIN_DESC1 desc{};
            desc.Width = w;
            desc.Height = h;
            desc.Format = DXGI_FORMAT_B8G8R8A8_UNORM;
            desc.SampleDesc.Count = 1;
            desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
            desc.BufferCount = 2;
            desc.SwapEffect = DXGI_SWAP_EFFECT_FLIP_DISCARD;
            desc.AlphaMode = DXGI_ALPHA_MODE_IGNORE;
            desc.Flags = tearing ? DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING : 0;
            hr = factory->CreateSwapChainForHwnd(device.Get(), surface_window, &desc, nullptr, nullptr, &swap_chain);
            // The child is ours alone; Alt+Enter must not take it full screen.
            if (SUCCEEDED(hr)) factory->MakeWindowAssociation(surface_window, DXGI_MWA_NO_ALT_ENTER);
        }
        if (FAILED(hr)) return hr;
        D3D11_VIDEO_PROCESSOR_CONTENT_DESC content{};
        content.InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
        content.InputFrameRate = {sourceFPS, 1};
        content.InputWidth = sourceWidth;
        content.InputHeight = source_height;
        content.OutputFrameRate = {60, 1};
        content.OutputWidth = w;
        content.OutputHeight = h;
        content.Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL;
        if (FAILED(hr = video->CreateVideoProcessorEnumerator(&content, &enumerator)) ||
            FAILED(hr = video->CreateVideoProcessor(enumerator.Get(), 0, &processor))) return hr;
        ComPtr<ID3D11Texture2D> buffer;
        ComPtr<IDXGISurface> surface;
        if (FAILED(hr = swap_chain->GetBuffer(0, IID_PPV_ARGS(&buffer))) || FAILED(hr = buffer.As(&surface))) return hr;
        D2D1_BITMAP_PROPERTIES1 properties{};
        properties.pixelFormat = {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_IGNORE};
        properties.dpiX = properties.dpiY = 96;
        properties.bitmapOptions = D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW;
        hr = drawing->CreateBitmapFromDxgiSurface(surface.Get(), &properties, &drawing_target);
        if (FAILED(hr)) return hr;
        drawing->SetTarget(drawing_target.Get());
        drawing->SetUnitMode(D2D1_UNIT_MODE_PIXELS);
        // Keep the converted frame on the GPU. Cursor-only repaints reuse this
        // texture instead of running the video processor for every mouse event.
        D3D11_TEXTURE2D_DESC clean_desc{};
        buffer->GetDesc(&clean_desc);
        clean_desc.BindFlags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        clean_desc.MiscFlags = 0;
        ComPtr<ID3D11Texture2D> clean;
        if (FAILED(hr = device->CreateTexture2D(&clean_desc, nullptr, &clean))) return hr;
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC view{};
        view.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D;
        if (FAILED(hr = video->CreateVideoProcessorOutputView(clean.Get(), enumerator.Get(), &view, &target)) ||
            FAILED(hr = clean.As(&surface))) return hr;
        properties.bitmapOptions = D2D1_BITMAP_OPTIONS_NONE;
        if (FAILED(hr = drawing->CreateBitmapFromDxgiSurface(surface.Get(), &properties, &video_bitmap))) return hr;
        D3D11_VIDEO_COLOR black{};
        black.RGBA.A = 1.0f;
        context->VideoProcessorSetOutputBackgroundColor(processor.Get(), FALSE, &black);
        ColorSpace input{};
        input.YCbCr_Matrix = 1; // BT.709 NV12 from VideoToolbox; 0-255 only when the sender said so.
        input.Nominal_Range = full_range ? D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_0_255 : D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_16_235;
        context->VideoProcessorSetStreamColorSpace(processor.Get(), 0, &input);
        context->VideoProcessorSetStreamAutoProcessingMode(processor.Get(), 0, FALSE);
        ColorSpace output{};
        output.Nominal_Range = D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_0_255;
        context->VideoProcessorSetOutputColorSpace(processor.Get(), &output);
        width = w;
        height = h;
        input_height = source_height;
        return S_OK;
    }

    HRESULT convert(HWND window, IMFSample *sample, uint64_t frame_id, int w, int h,
                    const sharescreen::ContentRect &content) {
        if (frame_id == converted_id && width == UINT(w) && height == UINT(h)) return S_OK;
        ComPtr<IMFMediaBuffer> buffer;
        ComPtr<IMFDXGIBuffer> dxgi;
        ComPtr<ID3D11Texture2D> texture;
        UINT index = 0;
        HRESULT hr;
        if (FAILED(hr = sample->GetBufferByIndex(0, &buffer)) || FAILED(hr = buffer.As(&dxgi)) ||
            FAILED(hr = dxgi->GetResource(IID_PPV_ARGS(&texture))) || FAILED(hr = dxgi->GetSubresourceIndex(&index))) return hr;
        D3D11_TEXTURE2D_DESC desc{};
        texture->GetDesc(&desc);
        // NV12, or AYUV for a 4:4:4 stream; the video processor scales and converts both.
        if ((desc.Format != DXGI_FORMAT_NV12 && desc.Format != DXGI_FORMAT_AYUV) || desc.Width != sourceWidth || desc.Height < sourceHeight || desc.Height > sourceHeight+63 ||
            desc.MipLevels != 1 || index >= desc.ArraySize) return E_INVALIDARG;
        if (FAILED(hr = configure(window, w, h, desc.Height))) return hr;
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC view{};
        view.ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D;
        view.Texture2D.ArraySlice = index;
        ComPtr<ID3D11VideoProcessorInputView> input;
        if (FAILED(hr = video->CreateVideoProcessorInputView(texture.Get(), enumerator.Get(), &view, &input))) return hr;
        const RECT source{0, 0, LONG(sourceWidth), LONG(sourceHeight)};
        const RECT destination{content.x, content.y, content.x + content.width, content.y + content.height};
        const RECT output{0, 0, w, h};
        context->VideoProcessorSetStreamSourceRect(processor.Get(), 0, TRUE, &source);
        context->VideoProcessorSetStreamDestRect(processor.Get(), 0, TRUE, &destination);
        context->VideoProcessorSetOutputTargetRect(processor.Get(), TRUE, &output);
        D3D11_VIDEO_PROCESSOR_STREAM stream{};
        stream.Enable = TRUE;
        stream.pInputSurface = input.Get();
        hr = context->VideoProcessorBlt(processor.Get(), target.Get(), 0, 1, &stream);
        if (SUCCEEDED(hr)) converted_id = frame_id;
        return hr;
    }

public:
    // The sender's picture uses 0-255 (0.15); set before initialize().
    bool full_range = false;
    GpuPresenter() = default;
    GpuPresenter(const GpuPresenter &) = delete;
    GpuPresenter &operator=(const GpuPresenter &) = delete;
    // Runs on the window thread. Without the child the parent's GDI path is visible again.
    ~GpuPresenter() {
        if (drawing) drawing->SetTarget(nullptr);
        drawing_target.Reset();
        swap_chain.Reset();
        if (surface_window && IsWindow(surface_window)) DestroyWindow(surface_window);
    }
    HRESULT initialize(UINT sw,UINT sh,UINT fps) {
        sourceWidth=sw;sourceHeight=sh;sourceFPS=fps;
        ComPtr<ID3D11DeviceContext> immediate;
        HRESULT hr = D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr,
                                       D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                                       nullptr, 0, D3D11_SDK_VERSION, &device, nullptr, &immediate);
        if (FAILED(hr)) return hr;
        ComPtr<ID3D11Multithread> protection;
        if (FAILED(hr = immediate.As(&protection)) || FAILED(hr = device.As(&video)) ||
            FAILED(hr = immediate.As(&context))) return hr;
        protection->SetMultithreadProtected(TRUE);
        UINT token = 0;
        if (FAILED(hr = MFCreateDXGIDeviceManager(&token, &manager)) ||
            FAILED(hr = manager->ResetDevice(device.Get(), token))) return hr;
        ComPtr<IDXGIDevice> dxgi;
        ComPtr<ID2D1Factory1> factory;
        ComPtr<ID2D1Device> d2d_device;
        if (FAILED(hr = device.As(&dxgi)) ||
            FAILED(hr = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, __uuidof(ID2D1Factory1),
                                         nullptr, reinterpret_cast<void **>(factory.GetAddressOf()))) ||
            FAILED(hr = factory->CreateDevice(dxgi.Get(), &d2d_device))) return hr;
        return d2d_device->CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE, &drawing);
    }

    IMFDXGIDeviceManager *device_manager() const { return manager.Get(); }

    HRESULT present(HWND window, IMFSample *sample, uint64_t frame_id, int w, int h, const sharescreen::ContentRect &content,
                    const sharescreen::CursorRect &cursor, const uint8_t *picture, int picture_width,
                    int picture_height, uint64_t revision) {
        HRESULT hr = convert(window, sample, frame_id, w, h, content);
        if (FAILED(hr)) return hr;
        if (!cursor.empty()) {
            if (!cursor_bitmap || revision != cursor_revision) {
                D2D1_BITMAP_PROPERTIES1 properties{};
                properties.pixelFormat = {DXGI_FORMAT_B8G8R8A8_UNORM, D2D1_ALPHA_MODE_PREMULTIPLIED};
                properties.dpiX = properties.dpiY = 96;
                cursor_bitmap.Reset();
                if (FAILED(hr = drawing->CreateBitmap({UINT(picture_width), UINT(picture_height)}, picture,
                                                       picture_width * 4, &properties, &cursor_bitmap))) return hr;
                cursor_revision = revision;
            }
        }
        drawing->BeginDraw();
        const D2D1_RECT_F full{0, 0, float(w), float(h)};
        drawing->DrawBitmap(video_bitmap.Get(), &full, 1.0f, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, nullptr, nullptr);
        if (!cursor.empty()) {
            const D2D1_RECT_F rect{float(cursor.x), float(cursor.y), float(cursor.x + cursor.width), float(cursor.y + cursor.height)};
            // A cursor drawn at its own size stays pixel-exact; a scaled one is smoothed.
            const auto mode = sharescreen::smooth_scaling(picture_width, picture_height, cursor.width, cursor.height)
                                  ? D2D1_INTERPOLATION_MODE_LINEAR : D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
            drawing->DrawBitmap(cursor_bitmap.Get(), &rect, 1.0f, mode, nullptr, nullptr);
        }
        if (FAILED(hr = drawing->EndDraw())) return hr;
        return swap_chain->Present(0, DXGI_PRESENT_DO_NOT_WAIT | (tearing ? DXGI_PRESENT_ALLOW_TEARING : 0));
    }
};
