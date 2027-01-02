#include "console.hpp"
#include "dwc3_tree.hpp"
#include "rp1_interrupts.hpp"
#include <cassert>
#include <cstdio>
#include <cstring>
#include <vector>

using namespace pectin;
using console::Route;
using console::Boot;

static void check_console(uint8_t *data, size_t length, Route route) {
    const uintptr_t limit=reinterpret_cast<uintptr_t>(data)+length;
    auto args=firmware::Tree(data,length).get("/chosen","bootargs");
    assert(args.bytes && args.size>72);
    auto *line=data+(args.bytes-data);
    const auto initial=boot_console(data,limit);
    assert(initial.route==route && !initial.requests);
    assert(boot_console(data,limit-1).route==Route::silent);
    auto check=[&](const char *text, Route expected, bool verbose=false, bool video=false) {
        const auto n=strlen(text);
        assert(n<args.size);
        memset(line,' ',args.size-1);
        memcpy(line,text,n);
        auto result=boot_console(data,limit);
        assert(result.route==expected);
        assert(result.requests==((verbose ? Boot::verboseUart : 0u) | (video ? Boot::textVideo : 0u)));
    };
    check("root=PARTUUID=11111111-2222-3333-4444-555555555555",Route::silent);
    check("quiet console=tty1 serial=3",Route::silent);
    check("xconsole=serial0,115200 console=serial0,1152000",Route::silent);
    check("console=serial0,9600",Route::silent);
    check("quiet\tconsole=serial0,115200 console=tty1",route);
    check("console=serial0,115200 quietish",route,route!=Route::silent);
    check("console=ttyAMA10,115200",route==Route::debug ? route : Route::silent,route==Route::debug);
    check("console=ttyAMA0,115200",route==Route::header ? route : Route::silent,route==Route::header);
    check("console=serial0,115200",route,route!=Route::silent);
    check("-v",Route::silent,false,true);
    check("-V -verbose x-v -v=1 serial=3",Route::silent);
    check("console=serial0,115200 quiet\t-v -v",route,false,true);
    check("-v\r\nconsole=serial0,115200",route,false,true);
    check("console=serial0,115200 -v",route,false,true);
    check("-v console=tty1",Route::silent,false,true);
    line[3]=0;
    assert(!boot_console(data,limit).requests);
    line[3]='c';
    line[args.size-1]='x';
    const auto malformed=boot_console(data,limit);
    assert(malformed.route==Route::silent && !malformed.requests);
}

int main(int argc,char **argv) {
    assert(argc==7);
    for (int i=1;i<argc;++i) {
        auto *f=fopen(argv[i],"rb");
        assert(f);
        std::vector<uint8_t> bytes(1<<20);
        size_t len=fread(bytes.data(),1,bytes.size(),f);
        fclose(f);
        firmware::Tree t(bytes.data(),len);
        for (auto *node : rp1::usbNodes) {
            const auto u=xhci::tuning(t,node);
            assert(u.pipe_limit==8 && u.tx_burst==8 && u.tx_packets==2);
            assert(u.rx_detect_p3_off && u.nak_fs && u.park_ss && !u.park_hs && u.park_fsls);
        }
        const auto route=console::select(t);
        if (i==6) {
            assert(route==Route::silent);
            check_console(bytes.data(),len,route);
            continue;
        }
        if (i==2 || i==3) check_console(bytes.data(),len,route);
        assert(route==(i==3 ? Route::header : Route::debug));
    }
}
