// Probe: select boxes, the focus search and visible conditions on the live widgets of four projects (C++ port); the same on gt4rs
// by examples/class_dump.rs.
#include "gt4r/disc/disc.h"
#include "gt4r/menu/layout.h"
#include "gt4r/menu/runtime.h"
#include "gt4r/menu/runtime_internal.h"
#include <bit>
#include <cstdio>
using namespace gt4r;
using W = std::shared_ptr<menu::LiveWidget>;
using script::Value;

static unsigned bits(float f) { return std::bit_cast<uint32_t>(f); }
static std::string path_of(const menu::LiveWidget* w) {
    std::string p;
    for (; w; w = w->parent_widget()) {
        const menu::LiveWidget* up = w->parent_widget();
        int i = 0;
        if (up)
            for (const auto& c : up->children) {
                if (c.get() == w) break;
                ++i;
            }
        p = (up ? "/" + std::to_string(i) : std::string()) + p;
    }
    return p.empty() ? "/" : p;
}
static void all(const W& w, std::vector<W>& out) {
    out.push_back(w);
    for (const auto& c : w->children) all(c, out);
}
static void rect(const menu::Rect& r) { std::printf(" %08x,%08x,%08x,%08x", bits(r.x), bits(r.y), bits(r.w), bits(r.h)); }

int main(int, char** argv) {
    const std::unique_ptr<Disc> disc = Disc::open(argv[1]);
    for (const char* project : {"cursor", "quick-event", "setting", "gtmode"}) {
        const gt3r::Volume::Entry* e = disc->volume().find(std::string("projects/") + project + "/" + project + ".mproject");
        const menu::Widget layout = menu::parse_layout(disc->volume().read(*e));
        int p = 0;
        for (const menu::Widget& page_layout : layout.children()) {
            const std::string id = std::string(project) + "#" + std::to_string(p++);
            const W page = menu::LiveWidget::build(page_layout, nullptr);
            std::vector<W> widgets;
            all(page, widgets);
            for (const W& w : widgets) {
                if (!menu::is_select_box(*w)) continue;
                const int n = int(w->children.size());
                for (int step = 0; step < 3; ++step) {
                    if (step == 1) w->set("index", Value::integer(n));
                    if (step == 2) w->set("index", Value::integer(1));
                    for (int k = 0; k < 4; ++k) menu::select_box_layout(*w, k == 0);
                    std::printf("sel\t%s\t%s\tstep=%d scroll=%08x target=%08x rows:", id.c_str(), path_of(w.get()).c_str(), step, bits(w->scroll), bits(w->scroll_target));
                    for (const auto& c : w->children)
                        if (c->is_composite()) {
                            const auto g = c->data.rect("geometry");
                            if (g) rect(*g);
                            std::printf(" st=%d", c->state);
                        }
                    std::printf("\n");
                }
            }
            std::printf("focusable\t%s\t", id.c_str());
            std::vector<W> foc;
            menu::collect_focusable(page, foc);
            for (const W& w : foc) std::printf(" %s", path_of(w.get()).c_str());
            std::printf("\n");
            const W first = menu::first_focus(*page);
            std::printf("first\t%s\t%s\n", id.c_str(), first ? path_of(first.get()).c_str() : "none");
            std::printf("cond\t%s\t", id.c_str());
            for (const W& w : widgets) std::printf("%d", menu::condition_holds(*w));
            std::printf("\n");
            // The candidates with the focus nowhere, then with it on each of the first few.
            std::vector<W> starts = {nullptr};
            for (size_t i = 0; i < foc.size() && i < 3; ++i) starts.push_back(foc[i]);
            for (const W& start : starts) {
                page->focus = start;
                for (const bool clipped : {false, true}) {
                    std::printf("cand\t%s\tfocus=%s clipped=%d:", id.c_str(), start ? path_of(start.get()).c_str() : "none", clipped);
                    for (const menu::FocusCandidate& c : menu::focus_candidates(*page, clipped)) {
                        std::printf(" [%s g%d", path_of(c.widget.get()).c_str(), c.group);
                        rect(c.rect), rect(c.source), rect(c.target);
                        std::printf("]");
                    }
                    std::printf("\n");
                }
            }
        }
    }
}
