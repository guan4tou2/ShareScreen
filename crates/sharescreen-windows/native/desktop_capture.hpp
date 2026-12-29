#pragma once
// Captures one monitor with DXGI Desktop Duplication. The GPU's video processor scales the
// desktop into a 1920x1080 frame (black bars keep the aspect ratio) and converts it to NV12
// in one pass, so the CPU only copies the finished frame. GDI stays the fallback for what
// duplication cannot see (the secure desktop, a rotated monitor, a driver without it).
#include <d3d11.h>
#include <dxgi1_2.h>
#include <wrl/client.h>
#include <cstring>
#include <algorithm>
#include "aspect_fit.hpp"

class DesktopCapture {
    template<class T> using Ptr=Microsoft::WRL::ComPtr<T>;
public:
    static constexpr UINT W=1920,H=1080,NV12_BYTES=W*H*3/2;
    // `Frame` filled the buffer with a new picture; `Unchanged` means the desktop shows the same
    // picture as last time and the buffer holds it; `Unavailable` means use GDI.
    enum class Result { Frame, Unchanged, Unavailable };

    ~DesktopCapture(){release();}

    // `name` is the GDI device name (\\.\DISPLAY1). Width and height are the monitor's mode.
    Result frame(const wchar_t* name,int width,int height,BYTE* nv12){
        if(failed>=3)return Result::Unavailable;
        if(!duplication&&!open(name,width,height)){failed++;release();return Result::Unavailable;}
        DXGI_OUTDUPL_FRAME_INFO info{};
        Ptr<IDXGIResource> resource;
        // Wait briefly only for the first picture; later an unchanged desktop repeats the last one.
        HRESULT hr=duplication->AcquireNextFrame(have?0:50,&info,&resource);
        if(hr==DXGI_ERROR_WAIT_TIMEOUT)return have&&copy(nv12)==Result::Frame?Result::Unchanged:Result::Unavailable;
        if(FAILED(hr)){
            // Access lost: a mode change, the secure desktop or a full-screen app. Reopen next time.
            release();failed++;return Result::Unavailable;
        }
        // A frame with no present time carries only a pointer move: the picture is unchanged.
        const bool fresh=info.LastPresentTime.QuadPart!=0||!have;
        bool ok=fresh?convert(resource.Get()):true;
        duplication->ReleaseFrame();
        if(!ok){release();failed++;return Result::Unavailable;}
        failed=0;
        const Result copied=copy(nv12);
        return copied==Result::Frame&&!fresh?Result::Unchanged:copied;
    }
    bool active() const {return duplication!=nullptr;}

private:
    Ptr<ID3D11Device> device;
    Ptr<ID3D11DeviceContext> context;
    Ptr<ID3D11VideoDevice> video;
    Ptr<ID3D11VideoContext> videoContext;
    Ptr<ID3D11VideoProcessorEnumerator> enumerator;
    Ptr<ID3D11VideoProcessor> processor;
    Ptr<ID3D11Texture2D> target,staging;
    Ptr<ID3D11VideoProcessorOutputView> outputView;
    Ptr<IDXGIOutputDuplication> duplication;
    UINT sourceW=0,sourceH=0;
    bool have=false;
    int failed=0;

    void release(){
        duplication.Reset();outputView.Reset();staging.Reset();target.Reset();processor.Reset();
        enumerator.Reset();videoContext.Reset();video.Reset();context.Reset();device.Reset();
        have=false;
    }
    bool open(const wchar_t* name,int width,int height){
        Ptr<IDXGIFactory1> factory;
        if(FAILED(CreateDXGIFactory1(__uuidof(IDXGIFactory1),reinterpret_cast<void**>(factory.GetAddressOf()))))return false;
        Ptr<IDXGIAdapter1> adapter;Ptr<IDXGIOutput> output;
        for(UINT a=0;!output&&factory->EnumAdapters1(a,adapter.ReleaseAndGetAddressOf())!=DXGI_ERROR_NOT_FOUND;a++){
            Ptr<IDXGIOutput> candidate;
            for(UINT o=0;adapter->EnumOutputs(o,candidate.ReleaseAndGetAddressOf())!=DXGI_ERROR_NOT_FOUND;o++){
                DXGI_OUTPUT_DESC desc{};
                if(SUCCEEDED(candidate->GetDesc(&desc))&&desc.AttachedToDesktop&&wcscmp(desc.DeviceName,name)==0){
                    // A rotated monitor arrives unrotated; GDI handles it instead.
                    if(desc.Rotation!=DXGI_MODE_ROTATION_IDENTITY&&desc.Rotation!=DXGI_MODE_ROTATION_UNSPECIFIED)return false;
                    if(desc.DesktopCoordinates.right-desc.DesktopCoordinates.left!=width||
                       desc.DesktopCoordinates.bottom-desc.DesktopCoordinates.top!=height)return false;
                    output=candidate;break;
                }
            }
        }
        if(!output)return false;
        const D3D_FEATURE_LEVEL levels[]={D3D_FEATURE_LEVEL_11_0,D3D_FEATURE_LEVEL_10_1,D3D_FEATURE_LEVEL_10_0};
        if(FAILED(D3D11CreateDevice(adapter.Get(),D3D_DRIVER_TYPE_UNKNOWN,nullptr,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT|D3D11_CREATE_DEVICE_VIDEO_SUPPORT,levels,3,D3D11_SDK_VERSION,
            &device,nullptr,&context)))return false;
        Ptr<IDXGIOutput1> output1;
        if(FAILED(output.As(&output1))||FAILED(output1->DuplicateOutput(device.Get(),&duplication)))return false;
        DXGI_OUTDUPL_DESC dd{};duplication->GetDesc(&dd);
        sourceW=dd.ModeDesc.Width;sourceH=dd.ModeDesc.Height;
        if(sourceW!=UINT(width)||sourceH!=UINT(height))return false;
        if(FAILED(device.As(&video))||FAILED(context.As(&videoContext)))return false;
        D3D11_VIDEO_PROCESSOR_CONTENT_DESC content{};
        content.InputFrameFormat=D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE;
        content.InputWidth=sourceW;content.InputHeight=sourceH;content.OutputWidth=W;content.OutputHeight=H;
        content.InputFrameRate={30,1};content.OutputFrameRate={30,1};
        content.Usage=D3D11_VIDEO_USAGE_OPTIMAL_SPEED;
        if(FAILED(video->CreateVideoProcessorEnumerator(&content,&enumerator)))return false;
        UINT support=0;
        if(FAILED(enumerator->CheckVideoProcessorFormat(DXGI_FORMAT_NV12,&support))||
           !(support&D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT))return false;
        if(FAILED(video->CreateVideoProcessor(enumerator.Get(),0,&processor)))return false;
        D3D11_TEXTURE2D_DESC td{};
        td.Width=W;td.Height=H;td.MipLevels=1;td.ArraySize=1;td.Format=DXGI_FORMAT_NV12;td.SampleDesc.Count=1;
        td.Usage=D3D11_USAGE_DEFAULT;td.BindFlags=D3D11_BIND_RENDER_TARGET;
        if(FAILED(device->CreateTexture2D(&td,nullptr,&target)))return false;
        td.Usage=D3D11_USAGE_STAGING;td.BindFlags=0;td.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
        if(FAILED(device->CreateTexture2D(&td,nullptr,&staging)))return false;
        D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC ov{};ov.ViewDimension=D3D11_VPOV_DIMENSION_TEXTURE2D;
        if(FAILED(video->CreateVideoProcessorOutputView(target.Get(),enumerator.Get(),&ov,&outputView)))return false;
        // BT.601 studio range, as the software converter wrote and the Mac decoder assumes.
        D3D11_VIDEO_PROCESSOR_COLOR_SPACE in{},out{};
        in.RGB_Range=0;out.YCbCr_Matrix=0;out.Nominal_Range=D3D11_VIDEO_PROCESSOR_NOMINAL_RANGE_16_235;
        videoContext->VideoProcessorSetStreamColorSpace(processor.Get(),0,&in);
        videoContext->VideoProcessorSetOutputColorSpace(processor.Get(),&out);
        D3D11_VIDEO_COLOR black{};black.YCbCr={0.0625f,0.5f,0.5f,1.0f};
        videoContext->VideoProcessorSetOutputBackgroundColor(processor.Get(),TRUE,&black);
        const auto fit=sharescreen::aspect_fit(int(W),int(H),int(sourceW),int(sourceH));
        RECT dest{fit.x,fit.y,fit.x+fit.width,fit.y+fit.height};
        RECT source{0,0,LONG(sourceW),LONG(sourceH)};
        videoContext->VideoProcessorSetStreamSourceRect(processor.Get(),0,TRUE,&source);
        videoContext->VideoProcessorSetStreamDestRect(processor.Get(),0,TRUE,&dest);
        videoContext->VideoProcessorSetStreamFrameFormat(processor.Get(),0,D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
        return true;
    }
    bool convert(IDXGIResource* resource){
        Ptr<ID3D11Texture2D> desktop;
        if(FAILED(resource->QueryInterface(__uuidof(ID3D11Texture2D),reinterpret_cast<void**>(desktop.GetAddressOf()))))return false;
        D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC iv{};iv.ViewDimension=D3D11_VPIV_DIMENSION_TEXTURE2D;
        Ptr<ID3D11VideoProcessorInputView> inputView;
        if(FAILED(video->CreateVideoProcessorInputView(desktop.Get(),enumerator.Get(),&iv,&inputView)))return false;
        D3D11_VIDEO_PROCESSOR_STREAM stream{};stream.Enable=TRUE;stream.pInputSurface=inputView.Get();
        if(FAILED(videoContext->VideoProcessorBlt(processor.Get(),outputView.Get(),0,1,&stream)))return false;
        context->CopyResource(staging.Get(),target.Get());
        have=true;
        return true;
    }
    Result copy(BYTE* nv12){
        D3D11_MAPPED_SUBRESOURCE map{};
        if(FAILED(context->Map(staging.Get(),0,D3D11_MAP_READ,0,&map)))return Result::Unavailable;
        // NV12 staging: H luma rows, then H/2 interleaved chroma rows, each RowPitch apart.
        const BYTE* src=static_cast<const BYTE*>(map.pData);
        for(UINT y=0;y<H*3/2;y++)memcpy(nv12+y*W,src+size_t(y)*map.RowPitch,W);
        context->Unmap(staging.Get(),0);
        return Result::Frame;
    }
};
