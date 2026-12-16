#include "../edge_route.hpp"
#include "../role_switch.hpp"
#include <cassert>
#include <climits>
#include <cstdio>
int main(){
    using namespace sharescreen;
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
