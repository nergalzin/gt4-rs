// Probe: builds the pages of four projects as live widgets on the C++ port, reads their attributes the way a script does,
// then packs, resizes, copies and appends, and prints what each step leaves; examples/widget_dump.rs does the same on gt4rs.
#include "gt4r/disc/disc.h"
#include "gt4r/menu/layout.h"
#include "gt4r/menu/runtime.h"
#include "gt4r/menu/runtime_internal.h"
#include <bit>
#include <cstdio>
#include <set>
using namespace gt4r;
using script::Value;
using script::Kind;

static std::string esc(const std::string& s) {
    std::string o;
    for (unsigned char c : s) {
        if (c >= 32 && c < 127 && c != '\\') o += char(c);
        else { char b[8]; std::snprintf(b, sizeof b, "\\x%02x", c); o += b; }
    }
    return o;
}
static std::string show(const Value& v) {
    char b[40];
    switch (v.kind) {
    case Kind::Nil: return "nil";
    case Kind::Int: return "i:" + std::to_string(v.i);
    case Kind::Float: std::snprintf(b, sizeof b, "f:%08x", std::bit_cast<uint32_t>(v.f)); return b;
    case Kind::String: return "s:\"" + esc(v.as_string()) + "\"";
    case Kind::Array: {
        std::string o = "[";
        for (const Value& x : *v.items()) o += show(x) + ",";
        return o + "]";
    }
    default: return "other";
    }
}
static const char* const kNames[] = {"x", "y", "w", "h", "width", "height", "active", "insensitive", "can_focus", "visible", "alpha", "opacity",
                                     "scale_x", "text", "key", "value", "index", "image_path", "rotate_v", "sx", "navigate_source", "step", "min"};

static void dump(const menu::LiveWidget& w, const std::string& path, const std::string& tag) {
    std::set<std::string> names(std::begin(kNames), std::end(kNames));
    for (const menu::Property& p : w.data.properties)
        if (p.name != "children") names.insert(p.name);
    std::printf("%s\t%s\t%s\tstate=%d\tdescribe=%s\n", tag.c_str(), path.c_str(), w.data.type.c_str(), w.state, w.describe().c_str());
    for (const std::string& n : names) std::printf("  %s = %s\n", n.c_str(), show(w.get(n)).c_str());
    int i = 0;
    for (const auto& c : w.children) dump(*c, path + "/" + std::to_string(i++) + ":" + c->name, tag);
}

int main(int, char** argv) {
    const std::unique_ptr<Disc> disc = Disc::open(argv[1]);
    for (const char* project : {"cursor", "quick-event", "setting", "gtmode"}) {
        const gt3r::Volume::Entry* e = disc->volume().find(std::string("projects/") + project + "/" + project + ".mproject");
        const menu::Widget layout = menu::parse_layout(disc->volume().read(*e));
        int p = 0;
        for (const menu::Widget& page : layout.children()) {
            const std::string id = std::string(project) + "#" + std::to_string(p++);
            const std::shared_ptr<menu::LiveWidget> live = menu::LiveWidget::build(page, nullptr);
            dump(*live, id, "built");
            menu::pack_page(*live);
            dump(*live, id, "packed");
            live->set("w", Value::number(700)), live->set("h", Value::number(500));
            dump(*live, id, "resized");
            dump(*live->copy(), id, "copy");
            // Append copies of a child under it, in the middle: the names that come out and their order.
            if (!live->children.empty()) {
                const auto first = live->children.front();
                live->append(first->copy()), live->append(first->copy(), first.get());
                std::string order;
                for (const auto& c : live->children) order += c->name + ",";
                std::printf("append\t%s\t%s\n", id.c_str(), order.c_str());
                live->rename("Renamed");
                std::printf("rename\t%s\t%s\n", id.c_str(), live->describe().c_str());
            }
        }
    }
}
