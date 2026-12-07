// Probe: calls every member the classes register (widget_class_member) on every widget of four projects and of a page made for it
// (tools/compare/synthetic.mproject), through the C++ port's runtime, and prints what each answered and a digest of the page after it.
// examples/member_dump.rs does the same on gt4rs. The names are tools/compare/member_names.txt (GT4_NAMES): every name the original's
// function mentions.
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
        menu::LiveWidget* up = w->parent_widget();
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
    o += path_of(w.get()) + " " + w->data.type + " st=" + std::to_string(w->state) + " sc=" + std::to_string(w->scroll) + "," + std::to_string(w->scroll_target);
    if (const W f = w->focus.lock()) o += " focus=" + path_of(f.get());
    o += "\n";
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
static std::string show(const Value& v) { return v.to_string(); }

int main(int, char** argv) {
    const std::unique_ptr<Disc> disc = Disc::open(argv[1]);
    std::vector<std::string> names;
    {
        std::ifstream in(std::getenv("GT4_NAMES"));
        for (std::string line; std::getline(in, line);)
            if (!line.empty()) names.push_back(line);
    }
    menu::Runtime rt([](const std::string&) -> std::optional<Bytes> { return std::nullopt; });
    script::Vm& vm = rt.vm();
    for (const char* project : {"cursor", "quick-event", "setting", "gtmode", "synthetic"}) {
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
                if (w->is("ScrollBox")) w->scroll_target = -17;
            for (const W& w : all) {
                bool hit = false;
                for (const std::string& name : names) {
                    const std::shared_ptr<script::Reference> ref = menu::widget_class_member(rt, w, name);
                    if (!ref) continue;
                    std::string out;
                    hit = true;
                    auto step = [&](const char* what, const std::string& result) {
                        out += "m\t" + id + "\t" + path_of(w.get()) + "\t" + name + "\t" + what + "\t" + result + "\n";
                    };
                    try {
                        const Value v = ref->get(vm);
                        if (v.kind == script::Kind::Function) {
                            // The page's last child, unless it is the widget or holds it (appending that would make a loop in the tree).
                            W other = page->children.empty() ? nullptr : page->children.back();
                            for (const menu::LiveWidget* u = w.get(); u && other; u = u->parent_widget())
                                if (u == other.get()) other = nullptr;
                            // A new widget for the sorts' inserts: a copy of the first leaf, named so it sorts before the rows.
                            W fresh;
                            for (const W& leaf : all)
                                if (leaf->children.empty() && leaf != w) {
                                    fresh = leaf->copy();
                                    fresh->rename("aa_new");
                                    break;
                                }
                            // The script's own comparisons, for the sorts: by the widgets' names.
                            auto name_of = [](const Value& x) { const W y = x.as<menu::LiveWidget>(); return y ? y->name : std::string(); };
                            const Value less = script::Vm::native("less", [name_of](script::Vm&, const Value&, script::Args a) { return Value::integer(name_of(a[0]) < name_of(a[1])); });
                            const Value same = script::Vm::native("same", [name_of](script::Vm&, const Value&, script::Args a) { return Value::integer(name_of(a[0]) == name_of(a[1])); });
                            const Value flags = Value::array({Value::integer(1), Value::integer(0), Value::integer(1), Value::integer(1)});
                            const Value pairs = Value::array({Value::array({Value::number(1.25f), Value::number(2.5f)}), Value::array({Value::integer(3), Value::integer(4)})});
                            const std::pair<const char*, std::vector<Value>> sets[] = {
                                {"callA", {Value::integer(2), Value::number(1.5f), Value::string("x\xC3\xA9")}},
                                {"callB", {menu::widget_value(other), Value::integer(1), Value::integer(0)}},
                                {"callC", {menu::widget_value(fresh), less, same}},
                                {"callD", {less}},
                                {"callE", {Value::string("abcd\xC3\xA9" "f")}},
                                {"callF", {flags}},
                                {"callG", {pairs, Value::integer(1)}},
                                {"callH", {Value::string("piece/x.mdl"), Value::integer(1), Value::integer(0)}},
                            };
                            for (const auto& [what, args] : sets) {
                                std::string r;
                                try {
                                    r = show(vm.call(v, args));
                                } catch (const std::exception&) { r = "ERR"; }
                                step(what, r);
                            }
                        } else {
                            step("read", show(v));
                            ref->set(vm, Value::number(0.57f));
                            step("write.57", show(ref->get(vm)));
                            ref->set(vm, Value::integer(2));
                            step("write2", show(ref->get(vm)));
                        }
                    } catch (const std::exception&) { step("ERR", ""); }
                    {
                        std::string s;
                        state(w, s);
                        char b[96];
                        std::snprintf(b, sizeof b, "w\t%s\t%s\t%s\tstate=%016llx\n", id.c_str(), path_of(w.get()).c_str(), name.c_str(), (unsigned long long)fnv(s));
                        out += b;
                    }
                    std::fputs(out.c_str(), stdout);
                }
                // The widget after all its members (a digest of every property of it and below it).
                if (hit) {
                    std::string s;
                    state(w, s);
                    std::printf("near\t%s\t%s\tstate=%016llx len=%zu\n", id.c_str(), path_of(w.get()).c_str(), (unsigned long long)fnv(s), s.size());
                }
            }
            std::string whole;
            state(page, whole);
            std::printf("page\t%s\tstate=%016llx len=%zu\n", id.c_str(), (unsigned long long)fnv(whole), whole.size());
        }
    }
}
