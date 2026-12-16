#import "VirtualDisplayBridge.h"
#import "../../../../vendor/VirtualDisplayKit/CGVirtualDisplayPrivate.h"
#include <stdio.h>
void *ss_virtual_create(uint32_t width,uint32_t height,uint32_t fps,uint32_t *display_id,char *error,size_t capacity) {
    if(display_id) *display_id=0;
    if(!((width==1920&&height==1080)||(width==2560&&height==1440)||(width==3840&&height==2160)) || (fps!=30&&fps!=60) || !display_id) {snprintf(error,capacity,"Unsupported virtual display size");return NULL;}
    @try {
        Class descClass=NSClassFromString(@"CGVirtualDisplayDescriptor");
        Class displayClass=NSClassFromString(@"CGVirtualDisplay");
        Class modeClass=NSClassFromString(@"CGVirtualDisplayMode");
        Class settingsClass=NSClassFromString(@"CGVirtualDisplaySettings");
        if(!descClass || !displayClass || !modeClass || !settingsClass) {snprintf(error,capacity,"CGVirtualDisplay unavailable on this macOS");return NULL;}
        CGVirtualDisplayDescriptor *desc=[[descClass alloc] init];
        [desc setDispatchQueue:dispatch_get_main_queue()];
        desc.name=@"ShareScreen 延伸桌面";desc.maxPixelsWide=width;desc.maxPixelsHigh=height;
        desc.sizeInMillimeters=CGSizeMake(597,336);desc.vendorID=0x5353;desc.productID=1;desc.serialNum=1;
        CGVirtualDisplay *display=[[displayClass alloc] initWithDescriptor:desc];
        CGVirtualDisplaySettings *settings=[[settingsClass alloc] init];
        settings.hiDPI=0;
        settings.modes=@[[[modeClass alloc] initWithWidth:width height:height refreshRate:fps]];
        if(!display || ![display applySettings:settings] || display.displayID==0) {snprintf(error,capacity,"Virtual display creation/settings failed");return NULL;}
        *display_id=display.displayID;
        return (__bridge_retained void *)display;
    } @catch(NSException *exception) {snprintf(error,capacity,"Virtual display API incompatible: %s",exception.name.UTF8String);return NULL;}
}
void ss_virtual_destroy(void *handle) {if(handle) {id display=CFBridgingRelease(handle);display=nil;}}
