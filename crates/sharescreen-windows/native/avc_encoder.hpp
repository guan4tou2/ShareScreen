#pragma once
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <wmcodecdsp.h>
#include <codecapi.h>
#include <wrl/client.h>
#include <new>

// One encoder per share on the capture thread. Never retain a desktop between sessions.
class DesktopAVC {
    template<class T> using Ptr=Microsoft::WRL::ComPtr<T>;
    Ptr<IMFTransform> encoder;
    bool com=false,mf=false;
    LONGLONG index=0;
    static constexpr UINT W=1920,H=1080,bytes=W*H*3/2;
    static bool configure(IMFMediaType *type,GUID format){
        return SUCCEEDED(type->SetGUID(MF_MT_MAJOR_TYPE,MFMediaType_Video)) &&
            SUCCEEDED(type->SetGUID(MF_MT_SUBTYPE,format)) &&
            SUCCEEDED(type->SetUINT64(MF_MT_FRAME_SIZE,(UINT64(W)<<32)|H)) &&
            SUCCEEDED(type->SetUINT64(MF_MT_FRAME_RATE,(UINT64(30)<<32)|1)) &&
            SUCCEEDED(type->SetUINT64(MF_MT_PIXEL_ASPECT_RATIO,(UINT64(1)<<32)|1)) &&
            SUCCEEDED(type->SetUINT32(MF_MT_INTERLACE_MODE,MFVideoInterlace_Progressive));
    }
    static void nv12(const BYTE *src,BYTE *dst){
        BYTE *uv=dst+W*H;
        for(UINT y=0;y<H;y+=2)for(UINT x=0;x<W;x+=2){
            int r=0,g=0,b=0;
            for(UINT row=0;row<2;row++)for(UINT col=0;col<2;col++){
                UINT i=(y+row)*W+x+col;
                auto p=src+i*3;
                b+=p[0];g+=p[1];r+=p[2];
                dst[i]=16+((66*p[2]+129*p[1]+25*p[0]+128)>>8);
            }
            *uv++=BYTE(128+((-38*r-74*g+112*b+512)>>10));
            *uv++=BYTE(128+((112*r-94*g-18*b+512)>>10));
        }
    }
public:
    ~DesktopAVC(){encoder.Reset();if(mf)MFShutdown();if(com)CoUninitialize();}
    bool start(){
        com=SUCCEEDED(CoInitializeEx(nullptr,COINIT_MULTITHREADED));
        if(!com)return false;
        mf=SUCCEEDED(MFStartup(MF_VERSION,MFSTARTUP_LITE));
        if(!mf||FAILED(CoCreateInstance(CLSID_CMSH264EncoderMFT,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(encoder.GetAddressOf()))))return false;
        Ptr<ICodecAPI> controls;
        if(FAILED(encoder->QueryInterface(IID_ICodecAPI,reinterpret_cast<void**>(controls.GetAddressOf()))))return false;
        VARIANT setting={};setting.vt=VT_BOOL;setting.boolVal=VARIANT_TRUE;
        if(FAILED(controls->SetValue(&CODECAPI_AVLowLatencyMode,&setting)))return false;
        setting.vt=VT_UI4;setting.ulVal=30;
        controls->SetValue(&CODECAPI_AVEncMPVGOPSize,&setting);
        Ptr<IMFMediaType> out,in;
        if(FAILED(MFCreateMediaType(&out))||FAILED(MFCreateMediaType(&in))||
           !configure(out.Get(),MFVideoFormat_H264)||!configure(in.Get(),MFVideoFormat_NV12)||
           FAILED(out->SetUINT32(MF_MT_AVG_BITRATE,9000000))||
           FAILED(out->SetUINT32(MF_MT_MPEG2_PROFILE,66))||
           FAILED(encoder->SetOutputType(0,out.Get(),0))||
           FAILED(encoder->SetInputType(0,in.Get(),0)))return false;
        return SUCCEEDED(encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,0))&&
            SUCCEEDED(encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM,0));
    }
    int frame(const BYTE* bits,BYTE* dst,UINT capacity){
        Ptr<IMFSample> in,out;
        Ptr<IMFMediaBuffer> buf,encoded;
        BYTE *p=nullptr;
        if(FAILED(MFCreateSample(&in))||FAILED(MFCreateMemoryBuffer(bytes,&buf))||
           FAILED(buf->Lock(&p,nullptr,nullptr)))return -1;
        nv12(bits,p);
        if(FAILED(buf->Unlock())||FAILED(buf->SetCurrentLength(bytes))||FAILED(in->AddBuffer(buf.Get()))||
           FAILED(in->SetSampleTime(index++*333333))||FAILED(in->SetSampleDuration(333333))||
           FAILED(encoder->ProcessInput(0,in.Get(),0)))return -1;
        MFT_OUTPUT_STREAM_INFO info={};
        if(FAILED(encoder->GetOutputStreamInfo(0,&info))||info.cbSize>capacity)return -1;
        MFT_OUTPUT_DATA_BUFFER result={};
        if(!(info.dwFlags&MFT_OUTPUT_STREAM_PROVIDES_SAMPLES)){
            if(FAILED(MFCreateSample(&out))||FAILED(MFCreateAlignedMemoryBuffer(std::max<DWORD>(info.cbSize,bytes),info.cbAlignment,&encoded))||
               FAILED(out->AddBuffer(encoded.Get())))return -1;
            result.pSample=out.Get();
        }
        DWORD status=0;
        HRESULT hr=encoder->ProcessOutput(0,1,&result,&status);
        if(result.pEvents)result.pEvents->Release();
        if(!out&&result.pSample)out.Attach(result.pSample);
        if(hr==MF_E_TRANSFORM_NEED_MORE_INPUT)return -2;
        if(FAILED(hr)||!out)return -1;
        Ptr<IMFMediaBuffer> flat;DWORD count=0;
        if(FAILED(out->ConvertToContiguousBuffer(&flat))||FAILED(flat->Lock(&p,nullptr,&count)))return -1;
        if(count<=capacity)memcpy(dst,p,count);
        flat->Unlock();
        return count>0&&count<=capacity?int(count):-1;
    }
};
extern "C" void* ss_avc_open(){
    auto enc=new(std::nothrow) DesktopAVC;
    if(enc&&enc->start())return enc;
    delete enc;return nullptr;
}
extern "C" void ss_avc_close(void* handle){delete static_cast<DesktopAVC*>(handle);}
