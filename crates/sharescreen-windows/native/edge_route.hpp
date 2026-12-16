#pragma once
#include <algorithm>
#include <cstdint>
namespace sharescreen {
struct EdgeRoute {
    int x=0,y=0;
    static int map(int value,int source,int dest){
        if(source<2||dest<2)return 0;
        return int(std::int64_t(std::clamp(value,0,source-1))*(dest-1)/(source-1));
    }
    void enter(int row,int rows,int height){x=0;y=map(row,rows,height);}
    bool move(int dx,int dy,int width,int height,bool dragging){
        if(width<=0||height<=0)return false;
        auto nx=std::int64_t(x)+dx;
        y=int(std::clamp<std::int64_t>(std::int64_t(y)+dy,0,height-1));
        x=int(std::clamp<std::int64_t>(nx,0,width-1));
        return dragging||nx>=0;
    }
};
}
