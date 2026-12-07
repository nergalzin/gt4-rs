// Probe: drives the classes' keys and frames on the live widgets of four projects (C++ port, with its Runtime) and prints a digest
// of every widget's properties after each step; examples/key_dump.rs does the same on gt4rs.
#include "gt4r/disc/disc.h"
#include "gt4r/menu/layout.h"
#include "gt4r/menu/runtime.h"
#include "gt4r/menu/runtime_internal.h"
#include <cstdio>
#include <cstdlib>
#include <fstream>
using namespace gt4r;
using W = std::shared_ptr<menu::LiveWidget>;
using script::Value;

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
static void prop(std::string& o, const menu::Property& p, int depth) {
    o += p.name + "|" + p.type + "|";
    for (const auto& v : p.values) o += v + ",";
    if (p.is_list) o += "L";
    for (const auto& i : p.items) {
        o += "{";
        prop(o, i, depth + 1);
        o += "}";
    }
}
static void state(const W& w, std::string& o) {
    o += path_of(w.get()) + " " + w->data.type + " st=" + std::to_string(w->state) + " sc=" + std::to_string(w->scroll) + "," + std::to_string(w->scroll_target) + "\n";
    for (const auto& p : w->data.properties) {
        if (p.name == "children") continue;
        prop(o, p, 0);
        o += ";";
    }
    o += "\n";
    char b[64];
    for (const auto& it : w->list_items) {
        std::snprintf(b, sizeof b, " item %a %a %a %a %d%d%d%d u%d", double(it.x), double(it.y), double(it.w), double(it.h), it.visible, it.active, it.insensitive, it.widget != nullptr, it.update);
        o += b;
    }
    o += "\n";
    for (const auto& c : w->children) state(c, o);
}
static uint64_t fnv(const std::string& s) {
    uint64_t h = 1469598103934665603ull;
    for (unsigned char c : s) h = (h ^ c) * 1099511628211ull;
    return h;
}
static void collect_all(const W& w, std::vector<W>& out) {
    out.push_back(w);
    for (const auto& c : w->children) collect_all(c, out);
}

int main(int, char** argv) {
    const std::unique_ptr<Disc> disc = Disc::open(argv[1]);
    const char* dir = std::getenv("GT4_DUMP_DIR");
    menu::Runtime rt([](const std::string&) -> std::optional<Bytes> { return std::nullopt; });
    const menu::Key keys[] = {menu::Key::Right, menu::Key::Left, menu::Key::Down, menu::Key::Up, menu::Key::Accept, menu::Key::Down, menu::Key::Cancel,
                              menu::Key::Accept, menu::Key::Down, menu::Key::Accept,
                              menu::Key::Up, menu::Key::Up, menu::Key::Down, menu::Key::Down, menu::Key::Down, menu::Key::Down, menu::Key::Down, menu::Key::Down,
                              menu::Key::Right, menu::Key::Right, menu::Key::Right, menu::Key::Right, menu::Key::Right, menu::Key::Right};
    for (const char* project : {"cursor", "quick-event", "setting", "gtmode", "synthetic"}) {
        // "synthetic" is tools/compare/synthetic.mproject, given by GT4_SYNTHETIC: the scrolling classes with the parts a script
        // gives them in the game (rows in the select boxes, a clip and a space), which no layout on the disc has.
        Bytes data;
        if (std::string(project) == "synthetic") {
            std::ifstream in(std::getenv("GT4_SYNTHETIC"), std::ios::binary);
            const std::string t((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
            data.assign(t.begin(), t.end());
        } else {
            const gt3r::Volume::Entry* e = disc->volume().find(std::string("projects/") + project + "/" + project + ".mproject");
            data = disc->volume().read(*e);
        }
        const menu::Widget layout = menu::parse_layout(data);
        int p = 0;
        for (const menu::Widget& page_layout : layout.children()) {
            const std::string id = std::string(project) + "#" + std::to_string(p++);
            const W page = menu::LiveWidget::build(page_layout, nullptr, &rt);
            std::vector<W> all;
            collect_all(page, all);
            for (const W& w : all)
                if (w->is("ListBox")) {
                    w->list_items.resize(8);
                    w->list_items[3].insensitive = true;
                    w->set_property("focus_index", Value::integer(0));
                }
            // The things a script sets and the layouts do not: how far a scroll box's list is to go, a progress bar's value.
            for (const W& w : all) {
                if (w->is("ScrollBox")) w->scroll_target = -17;
                if (w->is("ProgressFace")) {
                    const auto bar = std::make_shared<menu::Object>("MProgress");
                    bar->set("value", Value::number(0.5f));
                    w->extras["progress"] = std::make_shared<script::Variable>(menu::object_value(bar));
                }
            }
            std::vector<W> focusable, foc;
            menu::collect_focusable(page, focusable);
            auto add = [&](const W& w) {
                if (std::find(foc.begin(), foc.end(), w) == foc.end()) foc.push_back(w);
            };
            for (size_t i = 0; i < focusable.size() && i < 6; ++i) add(focusable[i]);
            for (const W& w : all)
                if (w->is("ListBox") || w->is("SelectBox") || w->is("SelectBar")) add(w);
            // Inside each scroll window and scroll box: the first three widgets that take the focus (the window follows the focus).
            for (const W& c : all) {
                if (!c->is("ScrollWindow") && !c->is("ScrollBox")) continue;
                int taken = 0;
                for (const W& f : focusable) {
                    bool inside = false;
                    for (const menu::LiveWidget* u = f->parent_widget(); u; u = u->parent_widget()) inside = inside || u == c.get();
                    if (inside && taken++ < 3) add(f);
                }
            }
            size_t done = 0;
            size_t sounds_seen = 0;
            for (const W& w : foc) {
                ++done;
                rt.set_focus(*page, w);
                std::string idx = std::to_string(done - 1);
                int n = 0;
                for (const menu::Key k : keys) {
                    bool r;
                    if (w->is("ListBox")) r = menu::list_key_after(rt, *w, k);
                    else {
                        r = menu::widget_key(rt, *w, k);
                        if (!r && w->is("ScaleBar")) r = menu::scale_bar_key_after(rt, *w, k);
                    }
                    for (int f = 0; f < 3; ++f) menu::step_widgets(rt, *page);
                    std::string s;
                    state(page, s);
                    std::string snd;
                    for (; sounds_seen < rt.sound_calls().size(); ++sounds_seen) {
                        const auto& c = rt.sound_calls()[sounds_seen];
                        snd += c.object + "." + c.method + "(";
                        for (const Value& a : c.args) snd += a.to_string() + ",";
                        snd += ")";
                    }
                    std::printf("step\t%s\t%s\tf%s k%d r=%d\tstate=%016llx len=%zu\tsounds=%s\n", id.c_str(), path_of(w.get()).c_str(), idx.c_str(), n, r,
                                (unsigned long long)fnv(s), s.size(), snd.c_str());
                    if (dir) std::ofstream(std::string(dir) + "/" + id + "_f" + idx + "_k" + std::to_string(n) + "_cpp.txt") << s;
                    ++n;
                }
            }
        }
    }
}
