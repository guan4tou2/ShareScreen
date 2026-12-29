#import "VirtualDisplayBridge.h"
#import "../../../../vendor/VirtualDisplayKit/CGVirtualDisplayPrivate.h"
#include <stdio.h>
static int ss_virtual_size(uint32_t width,uint32_t height) {
    if((width==1920&&height==1080)||(width==2560&&height==1440)||(width==3840&&height==2160)) return 1;
    return width>=480&&width<=4096&&height>=480&&height<=4096&&width%16==0&&height%8==0&&(uint64_t)width*height<=3840ull*2160ull;
}
void *ss_virtual_create(uint32_t width,uint32_t height,uint32_t fps,int hidpi,uint32_t *display_id,char *error,size_t capacity) {
    if(display_id) *display_id=0;
    if(!ss_virtual_size(width,height) || (fps!=30&&fps!=60) || !display_id) {snprintf(error,capacity,"Unsupported virtual display size");return NULL;}
    @try {
        Class descClass=NSClassFromString(@"CGVirtualDisplayDescriptor");
        Class displayClass=NSClassFromString(@"CGVirtualDisplay");
        Class modeClass=NSClassFromString(@"CGVirtualDisplayMode");
        Class settingsClass=NSClassFromString(@"CGVirtualDisplaySettings");
        if(!descClass || !displayClass || !modeClass || !settingsClass) {snprintf(error,capacity,"CGVirtualDisplay unavailable on this macOS");return NULL;}
        CGVirtualDisplayDescriptor *desc=[[descClass alloc] init];
        [desc setDispatchQueue:dispatch_get_main_queue()];
        desc.name=@"ShareScreen 延伸桌面";desc.maxPixelsWide=width;desc.maxPixelsHigh=height;
        // A 27-inch-wide panel with the picture's own shape.
        desc.sizeInMillimeters=CGSizeMake(597,597.0*height/width);desc.vendorID=0x5353;desc.productID=1;desc.serialNum=1;
        CGVirtualDisplay *display=[[displayClass alloc] initWithDescriptor:desc];
        CGVirtualDisplaySettings *settings=[[settingsClass alloc] init];
        // HiDPI modes are given in points; each point is 2x2 pixels of the same maxPixels size.
        settings.hiDPI=hidpi?1:0;
        settings.modes=@[[[modeClass alloc] initWithWidth:(hidpi?width/2:width) height:(hidpi?height/2:height) refreshRate:fps]];
        if(!display || ![display applySettings:settings] || display.displayID==0) {snprintf(error,capacity,"Virtual display creation/settings failed");return NULL;}
        *display_id=display.displayID;
        return (__bridge_retained void *)display;
    } @catch(NSException *exception) {snprintf(error,capacity,"Virtual display API incompatible: %s",exception.name.UTF8String);return NULL;}
}
void ss_virtual_destroy(void *handle) {if(handle) {id display=CFBridgingRelease(handle);display=nil;}}
