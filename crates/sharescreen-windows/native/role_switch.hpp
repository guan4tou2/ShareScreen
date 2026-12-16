#pragma once
#include <cstdint>
namespace sharescreen {
enum class Decision {idle,wait,run,cancel};
struct RoleSwitch {
    std::uint64_t deadline=0;
    void begin(std::uint64_t now){deadline=now+8000;}
    void reset(){deadline=0;}
    Decision poll(std::uint64_t now,bool running,bool failed){
        if(!deadline)return Decision::idle;
        if(failed||now>=deadline){reset();return Decision::cancel;}
        if(running)return Decision::wait;
        reset();return Decision::run;
    }
};
}
