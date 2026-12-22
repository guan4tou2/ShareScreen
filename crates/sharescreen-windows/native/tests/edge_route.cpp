#include "../input_options.hpp"
#include "../edge_route.hpp"
#include "../role_switch.hpp"
#include <cassert>
#include <climits>
#include <cstdio>
int main(){
    using namespace sharescreen;
    assert(edgeDelta(-7,accelerate)==-7 && edgeDelta(8,accelerate)==12);
    assert(edgeDelta(-10,accelerate)==-15 && edgeDelta(10,0)==10);
    assert(wheelDelta(120,reverseWheel)==-120 && wheelDelta(-120,0)==-120);
    assert(remoteKey(17,swapCtrlWin)==91 && remoteKey(91,swapCtrlWin)==162);
    assert(remoteKey(65,swapCtrlWin)==65 && remoteKey(17,0)==17);
    GainAxis axis;
    assert(axis.apply(1,5,10)==0 && axis.apply(1,5,10)==1);
    assert(axis.apply(-1,15,10)==-1 && axis.apply(-1,15,10)==-2);
    assert(axis.apply(-120,10,20)==-60);
    RoleSwitch change;
    change.begin(100);
    assert(change.poll(110,true,false)==Decision::wait);
    assert(change.poll(120,false,false)==Decision::run);
    assert(change.poll(130,false,false)==Decision::idle);
    change.begin(100);
    assert(change.poll(8100,false,false)==Decision::cancel);
    change.begin(200);
    assert(change.poll(300,false,true)==Decision::cancel);
    change.begin(400);change.reset();
    assert(change.poll(500,false,false)==Decision::idle);
    sharescreen::EdgeRoute r;
    r.enter(1079,1080,2160);assert(r.x==0&&r.y==2159);
    assert(r.move(20,10,3840,2160,false)&&r.x==20&&r.y==2159);
    assert(r.move(-25,-7,3840,2160,true)&&r.x==0);
    assert(!r.move(-1,0,3840,2160,false));
    assert(r.move(INT_MAX,INT_MIN,3840,2160,false)&&r.x==3839&&r.y==0);
    assert(r.map(0,1,1080)==0);
    assert(r.map(2159,2160,1080)==1079);
    std::puts("PASS Windows edge movement, return, drag and bounds");
}
