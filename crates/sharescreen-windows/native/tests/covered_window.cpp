#include "../covered_window.hpp"
#include <cassert>
int main() {
    using namespace sharescreen;
    WorkRect dell{-1920,-1080,0,0}, laptop{0,40,1366,768}, result{};
    assert(covered_placement({-1820,-980,-1020,-380},dell,laptop,result));
    assert(result.left==100 && result.top==140 && result.right==900 && result.bottom==740);
    assert(covered_placement(dell,dell,laptop,result));
    assert(result.left==0 && result.top==40 && result.right==1366 && result.bottom==768);
    assert(!covered_placement(laptop,dell,laptop,result));
    assert(!covered_placement({-120,-120,120,120},dell,laptop,result));
    assert(!covered_placement({1,1,1,1},dell,laptop,result));
    assert(!covered_placement(dell,dell,{},result));
    assert(covered_placement({2500,600,3100,1000},{1920,0,3200,1080},{-1600,0,0,900},result));
    assert(result.left==-1020 && result.top==500 && result.bottom==900);
}
