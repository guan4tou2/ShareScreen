#pragma once
#include <mfapi.h>
#include <mfidl.h>
#include <mftransform.h>
#include <mferror.h>
#include <wmcodecdsp.h>
#include <codecapi.h>
#include <wrl/client.h>
#include <new>
#include <algorithm>
#include <cstring>

// One encoder per share on the capture thread. Never retain a desktop between sessions.
// A hardware H.264 encoder (NVENC, AMF, Quick Sync through Media Foundation) is tried first;
// the Microsoft software encoder is the fallback, and also takes over if hardware fails mid-share.
class DesktopAVC {
    template<class T> using Ptr=Microsoft::WRL::ComPtr<T>;
    Ptr<IMFTransform> encoder;
    Ptr<ICodecAPI> controls;
    Ptr<IMFMediaEventGenerator> events;  // set only for an asynchronous (hardware) encoder
    bool com=false,mf=false,hardware=false;
    UINT pendingInput=0;
    LONGLONG index=0;
    UINT32 bitrate=BASE_BITRATE;
    UINT fps=30;  // 30, or 60 for a Mac that declared 1080p60 (0.15)
    BYTE* scratch=nullptr;  // NV12 converted from a GDI capture
public:
    static constexpr UINT W=1920,H=1080,bytes=W*H*3/2;
    static constexpr UINT32 BASE_BITRATE=10000000;
    // The ceiling the rate control works under: more for twice the frames.
    UINT32 base_bitrate() const {return fps==60?14000000:BASE_BITRATE;}
    UINT frame_rate() const {return fps;}
    // Two seconds: the Mac viewer cannot ask for a key frame, so this bounds a broken picture.
    UINT32 gop() const {return fps*2;}
private:
    bool configure(IMFMediaType *type,GUID format) const {
        return SUCCEEDED(type->SetGUID(MF_MT_MAJOR_TYPE,MFMediaType_Video)) &&
            SUCCEEDED(type->SetGUID(MF_MT_SUBTYPE,format)) &&
            SUCCEEDED(type->SetUINT64(MF_MT_FRAME_SIZE,(UINT64(W)<<32)|H)) &&
            SUCCEEDED(type->SetUINT64(MF_MT_FRAME_RATE,(UINT64(fps)<<32)|1)) &&
            SUCCEEDED(type->SetUINT64(MF_MT_PIXEL_ASPECT_RATIO,(UINT64(1)<<32)|1)) &&
            SUCCEEDED(type->SetUINT32(MF_MT_INTERLACE_MODE,MFVideoInterlace_Progressive));
    }
    void set(const GUID& key,UINT32 value){
        if(!controls)return;
        VARIANT v={};v.vt=VT_UI4;v.ulVal=value;controls->SetValue(&key,&v);
    }
    void reset(){
        if(encoder){encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING,0);}
        events.Reset();controls.Reset();encoder.Reset();pendingInput=0;hardware=false;
    }
    bool activate_hardware(){
        MFT_REGISTER_TYPE_INFO in{MFMediaType_Video,MFVideoFormat_NV12},out{MFMediaType_Video,MFVideoFormat_H264};
        IMFActivate** found=nullptr;UINT32 count=0;
        if(FAILED(MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER,MFT_ENUM_FLAG_HARDWARE|MFT_ENUM_FLAG_SORTANDFILTER,&in,&out,&found,&count)))return false;
        bool ok=false;
        for(UINT32 i=0;i<count;i++){
            if(!ok&&SUCCEEDED(found[i]->ActivateObject(IID_PPV_ARGS(encoder.ReleaseAndGetAddressOf())))){
                Ptr<IMFAttributes> attributes;UINT32 async=0;
                ok=SUCCEEDED(encoder->GetAttributes(&attributes))&&
                    SUCCEEDED(attributes->GetUINT32(MF_TRANSFORM_ASYNC,&async))&&async&&
                    SUCCEEDED(attributes->SetUINT32(MF_TRANSFORM_ASYNC_UNLOCK,TRUE))&&
                    SUCCEEDED(encoder.As(&events));
                if(!ok){encoder.Reset();events.Reset();}
            }
            found[i]->Release();
        }
        CoTaskMemFree(found);
        return ok;
    }
    bool open(bool tryHardware){
        reset();
        hardware=tryHardware&&activate_hardware();
        if(!hardware&&FAILED(CoCreateInstance(CLSID_CMSH264EncoderMFT,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(encoder.ReleaseAndGetAddressOf()))))return false;
        if(FAILED(encoder->QueryInterface(IID_ICodecAPI,reinterpret_cast<void**>(controls.ReleaseAndGetAddressOf()))))return false;
        VARIANT on={};on.vt=VT_BOOL;on.boolVal=VARIANT_TRUE;
        if(FAILED(controls->SetValue(&CODECAPI_AVLowLatencyMode,&on))&&!hardware)return false;
        set(CODECAPI_AVEncMPVGOPSize,gop());
        set(CODECAPI_AVEncMPVDefaultBPictureCount,0);
        set(CODECAPI_AVEncCommonRateControlMode,eAVEncCommonRateControlMode_CBR);
        set(CODECAPI_AVEncCommonMeanBitRate,bitrate);
        Ptr<IMFMediaType> outType,inType;
        // Hardware encodes High profile (8x8 transforms keep small text sharper at the same rate);
        // the software encoder keeps Baseline as before.
        if(FAILED(MFCreateMediaType(&outType))||FAILED(MFCreateMediaType(&inType))||
           !configure(outType.Get(),MFVideoFormat_H264)||!configure(inType.Get(),MFVideoFormat_NV12)||
           FAILED(outType->SetUINT32(MF_MT_AVG_BITRATE,bitrate))||
           FAILED(outType->SetUINT32(MF_MT_MPEG2_PROFILE,hardware?eAVEncH264VProfile_High:eAVEncH264VProfile_Base))||
           FAILED(encoder->SetOutputType(0,outType.Get(),0))||
           FAILED(encoder->SetInputType(0,inType.Get(),0)))return false;
        return SUCCEEDED(encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,0))&&
            SUCCEEDED(encoder->ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM,0));
    }
    bool input_sample(const BYTE* nv12,Ptr<IMFSample>& sample){
        Ptr<IMFMediaBuffer> buf;BYTE* p=nullptr;
        if(FAILED(MFCreateSample(&sample))||FAILED(MFCreateMemoryBuffer(bytes,&buf))||
           FAILED(buf->Lock(&p,nullptr,nullptr)))return false;
        memcpy(p,nv12,bytes);
        return SUCCEEDED(buf->Unlock())&&SUCCEEDED(buf->SetCurrentLength(bytes))&&SUCCEEDED(sample->AddBuffer(buf.Get()))&&
            SUCCEEDED(sample->SetSampleTime(index*10000000LL/fps))&&SUCCEEDED(sample->SetSampleDuration(10000000LL/fps));
    }
    // Copies one finished access unit. -1 on failure.
    int take_output(BYTE* dst,UINT capacity){
        MFT_OUTPUT_STREAM_INFO info={};
        if(FAILED(encoder->GetOutputStreamInfo(0,&info)))return -1;
        Ptr<IMFSample> out;Ptr<IMFMediaBuffer> encoded;
        MFT_OUTPUT_DATA_BUFFER result={};
        if(!(info.dwFlags&(MFT_OUTPUT_STREAM_PROVIDES_SAMPLES|MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES))){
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
        Ptr<IMFMediaBuffer> flat;DWORD count=0;BYTE* p=nullptr;
        if(FAILED(out->ConvertToContiguousBuffer(&flat))||FAILED(flat->Lock(&p,nullptr,&count)))return -1;
        if(count<=capacity)memcpy(dst,p,count);
        flat->Unlock();
        return count>0&&count<=capacity?int(count):-1;
    }
    int frame_sync(const BYTE* nv12,BYTE* dst,UINT capacity){
        Ptr<IMFSample> in;
        if(!input_sample(nv12,in)||FAILED(encoder->ProcessInput(0,in.Get(),0)))return -1;
        index++;
        return take_output(dst,capacity);
    }
    // Hardware encoders announce when they take input and when output is ready. Feed this
    // frame when the encoder asks, then wait up to two frame times for its output.
    int frame_async(const BYTE* nv12,BYTE* dst,UINT capacity){
        bool fed=false;
        const ULONGLONG deadline=GetTickCount64()+2*1000/fps;
        while(GetTickCount64()<deadline){
            if(!fed&&pendingInput>0){
                Ptr<IMFSample> in;
                if(!input_sample(nv12,in)||FAILED(encoder->ProcessInput(0,in.Get(),0)))return -1;
                pendingInput--;index++;fed=true;
            }
            Ptr<IMFMediaEvent> event;
            HRESULT hr=events->GetEvent(MF_EVENT_FLAG_NO_WAIT,&event);
            if(hr==MF_E_NO_EVENTS_AVAILABLE){Sleep(1);continue;}
            if(FAILED(hr))return -1;
            MediaEventType type=MEUnknown;
            if(FAILED(event->GetType(&type)))return -1;
            if(type==METransformNeedInput)pendingInput++;
            else if(type==METransformHaveOutput){
                int n=take_output(dst,capacity);
                if(n!=-2)return n;
            }
        }
        return -2;
    }
public:
    ~DesktopAVC(){reset();delete[] scratch;if(mf)MFShutdown();if(com)CoUninitialize();}
    bool start(UINT rate=30){
        fps=rate==60?60:30;bitrate=base_bitrate();
        com=SUCCEEDED(CoInitializeEx(nullptr,COINIT_MULTITHREADED));
        if(!com)return false;
        mf=SUCCEEDED(MFStartup(MF_VERSION,MFSTARTUP_LITE));
        return mf&&(open(true)||open(false));
    }
    bool is_hardware() const {return hardware;}
    UINT32 current_bitrate() const {return bitrate;}
    // Changes the target bitrate of the running encoder, within 1/4 to 1x of the base.
    bool set_bitrate(UINT32 value){
        value=std::clamp<UINT32>(value,base_bitrate()/4,base_bitrate());
        if(!controls)return false;
        VARIANT v={};v.vt=VT_UI4;v.ulVal=value;
        if(FAILED(controls->SetValue(&CODECAPI_AVEncCommonMeanBitRate,&v)))return false;
        bitrate=value;return true;
    }
    // Encodes one 1920x1080 NV12 frame. Returns the access unit's size, -2 when the encoder
    // holds the frame for now, or -1 on failure. A failing hardware encoder is replaced by the
    // software one, which starts with a key frame.
    int frame_nv12(const BYTE* nv12,BYTE* dst,UINT capacity){
        int n=hardware?frame_async(nv12,dst,capacity):frame_sync(nv12,dst,capacity);
        if(n==-1&&hardware){
            if(!open(false))return -1;
            return frame_sync(nv12,dst,capacity);
        }
        return n;
    }
    // GDI fallback input: 24-bit BGR, converted to NV12 (BT.601 studio range) on the CPU.
    int frame(const BYTE* bgr,BYTE* dst,UINT capacity){
        if(!scratch)scratch=new(std::nothrow) BYTE[bytes];
        if(!scratch)return -1;
        BYTE *uv=scratch+W*H;
        for(UINT y=0;y<H;y+=2)for(UINT x=0;x<W;x+=2){
            int r=0,g=0,b=0;
            for(UINT row=0;row<2;row++)for(UINT col=0;col<2;col++){
                UINT i=(y+row)*W+x+col;
                auto p=bgr+i*3;
                b+=p[0];g+=p[1];r+=p[2];
                scratch[i]=BYTE(16+((66*p[2]+129*p[1]+25*p[0]+128)>>8));
            }
            *uv++=BYTE(128+((-38*r-74*g+112*b+512)>>10));
            *uv++=BYTE(128+((112*r-94*g-18*b+512)>>10));
        }
        return frame_nv12(scratch,dst,capacity);
    }
};
