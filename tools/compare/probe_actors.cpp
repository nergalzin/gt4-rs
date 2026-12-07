// Probe: the program's actors, transitions and watchers (actors.cpp) driven by tools/compare/actor_script.txt on a page made for it
// (tools/compare/actors.mproject), through the C++ port's runtime, printing what each command answered and a digest of the page after
// it. examples/actor_dump.rs does the same on gt4rs. Run twice: as the retail game and as Prologue (`is_prologue`).
#include "gt4r/menu/layout.h"
#include "gt4r/menu/runtime.h"
#include "gt4r/menu/runtime_internal.h"
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <map>
#include <sstream>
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
static std::string show(const Value& v) { return v.to_string(); }
static std::string hexf(float v) {
    char b[48];
    std::snprintf(b, sizeof b, "%a", double(v));
    return b;
}
static Bytes read_file(const char* path) {
    std::ifstream in(path, std::ios::binary);
    const std::string t((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
    return Bytes(t.begin(), t.end());
}

int main() {
    const Bytes layout_text = read_file(std::getenv("GT4_ACTORS_LAYOUT"));
    const Bytes script_text = read_file(std::getenv("GT4_ACTORS_SCRIPT"));
    for (int mode = 0; mode < 2; ++mode) {
        // In Prologue mode the reader has the Prologue's config script and not the retail's (Runtime::is_prologue).
        menu::Runtime rt([mode](const std::string& name) -> std::optional<Bytes> {
            if (mode == 1 && name == "config/config-prologue.adc") return Bytes{1, 2, 3};
            return std::nullopt;
        });
        script::Vm& vm = rt.vm();
        const menu::Widget layout = menu::parse_layout(layout_text);
        const W page = menu::LiveWidget::build(layout.children()[0], nullptr, &rt);
        const auto mod = std::make_shared<script::Module>();
        mod->name = "menu";
        menu::install_actor_natives(rt, *mod);
        std::map<std::string, Value> objs;
        std::vector<Value> attached;
        auto widget_at = [&](const std::string& path) -> W {
            W cur = page;
            std::stringstream ss(path);
            for (std::string part; cur && std::getline(ss, part, '/');) cur = cur->child(part);
            return cur;
        };
        auto need = [&](const std::string& path) -> W {
            const W w = widget_at(path);
            if (!w) throw std::runtime_error("no widget " + path);
            return w;
        };
        auto arg = [&](const std::string& t) -> Value {
            if (t == "nil") return Value{};
            if (t[0] == '@') return menu::widget_value(widget_at(t.substr(1)));
            char* end = nullptr;
            const double d = std::strtod(t.c_str(), &end);
            if (end && *end == 0 && !t.empty()) return t.find_first_of(".e") == std::string::npos ? Value::integer(int(d)) : Value::number(float(d));
            return Value::string(t);
        };
        auto digest = [&] {
            std::string s;
            state(page, s);
            char b[48];
            std::snprintf(b, sizeof b, "state=%016llx", (unsigned long long)fnv(s));
            return std::string(b);
        };
        std::istringstream lines(std::string(script_text.begin(), script_text.end()));
        int frame = 0;
        for (std::string line; std::getline(lines, line);) {
            if (line.empty() || line[0] == '#') continue;
            std::istringstream in(line);
            std::vector<std::string> t;
            for (std::string x; in >> x;) t.push_back(x);
            const std::string& cmd = t[0];
            std::string result;
            try {
                if (cmd == "step") {
                    for (int n = std::atoi(t[1].c_str()); n > 0; --n) {
                        for (const Value& a : attached) menu::step_actor(*a.p);
                        std::printf("f\t%d\t%d\t%s\n", mode, ++frame, digest().c_str());
                    }
                    continue;
                } else if (cmd == "tstep") {
                    const Value& v = objs.at(t[1]);
                    const bool may = t[2] != "0", shown = t[3] != "0";
                    for (int n = std::atoi(t[4].c_str()); n > 0; --n) {
                        menu::step_transition(v, may, shown);
                        const menu::TransitionPicture p = menu::transition_picture(v);
                        uint64_t blocks = 1469598103934665603ull;
                        size_t count = 0;
                        if (p.blocks) {
                            count = p.blocks->size();
                            for (float f : *p.blocks)
                                for (unsigned char c : hexf(f)) blocks = (blocks ^ c) * 1099511628211ull;
                        }
                        std::printf("t\t%d\t%s\tphase=%d cover=%s holds=%d defers=%d pic=%s,%s,%s blocks=%zu:%016llx cap=%d trail=%d%d%d %s,%s\n", mode, t[1].c_str(),
                                    menu::transition_phase(v), hexf(menu::transition_cover(v)).c_str(), menu::transition_holds_pages(v, may), menu::transition_defers_focus(v),
                                    hexf(p.cover).c_str(), hexf(p.page_opacity).c_str(), hexf(p.page_scale).c_str(), count, (unsigned long long)blocks, p.capture, p.trail, p.trail_black,
                                    p.frozen, hexf(p.trail_ratio).c_str(), hexf(p.trail_diff).c_str());
                    }
                    continue;
                } else if (cmd == "wstep") {
                    const auto o = objs.at(t[1]).as<menu::Object>();
                    for (int n = std::atoi(t[2].c_str()), i = 0; i < n; ++i) {
                        const bool due = menu::step_watcher(*o);
                        Value fn, ctx;
                        bool has = false;
                        if (due) {
                            has = menu::watcher_call(*o, fn, ctx);
                            menu::watcher_called(*o);
                        }
                        std::printf("w\t%d\t%s\t%d due=%d call=%d fn=%s ctx=%s count=%s\n", mode, t[1].c_str(), i, due, has, show(fn).c_str(), show(ctx).c_str(),
                                    show(vm.attribute(objs.at(t[1]), "count")).c_str());
                    }
                    continue;
                } else if (cmd == "make") {
                    std::vector<Value> args;
                    for (size_t i = 3; i < t.size(); ++i) args.push_back(arg(t[i]));
                    objs[t[1]] = vm.call(mod->find(t[2])->value, args);
                    result = show(objs[t[1]]);
                } else if (cmd == "attach") {
                    menu::attach_actor(*need(t[2]), objs.at(t[1]));
                    attached.push_back(objs.at(t[1]));
                    result = "ok";
                } else if (cmd == "set") {
                    const auto r = vm.member(objs.at(t[1]), t[2]);
                    if (r) r->set(vm, arg(t[3]));
                    result = r ? show(vm.attribute(objs.at(t[1]), t[2])) : "none";
                } else if (cmd == "get") {
                    result = show(vm.attribute(objs.at(t[1]), t[2]));
                } else if (cmd == "call") {
                    std::vector<Value> args;
                    for (size_t i = 3; i < t.size(); ++i) args.push_back(arg(t[i]));
                    result = show(vm.call(vm.attribute(objs.at(t[1]), t[2]), args));
                } else if (cmd == "focus") {
                    rt.set_focus(*page, widget_at(t[1]));
                } else if (cmd == "put") {
                    const W w = need(t[1]);
                    w->set_property("x", Value::number(float(std::atof(t[2].c_str()))));
                    w->set_property("y", Value::number(float(std::atof(t[3].c_str()))));
                } else if (cmd == "activate") {
                    need(t[1])->set_state(menu::kActive, t[2] != "0");
                } else if (cmd == "insens") {
                    need(t[1])->set("insensitive", Value::integer(t[2] != "0"));
                } else if (cmd == "topen") {
                    menu::transition_page_opened(objs.at(t[1]));
                }
            } catch (const std::exception&) { result = "ERR"; }
            std::printf("c\t%d\t%s\t=> %s\t%s\n", mode, line.c_str(), result.c_str(), digest().c_str());
        }
    }
}
