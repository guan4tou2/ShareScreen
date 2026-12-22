#define NOMINMAX
#include <windows.h>
#include <wincodec.h>
#include <algorithm>
#include "avc_encoder.hpp"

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
extern "C" int ss_capture(void* encoder,const wchar_t* name,int width,int height,BYTE* dst,UINT capacity){
 if(FAILED(CoInitializeEx(nullptr,COINIT_MULTITHREADED)))return 0;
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
 result=encoder?static_cast<DesktopAVC*>(encoder)->frame(static_cast<BYTE*>(bits),dst,capacity):encode(static_cast<BYTE*>(bits),dst,capacity);
 if(old)SelectObject(mem,old);
 }
 if(bmp)DeleteObject(bmp);
 if(mem)DeleteDC(mem);
 if(src)DeleteDC(src);
 CoUninitialize();return result;
}
