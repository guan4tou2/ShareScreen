#define NOMINMAX
#include <windows.h>
#include <wincodec.h>
#include <algorithm>
#include <new>
#include "avc_encoder.hpp"
#include "desktop_capture.hpp"
#include "share_policy.hpp"

template<typename T> struct Com {
 T* p=nullptr;
 ~Com(){if(p)p->Release();}
 T* operator->(){return p;}
};
static int encode(BYTE* bits,BYTE* dst,UINT capacity){
 Com<IWICImagingFactory> factory;
 Com<IWICStream> stream;
 Com<IWICBitmapEncoder> encoder;
 Com<IWICBitmapFrameEncode> frame;
 WICPixelFormatGUID format=GUID_WICPixelFormat24bppBGR;
 ULARGE_INTEGER len{};
 if(FAILED(CoCreateInstance(CLSID_WICImagingFactory,nullptr,CLSCTX_INPROC_SERVER,IID_PPV_ARGS(&factory.p)))||
 FAILED(factory->CreateStream(&stream.p))||FAILED(stream->InitializeFromMemory(dst,capacity))||
 FAILED(factory->CreateEncoder(GUID_ContainerFormatJpeg,nullptr,&encoder.p))||
 FAILED(encoder->Initialize(stream.p,WICBitmapEncoderNoCache))||
 FAILED(encoder->CreateNewFrame(&frame.p,nullptr))||FAILED(frame->Initialize(nullptr))||
 FAILED(frame->SetSize(1920,1080))||FAILED(frame->SetPixelFormat(&format))||
 format!=GUID_WICPixelFormat24bppBGR||FAILED(frame->WritePixels(1080,5760,5760*1080,bits))||
 FAILED(frame->Commit())||FAILED(encoder->Commit())||FAILED(stream->Seek({},STREAM_SEEK_CUR,&len))||
 len.QuadPart>capacity)return 0;
 return int(len.QuadPart);
}

// One capture-and-encode lifetime per share: the H.264 encoder plus its DXGI capture.
struct Share {
 DesktopAVC avc;
 DesktopCapture dxgi;
 BYTE* nv12=nullptr;
 // Frames by source since the share started, for diagnostics.
 unsigned long long dxgi_frames=0,gdi_frames=0;
 // Captures in a row that found the same desktop picture (0.15: those are not encoded).
 unsigned unchanged=0;
 ~Share(){delete[] nv12;}
};

static int capture_gdi(void* encoder,const wchar_t* name,int width,int height,BYTE* dst,UINT capacity){
 HDC src=CreateDCW(L"DISPLAY",name,nullptr,nullptr);
 HDC mem=src?CreateCompatibleDC(src):nullptr;
 BITMAPINFO bi{};bi.bmiHeader={sizeof(BITMAPINFOHEADER),1920,-1080,1,24,BI_RGB,0,0,0,0,0};
 void* bits=nullptr;int result=0;
 HBITMAP bmp=mem?CreateDIBSection(mem,&bi,DIB_RGB_COLORS,&bits,nullptr,0):nullptr;
 if(bmp&&GetDeviceCaps(src,HORZRES)==width&&GetDeviceCaps(src,VERTRES)==height){
 auto old=SelectObject(mem,bmp);
 double scale=std::min(1920./width,1080./height);
 int w=int(width*scale),h=int(height*scale);
 SetStretchBltMode(mem,HALFTONE);SetBrushOrgEx(mem,0,0,nullptr);
 if(old&&PatBlt(mem,0,0,1920,1080,BLACKNESS)&&StretchBlt(mem,(1920-w)/2,(1080-h)/2,w,h,src,0,0,width,height,SRCCOPY)&&GdiFlush())
 result=encoder?static_cast<Share*>(encoder)->avc.frame(static_cast<BYTE*>(bits),dst,capacity):encode(static_cast<BYTE*>(bits),dst,capacity);
 if(old)SelectObject(mem,old);
 }
 if(bmp)DeleteObject(bmp);
 if(mem)DeleteDC(mem);
 if(src)DeleteDC(src);
 return result;
}

// Encoded bytes, -2 while the encoder buffers, -3 when the desktop did not change (nothing to
// send this time), 0 or -1 on failure.
extern "C" int ss_capture(void* encoder,const wchar_t* name,int width,int height,BYTE* dst,UINT capacity){
 if(FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED)))return 0;
 int result=0;
 auto share=static_cast<Share*>(encoder);
 if(share&&!share->nv12)share->nv12=new(std::nothrow) BYTE[DesktopCapture::NV12_BYTES];
 const auto captured=share&&share->nv12?share->dxgi.frame(name,width,height,share->nv12):DesktopCapture::Result::Unavailable;
 if(captured!=DesktopCapture::Result::Unavailable){
  share->unchanged=captured==DesktopCapture::Result::Unchanged?share->unchanged+1:0;
  if(share->unchanged&&!sharescreen::encode_unchanged(share->unchanged,share->avc.frame_rate())){CoUninitialize();return -3;}
  share->dxgi_frames++;
  result=share->avc.frame_nv12(share->nv12,dst,capacity);
 }else{
  if(share)share->unchanged=0;
  if(share)share->gdi_frames++;
  result=capture_gdi(encoder,name,width,height,dst,capacity);
 }
 CoUninitialize();return result;
}

// `fps` is 30, or 60 for a viewer that declared 1080p60.
extern "C" void* ss_avc_open(unsigned fps){
 auto share=new(std::nothrow) Share;
 if(share&&share->avc.start(fps))return share;
 delete share;return nullptr;
}
extern "C" void ss_avc_close(void* handle){delete static_cast<Share*>(handle);}
// Sets the encoder's target bitrate (clamped to 1/4..1x of the base); returns the value in use.
extern "C" unsigned ss_avc_bitrate(void* handle,unsigned bits_per_second){
 auto share=static_cast<Share*>(handle);
 if(!share)return 0;
 share->avc.set_bitrate(bits_per_second);
 return share->avc.current_bitrate();
}
// Writes what the share is using: hardware or software encoder, frames by capture source.
extern "C" void ss_avc_report(void* handle,int* hardware,unsigned long long* dxgi_frames,unsigned long long* gdi_frames){
 auto share=static_cast<Share*>(handle);
 if(!share)return;
 *hardware=share->avc.is_hardware()?1:0;
 *dxgi_frames=share->dxgi_frames;*gdi_frames=share->gdi_frames;
}
