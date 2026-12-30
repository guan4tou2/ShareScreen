#define NOMINMAX
#include <string>
#include <algorithm>
#include <cwctype>
#include <climits>
#include <cstdio>
#include "aspect_fit.hpp"
#include "receiver_policy.hpp"
// The ordered transport waits for a free decoder slot before posting a reference frame.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <wmcodecdsp.h>
#include <codecapi.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <memory>
#include <new>
#include "gpu_presenter.hpp"
#include "covered_window.hpp"

static uint64_t perf_us() {
    static const uint64_t frequency=[](){LARGE_INTEGER f;QueryPerformanceFrequency(&f);return (uint64_t)f.QuadPart;}();
    LARGE_INTEGER now;QueryPerformanceCounter(&now);
    return (uint64_t)now.QuadPart/frequency*1000000 + (uint64_t)now.QuadPart%frequency*1000000/frequency;
}
struct Receiver {
    UINT sw,sh,fps; bool hevc,full_range,chroma444,ayuv; LONGLONG frameDuration;
    volatile LONG refs,closed,stopping;
    volatile LONG gpu_fallback;
    // A new decoder shows a picture only from the next key frame. Set when the decoder is
    // replaced mid-stream; the session asks the sender for a key frame at once.
    volatile LONG refresh_wanted;
    HANDLE ready,done;
    // Decoding and colour conversion run on their own thread. A 1080p frame took
    // 54 ms to decode and 19 ms to convert on the 2026-11-26 hardware run; on the
    // window thread that stalled every cursor repaint for as long.
    HANDLE packet,decoder_thread;
    // Finished frame waiting for the window thread, guarded by `lock`.
    uint8_t *ready_pixels;
    IMFSample *ready_sample,*sample;
    GpuPresenter *gpu;
    bool gpu_decode,gpu_retry;
    unsigned gpu_packets_without_output;
    uint64_t gpu_wait_started;
    uint64_t ready_id;
    HWND window;
    RECT target;
    HWND lastForeground;
    ULONGLONG retryForeground;
    CRITICAL_SECTION lock;
    // One additional packet absorbs adjacent arrivals at 60 Hz. Keep references
    // in order. Both slots are owned under lock and drained before waiting.
    uint8_t *next_packet;
    size_t next_len;
    uint64_t next_id;
    uint8_t *pending,*pixels;
    size_t pending_len;
    uint64_t pending_id,decoded_id,painted_id;
    HRESULT error;
    IMFTransform *decoder;
    uint32_t output_w,output_h,pitch;
    uint64_t perf_start,received,painted,converted,overwritten,decode_time,convert_time,paint_time;
    uint32_t metrics[13],presentation_backend;
    int client_width,client_height;bool metrics_ready;
    // Cursor overlay measurements, guarded by `lock`: updates received, updates
    // painted, and how long the oldest unpainted update waited.
    uint64_t cursor_received,cursor_painted,cursor_wait_total,cursor_wait_max,cursor_pending_since;
    // UI-thread-owned canvas. No visible clear until a complete frame is composed.
    HDC canvas;
    HBITMAP canvas_bitmap;
    HGDIOBJ canvas_original;
    int canvas_width,canvas_height;
    // The canvas holds the clean composited video. It is recomposed only for a
    // new frame or a new size, so cursor-only repaints stay cheap.
    bool frame_dirty;
    // Sender cursor, guarded by `lock`. Written by the network thread.
    int cursor_x,cursor_y,cursor_width,cursor_height,cursor_hot_x,cursor_hot_y;
    bool cursor_visible;
    uint8_t cursor_pixels[sharescreen::kCursorMaxEdge*sharescreen::kCursorMaxEdge*4];
    uint64_t cursor_revision;
    volatile LONG cursor_posted;
    // UI-thread-owned: where the cursor was last painted, and the scratch
    // surface used to blend it without touching the clean canvas.
    RECT cursor_drawn;
    HDC patch;
    HBITMAP patch_bitmap;
    HGDIOBJ patch_original;
    uint8_t *patch_pixels;
    int patch_width,patch_height;
};
#define WM_SS_CURSOR (WM_APP+1)
#define WM_SS_FRAME (WM_APP+2)
static void discard_patch(Receiver *r) {
    if(r->patch){SelectObject(r->patch,r->patch_original);DeleteDC(r->patch);}
    if(r->patch_bitmap)DeleteObject(r->patch_bitmap);
    r->patch=nullptr;r->patch_bitmap=nullptr;r->patch_original=nullptr;r->patch_pixels=nullptr;
    r->patch_width=0;r->patch_height=0;
}
// Grows only; a cursor picture is at most 48 source pixels on each edge.
static bool ensure_patch(Receiver *r,HDC target,int width,int height) {
    if(width<1||height<1||width>4096||height>4096)return false;
    if(r->patch&&r->patch_width>=width&&r->patch_height>=height)return true;
    width=std::max(width,r->patch_width);height=std::max(height,r->patch_height);
    HDC dc=CreateCompatibleDC(target);if(!dc)return false;
    BITMAPINFO info={};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth=width;info.bmiHeader.biHeight=-height;
    info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;info.bmiHeader.biCompression=BI_RGB;
    void *pixels=nullptr;
    HBITMAP bitmap=CreateDIBSection(target,&info,DIB_RGB_COLORS,&pixels,nullptr,0);
    if(!bitmap||!pixels){if(bitmap)DeleteObject(bitmap);DeleteDC(dc);return false;}
    HGDIOBJ original=SelectObject(dc,bitmap);
    if(!original||original==HGDI_ERROR){DeleteDC(dc);DeleteObject(bitmap);return false;}
    discard_patch(r);r->patch=dc;r->patch_bitmap=bitmap;r->patch_original=original;
    r->patch_pixels=(uint8_t*)pixels;r->patch_width=width;r->patch_height=height;return true;
}
static void discard_canvas(Receiver *r) {
    if(r->canvas){SelectObject(r->canvas,r->canvas_original);DeleteDC(r->canvas);}
    if(r->canvas_bitmap)DeleteObject(r->canvas_bitmap);
    r->canvas=nullptr;r->canvas_bitmap=nullptr;r->canvas_original=nullptr;
    r->canvas_width=0;r->canvas_height=0;
}
static bool ensure_canvas(Receiver *r,HDC target,int width,int height) {
    if(!sharescreen::backing_store_fits(width,height))return false;
    if(r->canvas&&r->canvas_width==width&&r->canvas_height==height)return true;
    HDC canvas=CreateCompatibleDC(target);if(!canvas)return false;
    BITMAPINFO info={};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);
    info.bmiHeader.biWidth=width;info.bmiHeader.biHeight=-height;
    info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;info.bmiHeader.biCompression=BI_RGB;
    void *pixels=nullptr;
    HBITMAP bitmap=CreateDIBSection(target,&info,DIB_RGB_COLORS,&pixels,nullptr,0);
    if(!bitmap){DeleteDC(canvas);return false;}
    HGDIOBJ original=SelectObject(canvas,bitmap);
    if(!original||original==HGDI_ERROR){DeleteDC(canvas);DeleteObject(bitmap);return false;}
    discard_canvas(r);r->canvas=canvas;r->canvas_bitmap=bitmap;r->canvas_original=original;
    r->canvas_width=width;r->canvas_height=height;r->frame_dirty=true;return true;
}
static void release(Receiver *r) {
    if(InterlockedDecrement(&r->refs)==0) {
        CloseHandle(r->ready);CloseHandle(r->done);if(r->packet)CloseHandle(r->packet);
        DeleteCriticalSection(&r->lock);free(r->pending);free(r->next_packet);free(r->pixels);free(r->ready_pixels);
        if(r->ready_sample)r->ready_sample->Release();
        free(r);
    }
}
// NV12, or (0.15) packed AYUV for a 4:4:4 stream: the system HEVC decoder offers only AYUV
// after a 4:4:4 stream's format change, in software and with D3D11 alike.
static HRESULT configure_output(Receiver *r) {
    for(DWORD i=0;i<64;i++) {
        IMFMediaType *type=nullptr;HRESULT hr=r->decoder->GetOutputAvailableType(0,i,&type);if(FAILED(hr))return hr;
        GUID sub={};type->GetGUID(MF_MT_SUBTYPE,&sub);
        const bool ayuv=r->chroma444&&sub==MFVideoFormat_AYUV;
        if(sub==MFVideoFormat_NV12||ayuv) {
            UINT64 size=0;hr=type->GetUINT64(MF_MT_FRAME_SIZE,&size);
            UINT32 w=(UINT32)(size>>32),h=(UINT32)size;
            if(FAILED(hr)||w!=r->sw||h<r->sh||h>r->sh+63||(!ayuv&&(h%2))){type->Release();return E_INVALIDARG;}
            hr=r->decoder->SetOutputType(0,type,0);
            const UINT32 bytes=ayuv?4:1;
            UINT32 pitch=w*bytes;type->GetUINT32(MF_MT_DEFAULT_STRIDE,&pitch);
            type->Release();if(FAILED(hr))return hr;
            if(!r->gpu_decode&&(pitch<w*bytes||pitch>4096*bytes))return E_INVALIDARG;
            r->output_w=w;r->output_h=h;r->pitch=pitch;r->ayuv=ayuv;return S_OK;
        }type->Release();
    }return E_FAIL;
}
// Bytes of one decoded picture in system memory.
static size_t picture_bytes(const Receiver *r){return r->ayuv?(size_t)r->pitch*r->output_h:(size_t)r->pitch*r->output_h*3/2;}
static HRESULT initialize(Receiver *r,IMFDXGIDeviceManager *manager=nullptr) {
    HRESULT hr=E_FAIL;
    if(r->hevc){
        MFT_REGISTER_TYPE_INFO input{MFMediaType_Video,MFVideoFormat_HEVC};
        IMFActivate **list=nullptr;UINT32 count=0;
        hr=MFTEnumEx(MFT_CATEGORY_VIDEO_DECODER,MFT_ENUM_FLAG_SYNCMFT|MFT_ENUM_FLAG_SORTANDFILTER,&input,nullptr,&list,&count);
        if(FAILED(hr))return hr;
        hr=MF_E_TOPO_CODEC_NOT_FOUND;
        for(UINT32 i=0;i<count;i++){
            if(FAILED(hr))hr=list[i]->ActivateObject(IID_IMFTransform,(void**)&r->decoder);
            list[i]->Release();
        }
        CoTaskMemFree(list);
    }else hr=CoCreateInstance(CLSID_CMSH264DecoderMFT,nullptr,CLSCTX_INPROC_SERVER,IID_IMFTransform,(void**)&r->decoder);
    if(FAILED(hr))return hr;
    if(manager) {
        Microsoft::WRL::ComPtr<IMFAttributes> attributes;
        UINT32 aware=0;
        hr=r->decoder->GetAttributes(&attributes);
        if(FAILED(hr)||FAILED(attributes->GetUINT32(MF_SA_D3D11_AWARE,&aware))||!aware)return E_NOINTERFACE;
        hr=r->decoder->ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER,reinterpret_cast<ULONG_PTR>(manager));
        if(FAILED(hr))return hr;
    }
    r->gpu_decode=manager!=nullptr;
    r->gpu_packets_without_output=0;
    Microsoft::WRL::ComPtr<ICodecAPI> codec;
    hr=r->decoder->QueryInterface(IID_ICodecAPI,reinterpret_cast<void**>(codec.GetAddressOf()));
    if(SUCCEEDED(hr)) {
        VARIANT value={};value.vt=VT_UI4;value.ulVal=1;
        hr=codec->SetValue(&CODECAPI_AVLowLatencyMode,&value);
    }
    if(FAILED(hr) && r->hevc) {
        // The HEVC extension exposes IMFAttributes without ICodecAPI on some PCs.
        // MF_LOW_LATENCY and CODECAPI_AVLowLatencyMode share the same GUID.
        Microsoft::WRL::ComPtr<IMFAttributes> attributes;
        hr=r->decoder->GetAttributes(&attributes);
        if(SUCCEEDED(hr))hr=attributes->SetUINT32(CODECAPI_AVLowLatencyMode,TRUE);
    }
    if(FAILED(hr))return hr;
    IMFMediaType *type=nullptr;hr=MFCreateMediaType(&type);if(FAILED(hr))return hr;
    type->SetGUID(MF_MT_MAJOR_TYPE,MFMediaType_Video);type->SetGUID(MF_MT_SUBTYPE,r->hevc?MFVideoFormat_HEVC:MFVideoFormat_H264);
    type->SetUINT64(MF_MT_FRAME_SIZE,((UINT64)r->sw<<32)|r->sh);
    type->SetUINT64(MF_MT_FRAME_RATE,((UINT64)r->fps<<32)|1);
    type->SetUINT64(MF_MT_PIXEL_ASPECT_RATIO,((UINT64)1<<32)|1);
    type->SetUINT32(MF_MT_INTERLACE_MODE,MFVideoInterlace_Progressive);
    hr=r->decoder->SetInputType(0,type,0);type->Release();if(FAILED(hr))return hr;
    hr=configure_output(r);if(FAILED(hr))return hr;
    r->decoder->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,0);
    return r->decoder->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM,0);
}
static HRESULT switch_to_software(Receiver *r) {
    if(r->decoder){r->decoder->Release();r->decoder=nullptr;}
    return initialize(r);
}
// Mid-stream replacement: the new decoder has no reference frames.
static HRESULT replace_decoder(Receiver *r) {
    InterlockedExchange(&r->refresh_wanted,1);
    return switch_to_software(r);
}
static HRESULT convert(Receiver *r,IMFSample *sample,uint64_t frame_id) {
    const uint64_t started=perf_us();
    IMFMediaBuffer *buffer=nullptr;HRESULT hr=sample->ConvertToContiguousBuffer(&buffer);if(FAILED(hr))return hr;
    BYTE *data=nullptr;DWORD length=0,max=0;hr=buffer->Lock(&data,&max,&length);
    if(FAILED(hr)){buffer->Release();return hr;}
    const size_t need=picture_bytes(r);
    if(length<need){buffer->Unlock();buffer->Release();return E_INVALIDARG;}
    uint8_t *rgb=(uint8_t*)malloc(r->sw*r->sh*4);if(!rgb){buffer->Unlock();buffer->Release();return E_OUTOFMEMORY;}
    if(r->ayuv) {
        // Media Foundation AYUV: V, U, Y, A in each 4-byte pixel.
        for(uint32_t y=0;y<r->sh;y++) for(uint32_t x=0;x<r->sw;x++) {
            const BYTE *p=data+(size_t)y*r->pitch+(size_t)x*4;
            sharescreen::yuv_to_bgra(p[2],p[1],p[0],r->full_range,rgb+((size_t)y*r->sw+x)*4);
        }
    } else for(uint32_t y=0;y<r->sh;y++) for(uint32_t x=0;x<r->sw;x++) {
        const BYTE *uv=data+(size_t)r->pitch*r->output_h+(size_t)(y/2)*r->pitch+(x&~1u);
        sharescreen::yuv_to_bgra(data[(size_t)y*r->pitch+x],uv[0],uv[1],r->full_range,rgb+((size_t)y*r->sw+x)*4);
    }
    buffer->Unlock();buffer->Release();
    // Hand over to the window thread; an unconsumed older frame is replaced.
    // Pixels and their frame number change together, so the window thread can
    // never pair a new picture with an older number.
    EnterCriticalSection(&r->lock);
    auto replaced=r->ready_sample;r->ready_sample=nullptr;
    free(r->ready_pixels);r->ready_pixels=rgb;r->ready_id=frame_id;r->converted++;r->convert_time+=perf_us()-started;
    LeaveCriticalSection(&r->lock);
    if(replaced)replaced->Release();
    return S_OK;
}
static HRESULT decode(Receiver *r,const uint8_t *data,size_t length,uint64_t id) {
    const uint64_t started=perf_us();
    IMFSample *input=nullptr;IMFMediaBuffer *buffer=nullptr;HRESULT hr=MFCreateSample(&input);if(FAILED(hr))return hr;
    hr=MFCreateMemoryBuffer((DWORD)length,&buffer);if(FAILED(hr)){input->Release();return hr;}
    BYTE *ptr=nullptr;hr=buffer->Lock(&ptr,nullptr,nullptr);
    if(SUCCEEDED(hr)){memcpy(ptr,data,length);buffer->Unlock();hr=buffer->SetCurrentLength((DWORD)length);}
    if(SUCCEEDED(hr))hr=input->AddBuffer(buffer);buffer->Release();
    input->SetSampleTime((LONGLONG)(id*r->frameDuration));input->SetSampleDuration(r->frameDuration);
    if(SUCCEEDED(hr))hr=r->decoder->ProcessInput(0,input,0);input->Release();if(FAILED(hr))return hr;
    if(r->gpu_decode && ++r->gpu_packets_without_output==1)r->gpu_wait_started=GetTickCount64();
    for(int attempt=0;attempt<8;attempt++) {
        MFT_OUTPUT_STREAM_INFO info={};hr=r->decoder->GetOutputStreamInfo(0,&info);if(FAILED(hr))return hr;
        IMFSample *output=nullptr;
        const bool provides=(info.dwFlags&MFT_OUTPUT_STREAM_PROVIDES_SAMPLES)||
            (r->gpu_decode&&(info.dwFlags&MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES));
        if(r->gpu_decode&&!provides)return E_NOINTERFACE;
        if(!provides) {
            hr=MFCreateSample(&output);if(FAILED(hr))return hr;
            IMFMediaBuffer *outBuffer=nullptr;
            DWORD size=info.cbSize;if(size<picture_bytes(r))size=(DWORD)picture_bytes(r);
            if(size>64*1024*1024){output->Release();return E_INVALIDARG;}
            hr=MFCreateAlignedMemoryBuffer(size,info.cbAlignment,&outBuffer);
            if(SUCCEEDED(hr)){hr=output->AddBuffer(outBuffer);outBuffer->Release();}
            if(FAILED(hr)){output->Release();return hr;}
        }
        MFT_OUTPUT_DATA_BUFFER result={};result.dwStreamID=0;result.pSample=output;DWORD status=0;
        hr=r->decoder->ProcessOutput(0,1,&result,&status);
        if(result.pEvents)result.pEvents->Release();
        if(hr==MF_E_TRANSFORM_STREAM_CHANGE) {
            if(result.pSample)result.pSample->Release();
            hr=configure_output(r);if(FAILED(hr))return hr;continue;
        }
        if(hr==MF_E_TRANSFORM_NEED_MORE_INPUT){
            if(result.pSample)result.pSample->Release();
            // Independent IDRs should produce output promptly. Leave time for
            // decoder buffering, while still falling back before first-frame timeout.
            return sharescreen::stalled_decode(r->gpu_packets_without_output,r->gpu_wait_started,GetTickCount64())?E_FAIL:S_OK;
        }
        if(FAILED(hr)){if(result.pSample)result.pSample->Release();return hr;}
        if(!result.pSample)return E_FAIL;
        LONGLONG timestamp=0;hr=result.pSample->GetSampleTime(&timestamp);
        if(FAILED(hr)||timestamp<=0||timestamp%r->frameDuration!=0){result.pSample->Release();return E_INVALIDARG;}
        EnterCriticalSection(&r->lock);r->decode_time+=perf_us()-started;LeaveCriticalSection(&r->lock);
        const auto frame_id=(uint64_t)(timestamp/r->frameDuration);
        if(r->gpu_decode) {
            r->gpu_packets_without_output=0;
            EnterCriticalSection(&r->lock);
            auto replaced=r->ready_sample;r->ready_sample=result.pSample;r->ready_id=frame_id;r->converted++;
            LeaveCriticalSection(&r->lock);
            if(replaced)replaced->Release();
        } else {
            hr=convert(r,result.pSample,frame_id);result.pSample->Release();if(FAILED(hr))return hr;
        }
        // The window thread takes the frame and paints it; first-frame readiness
        // is recorded in WM_PAINT only after successful rendering.
        PostMessageW(r->window,WM_SS_FRAME,0,0);
    }return E_FAIL;
}
static void remember_cursor(Receiver *r,const sharescreen::CursorRect &cursor,int width,int height) {
    const auto area=sharescreen::painted_cursor(cursor,width,height);
    r->cursor_drawn={area.x,area.y,area.x+area.width,area.y+area.height};
}
static LRESULT CALLBACK wndproc(HWND window,UINT msg,WPARAM w,LPARAM l) {
    Receiver *r=(Receiver*)GetWindowLongPtrW(window,GWLP_USERDATA);
    if(msg==WM_NCCREATE){r=(Receiver*)((CREATESTRUCTW*)l)->lpCreateParams;SetWindowLongPtrW(window,GWLP_USERDATA,(LONG_PTR)r);}
    if(!r)return DefWindowProcW(window,msg,w,l);
    switch(msg) {
        case WM_ERASEBKGND:return 1; // WM_PAINT replaces the complete composited surface.
        case WM_MOUSEACTIVATE:return MA_NOACTIVATE;
        case WM_SETCURSOR:SetCursor(nullptr);return TRUE;
        case WM_RBUTTONUP:case WM_HOTKEY:PostMessageW(window,WM_CLOSE,0,0);return 0;
        case WM_TIMER: {
            if(InterlockedCompareExchange(&r->stopping,0,0)){DestroyWindow(window);return 0;}
            if(w==2){sharescreen::reveal_foreground(window,r->lastForeground,r->retryForeground);return 0;}
            if(r->gpu_retry&&r->gpu){InvalidateRect(window,nullptr,FALSE);UpdateWindow(window);}
            return 0;
        }
        case WM_SS_FRAME: {
            // Take ownership of the finished frame. Pixel storage used by WM_PAINT
            // belongs to this thread alone from here on.
            EnterCriticalSection(&r->lock);
            uint8_t *frame=r->ready_pixels;r->ready_pixels=nullptr;
            IMFSample *sample=r->ready_sample;r->ready_sample=nullptr;
            if(frame||sample)r->decoded_id=r->ready_id;
            LeaveCriticalSection(&r->lock);
            if(!frame&&!sample)return 0;
            if(r->sample)r->sample->Release();
            r->sample=sample;
            if(frame){delete r->gpu;r->gpu=nullptr;r->gpu_retry=false;}
            free(r->pixels);r->pixels=frame;r->frame_dirty=true;
            if(!IsWindowVisible(window)){
                ShowWindow(window,SW_SHOWNOACTIVATE);
                SetTimer(window,2,200,nullptr);
            }
            InvalidateRect(window,nullptr,FALSE);UpdateWindow(window);
            return 0;
        }
        case WM_SS_CURSOR: {
            // Repaint only where the cursor was and where it is now.
            InterlockedExchange(&r->cursor_posted,0);
            RECT client;GetClientRect(window,&client);
            const auto content=sharescreen::aspect_fit(client.right-client.left,client.bottom-client.top,(int)r->sw,(int)r->sh);
            EnterCriticalSection(&r->lock);
            const bool visible=r->cursor_visible;
            const auto full=sharescreen::cursor_rect(content,r->cursor_x,r->cursor_y,r->cursor_width,r->cursor_height,r->cursor_hot_x,r->cursor_hot_y);
            LeaveCriticalSection(&r->lock);
            if(!IsRectEmpty(&r->cursor_drawn))InvalidateRect(window,&r->cursor_drawn,FALSE);
            const auto next=sharescreen::clip_rect(full,client.right-client.left,client.bottom-client.top);
            if(visible&&!next.empty()){RECT area={next.x,next.y,next.x+next.width,next.y+next.height};InvalidateRect(window,&area,FALSE);}
            // WM_PAINT is the lowest-priority message. Paint now instead of after
            // whatever else is queued, so the cursor follows the hand.
            UpdateWindow(window);
            return 0;
        }
        case WM_PAINT: {
            const uint64_t started=perf_us();
            PAINTSTRUCT paint;HDC dc=BeginPaint(window,&paint);RECT client;GetClientRect(window,&client);
            const int width=client.right-client.left,height=client.bottom-client.top;
            if(width<=0||height<=0){EndPaint(window,&paint);return 0;}
            const auto content=sharescreen::aspect_fit(width,height,(int)r->sw,(int)r->sh) /* the picture's own shape (0.15: may differ from 16:9) */;
            if(r->gpu&&r->sample) {
                uint8_t picture[sizeof(r->cursor_pixels)];
                EnterCriticalSection(&r->lock);
                const int pw=r->cursor_width,ph=r->cursor_height;
                const auto cursor=r->cursor_visible?sharescreen::cursor_rect(content,r->cursor_x,r->cursor_y,pw,ph,r->cursor_hot_x,r->cursor_hot_y):sharescreen::CursorRect{};
                const uint64_t revision=r->cursor_revision,pending=r->cursor_pending_since;
                r->cursor_pending_since=0;
                if(!cursor.empty())memcpy(picture,r->cursor_pixels,(size_t)pw*ph*4);
                LeaveCriticalSection(&r->lock);
                const HRESULT hr=r->gpu->present(window,r->sample,r->decoded_id,width,height,content,cursor,picture,pw,ph,revision);
                EndPaint(window,&paint);
                if(hr==DXGI_ERROR_WAS_STILL_DRAWING||hr==DXGI_STATUS_OCCLUDED){
                    if(pending){EnterCriticalSection(&r->lock);r->cursor_pending_since=pending;LeaveCriticalSection(&r->lock);}
                    r->gpu_retry=true;return 0;
                }
                r->gpu_retry=false;
                if(FAILED(hr)){
                    if(pending){EnterCriticalSection(&r->lock);r->cursor_pending_since=pending;LeaveCriticalSection(&r->lock);}
                    InterlockedExchange(&r->gpu_fallback,1);
                    SetEvent(r->packet);
                    delete r->gpu;r->gpu=nullptr;r->sample->Release();r->sample=nullptr;
                    return 0;
                }
                remember_cursor(r,cursor,width,height);
                EnterCriticalSection(&r->lock);
                if(pending){const uint64_t waited=perf_us()-pending;
                    r->cursor_painted++;r->cursor_wait_total+=waited;r->cursor_wait_max=std::max(r->cursor_wait_max,waited);}
                if(r->painted_id!=r->decoded_id){r->painted++;r->paint_time+=perf_us()-started;}
                r->painted_id=r->decoded_id;r->client_width=width;r->client_height=height;
                r->presentation_backend=2;
                LeaveCriticalSection(&r->lock);
                return 0;
            }
            // An old GPU sample may have raced with the fallback request. Wait
            // for a software frame instead of acknowledging a blank canvas.
            if(r->sample||(!r->pixels&&InterlockedCompareExchange(&r->gpu_fallback,0,0))){EndPaint(window,&paint);return 0;}
            bool composed=ensure_canvas(r,dc,width,height);
            // Pixel storage belongs exclusively to this UI thread. Never hold the
            // packet/status lock across GDI, so an unresponsive renderer cannot block input watchdogs.
            if(composed&&r->frame_dirty) {
                RECT canvas_rect={0,0,width,height};
                composed=FillRect(r->canvas,&canvas_rect,(HBRUSH)GetStockObject(BLACK_BRUSH))!=0;
                if(composed&&r->pixels) {
                    BITMAPINFO info={};info.bmiHeader.biSize=sizeof(BITMAPINFOHEADER);info.bmiHeader.biWidth=(LONG)r->sw;info.bmiHeader.biHeight=-(LONG)r->sh;
                    info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;info.bmiHeader.biCompression=BI_RGB;
                    int result=content.width>0 ? StretchDIBits(r->canvas,content.x,content.y,content.width,content.height,0,0,r->sw,r->sh,r->pixels,&info,DIB_RGB_COLORS,SRCCOPY) : 0;
                    composed=result!=(int)GDI_ERROR&&result!=0;
                }
                if(composed)r->frame_dirty=false;
            }
            // Sender cursor: copy the small state out of the lock, then draw without it.
            static uint8_t picture[sizeof(r->cursor_pixels)];
            EnterCriticalSection(&r->lock);
            const bool cursor_visible=r->cursor_visible&&r->pixels;
            const int picture_width=r->cursor_width,picture_height=r->cursor_height;
            const auto full=sharescreen::cursor_rect(content,r->cursor_x,r->cursor_y,picture_width,picture_height,r->cursor_hot_x,r->cursor_hot_y);
            if(cursor_visible)memcpy(picture,r->cursor_pixels,(size_t)picture_width*picture_height*4);
            const uint64_t cursor_pending=r->cursor_pending_since;r->cursor_pending_since=0;
            LeaveCriticalSection(&r->lock);
            const auto visible=cursor_visible?sharescreen::clip_rect(full,width,height):sharescreen::CursorRect{0,0,0,0};
            // Blend onto a scratch copy of the canvas, so the canvas stays clean.
            bool cursor_ready=false;
            if(composed&&!visible.empty()&&ensure_patch(r,dc,visible.width,visible.height)
                &&BitBlt(r->patch,0,0,visible.width,visible.height,r->canvas,visible.x,visible.y,SRCCOPY)) {
                GdiFlush();
                sharescreen::blend_cursor(r->patch_pixels,r->patch_width*4,visible,full,picture,picture_width,picture_height);
                cursor_ready=true;
            }
            // Publish once. Never acknowledge a frame only drawn into the back buffer.
            // The cursor area is excluded from the video blit and then drawn in one
            // piece, so the cursor never flickers off between the two.
            const int saved=SaveDC(dc);
            if(cursor_ready)ExcludeClipRect(dc,visible.x,visible.y,visible.x+visible.width,visible.y+visible.height);
            bool presented=composed&&BitBlt(dc,client.left,client.top,width,height,r->canvas,0,0,SRCCOPY);
            if(saved)RestoreDC(dc,saved);
            if(presented&&cursor_ready)BitBlt(dc,visible.x,visible.y,visible.width,visible.height,r->patch,0,0,SRCCOPY);
            if(presented)remember_cursor(r,cursor_ready?visible:sharescreen::CursorRect{},width,height);
            if(presented&&cursor_pending){const uint64_t waited=perf_us()-cursor_pending;EnterCriticalSection(&r->lock);
                r->cursor_painted++;r->cursor_wait_total+=waited;r->cursor_wait_max=std::max(r->cursor_wait_max,waited);LeaveCriticalSection(&r->lock);}
            if(presented&&r->pixels){EnterCriticalSection(&r->lock);
                if(r->painted_id!=r->decoded_id){r->painted++;r->paint_time+=perf_us()-started;}
                r->painted_id=r->decoded_id;r->client_width=width;r->client_height=height;r->presentation_backend=1;LeaveCriticalSection(&r->lock);}
            if(!presented){EnterCriticalSection(&r->lock);r->error=E_FAIL;LeaveCriticalSection(&r->lock);PostMessageW(window,WM_CLOSE,0,0);}
            EndPaint(window,&paint);return 0;
        }
        case WM_CLOSE:DestroyWindow(window);return 0;
        case WM_DESTROY:InterlockedExchange(&r->closed,1);UnregisterHotKey(window,1);PostQuitMessage(0);return 0;
    }return DefWindowProcW(window,msg,w,l);
}
static DWORD WINAPI decode_worker(void *data) {
    Receiver *r=(Receiver*)data;HRESULT com=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
    if(r->fps==60)SetThreadPriority(GetCurrentThread(),THREAD_PRIORITY_ABOVE_NORMAL);
    // Keep one compressed IDR for fallback when the desktop is static and no
    // newer capture arrives after presentation fails.
    std::unique_ptr<uint8_t,decltype(&free)> last_gpu_packet(nullptr,free);
    size_t last_gpu_length=0;
    uint64_t last_gpu_id=0;
    for(;;) {
        EnterCriticalSection(&r->lock);
        bool queued=r->pending!=nullptr;
        LeaveCriticalSection(&r->lock);
        if(!queued)WaitForSingleObject(r->packet,50);
        if(InterlockedCompareExchange(&r->stopping,0,0)||InterlockedCompareExchange(&r->closed,0,0))break;
        EnterCriticalSection(&r->lock);auto packet=r->pending;auto length=r->pending_len;auto id=r->pending_id;
        r->pending=r->next_packet;r->pending_len=r->next_len;r->pending_id=r->next_id;
        r->next_packet=nullptr;r->next_len=0;r->next_id=0;
        LeaveCriticalSection(&r->lock);
        const bool fallback=r->gpu_decode&&(InterlockedCompareExchange(&r->gpu_fallback,0,0)||
            sharescreen::stalled_decode(r->gpu_packets_without_output,r->gpu_wait_started,GetTickCount64()));
        if(!packet&&fallback){packet=last_gpu_packet.release();length=last_gpu_length;id=last_gpu_id;}
        if(!packet)continue;
        HRESULT hr=com;
        if(SUCCEEDED(hr)) {
            if(fallback)hr=replace_decoder(r);
            if(SUCCEEDED(hr))hr=decode(r,packet,length,id);
            // Every compressed frame is independent. Retry the same frame on
            // the software decoder if the driver rejects the D3D path.
            if(FAILED(hr)&&r->gpu_decode) {
                hr=replace_decoder(r);
                if(SUCCEEDED(hr))hr=decode(r,packet,length,id);
            }
        }
        if(SUCCEEDED(hr)&&r->gpu_decode){last_gpu_packet.reset(packet);last_gpu_length=length;last_gpu_id=id;}
        else {free(packet);last_gpu_packet.reset();}
        if(FAILED(hr)) {
            EnterCriticalSection(&r->lock);r->error=hr;LeaveCriticalSection(&r->lock);
            PostMessageW(r->window,WM_CLOSE,0,0);break;
        }
    }
    if(SUCCEEDED(com))CoUninitialize();release(r);return 0;
}
static DWORD WINAPI worker(void *data) {
    Receiver *r=(Receiver*)data;HRESULT com=CoInitializeEx(nullptr,COINIT_MULTITHREADED);
    if(r->fps==60)SetThreadPriority(GetCurrentThread(),THREAD_PRIORITY_ABOVE_NORMAL);
    HRESULT start=SUCCEEDED(com)?MFStartup(MF_VERSION,MFSTARTUP_FULL):com;
    HRESULT hr=start;
    if(SUCCEEDED(hr)) {
        // Allow an apples-to-apples GPU/CPU comparison on the same Windows PC.
        wchar_t software[2]{};
        const bool force_software=GetEnvironmentVariableW(L"SHARESCREEN_SOFTWARE_VIDEO",software,2)==1&&software[0]==L'1';
        auto gpu=std::unique_ptr<GpuPresenter>(force_software?nullptr:new(std::nothrow) GpuPresenter);
        if(gpu)gpu->full_range=r->full_range;
        if(gpu&&SUCCEEDED(gpu->initialize(r->sw,r->sh,r->fps))) {
            hr=initialize(r,gpu->device_manager());
            if(SUCCEEDED(hr))r->gpu=gpu.release();
        }
        if(!r->gpu)hr=switch_to_software(r);
    }
    if(SUCCEEDED(hr)) {
        WNDCLASSW cls={};cls.lpfnWndProc=wndproc;cls.hInstance=GetModuleHandleW(nullptr);cls.lpszClassName=L"ShareScreenReceiver";
        if(!RegisterClassW(&cls)&&GetLastError()!=ERROR_CLASS_ALREADY_EXISTS)hr=HRESULT_FROM_WIN32(GetLastError());
        if(SUCCEEDED(hr)) {
            r->window=CreateWindowExW(WS_EX_TOPMOST|WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW,cls.lpszClassName,L"ShareScreen Mac desktop",WS_POPUP,
                r->target.left,r->target.top,r->target.right-r->target.left,r->target.bottom-r->target.top,nullptr,nullptr,cls.hInstance,r);
            if(!r->window)hr=HRESULT_FROM_WIN32(GetLastError());
            else if(!RegisterHotKey(r->window,1,MOD_CONTROL|MOD_ALT|MOD_NOREPEAT,VK_ESCAPE))hr=HRESULT_FROM_WIN32(GetLastError());
            else if(!SetTimer(r->window,1,10,nullptr))hr=HRESULT_FROM_WIN32(GetLastError());
            else {
                // The decode thread holds its own reference until it returns.
                InterlockedIncrement(&r->refs);
                r->decoder_thread=CreateThread(nullptr,0,decode_worker,r,0,nullptr);
                if(!r->decoder_thread){hr=HRESULT_FROM_WIN32(GetLastError());InterlockedDecrement(&r->refs);}
            }
        }
    }
    EnterCriticalSection(&r->lock);r->error=hr;LeaveCriticalSection(&r->lock);SetEvent(r->ready);
    if(SUCCEEDED(hr)) {
        // The pointer lives on the Mac while the extended desktop is used, so Windows sees no
        // input. Keep the display on (and the PC awake) for as long as this window shows the
        // Mac desktop; the request belongs to this thread and is cleared below.
        SetThreadExecutionState(ES_CONTINUOUS|ES_DISPLAY_REQUIRED|ES_SYSTEM_REQUIRED);
        MSG msg;while(GetMessageW(&msg,nullptr,0,0)>0){TranslateMessage(&msg);DispatchMessageW(&msg);}
        SetThreadExecutionState(ES_CONTINUOUS);
    }
    if(r->window&&IsWindow(r->window))DestroyWindow(r->window);
    discard_canvas(r);discard_patch(r);
    if(r->sample){r->sample->Release();r->sample=nullptr;}
    delete r->gpu;r->gpu=nullptr;
    InterlockedExchange(&r->closed,1);
    // The window is gone. Let the decode thread finish its current frame before
    // the decoder is released. If it does not return in time, leave the decoder
    // and Media Foundation alive rather than free them under a running decode.
    bool joined=true;
    if(r->decoder_thread) {
        SetEvent(r->packet);
        joined=WaitForSingleObject(r->decoder_thread,800)==WAIT_OBJECT_0;CloseHandle(r->decoder_thread);r->decoder_thread=nullptr;
    }
    if(joined&&r->ready_sample){r->ready_sample->Release();r->ready_sample=nullptr;}
    if(joined&&r->decoder)r->decoder->Release();
    if(joined&&SUCCEEDED(start))MFShutdown();if(SUCCEEDED(com))CoUninitialize();SetEvent(r->done);release(r);return 0;
}
extern "C" void *ss_receiver_open(int x,int y,int width,int height,UINT sw,UINT sh,UINT fps,int hevc,int full_range,int chroma444,char *error,size_t capacity) {
    if(!sharescreen::receivable_size(sw,sh)||(fps!=30&&fps!=60)){snprintf(error,capacity,"Unsupported stream size");return nullptr;}
    if(!sharescreen::backing_store_fits(width,height)||x>INT_MAX-width||y>INT_MAX-height){snprintf(error,capacity,"Invalid receiver target geometry or backing-store size");return nullptr;}
    Receiver *r=(Receiver*)calloc(1,sizeof(Receiver));if(!r)return nullptr;
    r->sw=sw;r->sh=sh;r->fps=fps;r->frameDuration=10000000/fps;r->hevc=hevc!=0;r->full_range=full_range!=0;r->chroma444=hevc!=0&&chroma444!=0;
    r->perf_start=GetTickCount64();r->client_width=width;r->client_height=height;
    r->refs=2;r->ready=CreateEventW(nullptr,TRUE,FALSE,nullptr);r->done=CreateEventW(nullptr,TRUE,FALSE,nullptr);
    r->packet=CreateEventW(nullptr,FALSE,FALSE,nullptr);
    InitializeCriticalSection(&r->lock);r->target={x,y,x+width,y+height};
    // Until the sender delivers its own picture, show a plain arrow. Hidden until a position arrives.
    sharescreen::default_arrow(r->cursor_pixels);r->cursor_width=sharescreen::kArrowWidth;r->cursor_height=sharescreen::kArrowHeight;
    if(!r->ready||!r->done||!r->packet){r->refs=1;release(r);return nullptr;}
    HANDLE thread=CreateThread(nullptr,0,worker,r,0,nullptr);
    if(!thread){r->refs=1;release(r);return nullptr;}CloseHandle(thread);
    if(WaitForSingleObject(r->ready,3000)!=WAIT_OBJECT_0||FAILED(r->error)) {
        snprintf(error,capacity,"Windows video decoder unavailable; try H.264 1080p30: 0x%08lx",(unsigned long)r->error);
        InterlockedExchange(&r->stopping,1);if(r->window)PostMessageW(r->window,WM_CLOSE,0,0);release(r);return nullptr;
    }return r;
}
extern "C" int ss_receiver_writable(void *handle) {
    Receiver *r=(Receiver*)handle;
    if(!r)return 0;
    EnterCriticalSection(&r->lock);
    const bool available=!r->pending||(r->fps==60&&!r->next_packet);
    LeaveCriticalSection(&r->lock);
    return available?1:0;
}
extern "C" int ss_receiver_submit(void *handle,const uint8_t *data,size_t length,uint64_t id) {
    Receiver *r=(Receiver*)handle;if(!r||length==0||length>6*1024*1024||!id)return 0;
    if(InterlockedCompareExchange(&r->closed,0,0)||InterlockedCompareExchange(&r->stopping,0,0))return 0;
    uint8_t *copy=(uint8_t*)malloc(length);if(!copy)return 0;memcpy(copy,data,length);
    EnterCriticalSection(&r->lock);
    r->received++;
    if(r->pending&&r->fps==60){
        if(r->next_packet)r->overwritten++;
        free(r->next_packet);r->next_packet=copy;r->next_len=length;r->next_id=id;
    }else{
        if(r->pending)r->overwritten++;
        free(r->pending);r->pending=copy;r->pending_len=length;r->pending_id=id;
    }
    LeaveCriticalSection(&r->lock);
    SetEvent(r->packet);return 1;
}
extern "C" int ss_receiver_presented(void *handle,uint64_t *id) {
    Receiver *r=(Receiver*)handle;if(!r||!id)return 0;
    if(InterlockedCompareExchange(&r->closed,0,0)||InterlockedCompareExchange(&r->stopping,0,0))return 0;
    EnterCriticalSection(&r->lock);*id=r->painted_id;bool valid=SUCCEEDED(r->error);LeaveCriticalSection(&r->lock);return valid?1:0;
}
// Cursor updates only store state and post one coalesced message. They never
// wait for the UI thread, so a busy renderer cannot delay the control channel.
static void notify_cursor(Receiver *r) {
    if(InterlockedCompareExchange(&r->cursor_posted,1,0)==0) {
        if(!r->window||!PostMessageW(r->window,WM_SS_CURSOR,0,0))InterlockedExchange(&r->cursor_posted,0);
    }
}
extern "C" int ss_receiver_cursor(void *handle,int x,int y,int visible) {
    Receiver *r=(Receiver*)handle;if(!r)return 0;
    if(InterlockedCompareExchange(&r->closed,0,0)||InterlockedCompareExchange(&r->stopping,0,0))return 0;
    EnterCriticalSection(&r->lock);r->cursor_x=x;r->cursor_y=y;r->cursor_visible=visible!=0;
    r->cursor_received++;if(!r->cursor_pending_since)r->cursor_pending_since=perf_us();LeaveCriticalSection(&r->lock);
    notify_cursor(r);return 1;
}
extern "C" int ss_receiver_cursor_image(void *handle,const uint8_t *bgra,size_t length,int width,int height,int hot_x,int hot_y) {
    Receiver *r=(Receiver*)handle;if(!r||!bgra||!sharescreen::valid_cursor_image(width,height,hot_x,hot_y,length))return 0;
    if(InterlockedCompareExchange(&r->closed,0,0)||InterlockedCompareExchange(&r->stopping,0,0))return 0;
    EnterCriticalSection(&r->lock);
    memcpy(r->cursor_pixels,bgra,length);r->cursor_width=width;r->cursor_height=height;r->cursor_hot_x=hot_x;r->cursor_hot_y=hot_y;
    r->cursor_revision++;
    LeaveCriticalSection(&r->lock);
    notify_cursor(r);return 1;
}
// 1 once after the decoder was replaced mid-stream: the sender should send a key frame.
extern "C" int ss_receiver_take_refresh(void *handle) {
    Receiver *r=(Receiver*)handle;if(!r||InterlockedCompareExchange(&r->closed,0,0))return 0;
    return InterlockedExchange(&r->refresh_wanted,0)?1:0;
}
// Lock only numeric counters. Never wait on decode, GDI or the UI thread.
extern "C" int ss_receiver_stats(void *handle,uint32_t *out) {
    Receiver *r=(Receiver*)handle;if(!r||!out||InterlockedCompareExchange(&r->closed,0,0))return 0;
    EnterCriticalSection(&r->lock);
    const uint64_t now=GetTickCount64(),elapsed=now-r->perf_start;
    if(elapsed>=1000) {
        auto bounded=[](uint64_t value){return (uint32_t)std::min<uint64_t>(value,UINT32_MAX);};
        r->metrics[0]=bounded(r->received*1000000/elapsed);r->metrics[1]=bounded(r->painted*1000000/elapsed);
        r->metrics[2]=bounded(r->converted?r->decode_time/r->converted:0);
        r->metrics[3]=bounded(r->converted?r->convert_time/r->converted:0);
        r->metrics[4]=bounded(r->painted?r->paint_time/r->painted:0);
        r->metrics[5]=(uint32_t)r->client_width;r->metrics[6]=(uint32_t)r->client_height;
        r->metrics[7]=bounded(r->overwritten*1000000/elapsed);
        r->metrics[8]=bounded(r->cursor_received*1000000/elapsed);r->metrics[9]=bounded(r->cursor_painted*1000000/elapsed);
        r->metrics[10]=bounded(r->cursor_painted?r->cursor_wait_total/r->cursor_painted:0);r->metrics[11]=bounded(r->cursor_wait_max);
        r->cursor_received=r->cursor_painted=r->cursor_wait_total=r->cursor_wait_max=0;
        r->perf_start=now;r->received=r->painted=r->converted=r->overwritten=0;
        r->decode_time=r->convert_time=r->paint_time=0;r->metrics_ready=true;
    }
    r->metrics[12]=r->presentation_backend;
    const bool ready=r->metrics_ready;if(ready)memcpy(out,r->metrics,sizeof(r->metrics));
    LeaveCriticalSection(&r->lock);return ready?1:0;
}
extern "C" int ss_receiver_close(void *handle) {
    Receiver *r=(Receiver*)handle;if(!r)return 1;
    InterlockedExchange(&r->stopping,1);if(r->window)PostMessageW(r->window,WM_CLOSE,0,0);
    bool done=WaitForSingleObject(r->done,1000)==WAIT_OBJECT_0;release(r);return done?1:0;
}

// Read-only topology metadata. Never infer external/internal from monitor enumeration order.
extern "C" int ss_monitor_metadata(const wchar_t *gdi,wchar_t *label,size_t capacity,int *internal,int *connector,char *stable,size_t stable_capacity) {
    if(!gdi||!label||capacity<2||!internal||!connector||!stable||stable_capacity<40)return 0;
    label[0]=0;*internal=-1;*connector=-1;stable[0]=0;
    for(int retry=0;retry<3;retry++) {
        UINT32 paths=0,modes=0;LONG result=GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS,&paths,&modes);
        if(result!=ERROR_SUCCESS||!paths||paths>64||modes>128)return 0;
        auto path=(DISPLAYCONFIG_PATH_INFO*)calloc(paths,sizeof(DISPLAYCONFIG_PATH_INFO));
        auto mode=(DISPLAYCONFIG_MODE_INFO*)calloc(modes?modes:1,sizeof(DISPLAYCONFIG_MODE_INFO));
        if(!path||!mode){free(path);free(mode);return 0;}
        result=QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS,&paths,path,&modes,mode,nullptr);
        if(result==ERROR_INSUFFICIENT_BUFFER){free(path);free(mode);continue;}
        if(result!=ERROR_SUCCESS){free(path);free(mode);return 0;}
        bool found=false;
        for(UINT32 i=0;i<paths;i++) {
            DISPLAYCONFIG_SOURCE_DEVICE_NAME source={};source.header.type=DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            source.header.size=sizeof(source);source.header.adapterId=path[i].sourceInfo.adapterId;source.header.id=path[i].sourceInfo.id;
            if(DisplayConfigGetDeviceInfo(&source.header)!=ERROR_SUCCESS||wcscmp(source.viewGdiDeviceName,gdi)!=0)continue;
            DISPLAYCONFIG_TARGET_DEVICE_NAME target={};target.header.type=DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            target.header.size=sizeof(target);target.header.adapterId=path[i].targetInfo.adapterId;target.header.id=path[i].targetInfo.id;
            if(DisplayConfigGetDeviceInfo(&target.header)==ERROR_SUCCESS&&target.monitorFriendlyDeviceName[0]) {
                size_t length=0;while(length<64&&target.monitorFriendlyDeviceName[length])length++;
                if(length>=capacity)length=capacity-1;
                memcpy(label,target.monitorFriendlyDeviceName,length*sizeof(wchar_t));label[length]=0;
            }
            if(target.monitorDevicePath[0]) {
                std::wstring device(target.monitorDevicePath);
                std::wstring instance;
                if(device.rfind(L"\\\\?\\",0)==0) {
                    auto a=device.find(L'#',4),b=a==std::wstring::npos?a:device.find(L'#',a+1),c=b==std::wstring::npos?b:device.find(L'#',b+1);
                    if(a!=std::wstring::npos&&b!=std::wstring::npos&&c!=std::wstring::npos) {
                        instance=device.substr(4,c-4);std::replace(instance.begin(),instance.end(),L'#',L'\\');
                    }
                }
                HKEY key=nullptr;BYTE edid[512]={};DWORD size=sizeof(edid),type=0;bool serial_found=false;
                if(!instance.empty()&&RegOpenKeyExW(HKEY_LOCAL_MACHINE,(L"SYSTEM\\CurrentControlSet\\Enum\\"+instance+L"\\Device Parameters").c_str(),0,KEY_READ,&key)==ERROR_SUCCESS) {
                    if(RegQueryValueExW(key,L"EDID",nullptr,&type,edid,&size)==ERROR_SUCCESS&&type==REG_BINARY&&size>=128) {
                        unsigned checksum=0;for(int n=0;n<128;n++)checksum+=edid[n];
                        const BYTE header[]={0,255,255,255,255,255,255,0};
                        DWORD serial=(DWORD)edid[12]|((DWORD)edid[13]<<8)|((DWORD)edid[14]<<16)|((DWORD)edid[15]<<24);
                        if(memcmp(edid,header,8)==0&&(checksum&255)==0&&serial&&serial!=0xffffffff) {
                            snprintf(stable,stable_capacity,"edid-%04x-%04x-%08lx",(edid[8]<<8)|edid[9],edid[10]|(edid[11]<<8),(unsigned long)serial);serial_found=true;
                        }
                    }RegCloseKey(key);
                }
                if(!serial_found) {unsigned long long hash=14695981039346656037ull;for(wchar_t ch:device){hash^=(unsigned short)towlower(ch);hash*=1099511628211ull;}snprintf(stable,stable_capacity,"path-%016llx",hash);}
            }
            auto technology=path[i].targetInfo.outputTechnology;*connector=(int)technology;
            if(technology!=DISPLAYCONFIG_OUTPUT_TECHNOLOGY_OTHER) {
                *internal=(technology==DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL||technology==DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS||technology==DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED||technology==DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED)?1:0;
            }
            found=true;break;
        }
        free(path);free(mode);return found?1:0;
    }return 0;
}
