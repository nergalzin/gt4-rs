// Probe: packs every page of four projects on the C++ port and prints each widget's rectangle, for comparison with gt4rs
// (examples/packing_dump.rs writes the same format).
#include "gt4r/disc/disc.h"
#include "gt4r/menu/layout.h"
#include "gt4r/menu/runtime.h"
#include "gt4r/menu/runtime_internal.h"
#include <bit>
#include <cstdio>
using namespace gt4r;

static void dump(const menu::LiveWidget& w, const std::string& path) {
    std::printf("%s\t%s\t", path.c_str(), w.data.type.c_str());
    if (const auto g = w.data.rect("geometry")) std::printf("%08x %08x %08x %08x\n", std::bit_cast<uint32_t>(g->x), std::bit_cast<uint32_t>(g->y), std::bit_cast<uint32_t>(g->w), std::bit_cast<uint32_t>(g->h));
    else std::printf("none\n");
    int i = 0;
    for (const auto& c : w.children) dump(*c, path + "/" + std::to_string(i++) + ":" + c->data.text("name", ""));
}

int main(int, char** argv) {
    const std::unique_ptr<Disc> disc = Disc::open(argv[1]);
    for (const char* project : {"gtmode", "setting", "cursor", "quick-event"}) {
        const gt3r::Volume::Entry* e = disc->volume().find(std::string("projects/") + project + "/" + project + ".mproject");
        const menu::Widget layout = menu::parse_layout(disc->volume().read(*e));
        int p = 0;
        for (const menu::Widget& page : layout.children()) {
            const std::shared_ptr<menu::LiveWidget> live = menu::LiveWidget::build(page, nullptr);
            menu::pack_page(*live);
            dump(*live, std::string(project) + "#" + std::to_string(p++));
        }
    }
}
