// Probe: the menu runtime (runtime.cpp: pages, the focus, the event thread, keys, the context's natives) driven by
// tools/compare/runtime_script.txt on tools/compare/synthetic.mproject, through the C++ port's runtime. It prints, after each command,
// what the runtime logged, what the handlers the script defined did, the pages, the focus, and a digest of every widget.
// examples/runtime_dump.rs does the same on gt4rs. Run twice: as the retail game and as Prologue (`is_prologue`).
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
static void prop(std::string& o, const menu::Property& p) {
    o += p.name + "|" + p.type + "|";
    for (const auto& v : p.values) o += v + ",";
    if (p.is_list) o += "L";
    for (const auto& i : p.items) {
        o += "{";
        prop(o, i);
        o += "}";
    }
}
static void state(const W& w, std::string& o) {
    o += path_of(w.get()) + " " + w->data.type + " st=" + std::to_string(w->state) + " sc=" + std::to_string(w->scroll) + "," + std::to_string(w->scroll_target);
    if (const W f = w->focus.lock()) o += " focus=" + path_of(f.get());
    o += "\n";
    for (const auto& p : w->data.properties) {
        if (p.name == "children") continue;
        prop(o, p);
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
static Bytes read_file(const char* path) {
    std::ifstream in(path, std::ios::binary);
    const std::string t((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
    return Bytes(t.begin(), t.end());
}
static std::vector<std::string> split(const std::string& s, char sep) {
    std::vector<std::string> out;
    std::stringstream ss(s);
    for (std::string part; std::getline(ss, part, sep);) out.push_back(part);
    return out;
}

static std::map<std::string, Value>* g_objs = nullptr;
using Steps = std::shared_ptr<std::vector<std::string>>;
using Finder = std::function<W(const std::string&)>;

// What a handler the script defined does, step by step; a sync step waits and the rest goes on after it.
static Value exec(menu::Runtime& rt, script::Vm& v, const Steps& steps, size_t i, const std::shared_ptr<std::vector<std::string>>& hlog, const std::string& name, const Finder& at) {
    Value ret;
    for (; i < steps->size(); ++i) {
        const std::string& s = (*steps)[i];
        const size_t colon = s.find(':');
        const std::string op = s.substr(0, colon), arg = colon == std::string::npos ? "" : s.substr(colon + 1);
        const Value ctx = rt.context();
        if (op == "log") hlog->push_back("f" + std::to_string(rt.frame()) + " " + name + " " + arg);
        else if (op == "ret") ret = Value::integer(std::atoi(arg.c_str()));
        else if (op == "sync") {
            const unsigned long long until = rt.frame() + (unsigned long long)std::max(int(std::atof(arg.c_str()) * 60.0f), 1);
            v.wait([&rt, until] { return rt.frame() >= until; }, [&rt, steps, i, hlog, name, at](script::Vm& v2) { exec(rt, v2, steps, i + 1, hlog, name, at); });
            return ret;
        } else if (op == "push" || op == "start") {
            std::vector<Value> pages;
            for (const std::string& p : split(arg, ',')) pages.push_back(menu::widget_value(at(p)));
            if (op == "start") {
                v.then_call(v.attribute(ctx, "startPage"), pages, {});
                return ret;
            }
            v.call(v.attribute(ctx, "pushPage"), pages);
        } else if (op == "close") v.call(v.attribute(ctx, "closePage"), arg.empty() ? std::vector<Value>{} : std::vector<Value>{menu::widget_value(at(arg))});
        else if (op == "finish") v.call(v.attribute(ctx, "finish"), std::vector<Value>{});
        else if (op == "loop") {
            v.then_call(v.attribute(v.call(v.attribute(ctx, "getUpdateContext"), std::vector<Value>{}), "enterEventLoop"), std::vector<Value>{}, {});
            return ret;
        } else if (op == "leave") v.call(v.attribute(v.call(v.attribute(ctx, "getUpdateContext"), std::vector<Value>{}), "leaveEventLoop"), std::vector<Value>{});
        else if (op == "focus") {
            const W w = at(arg);
            if (w && w->page()) rt.set_focus(*w->page(), w);
        } else if (op == "queue") {
            const auto parts = split(arg, ':');
            if (const W w = at(parts[0])) rt.queue_call(*w, parts[1], {});
        } else if (op == "key") {
            if (const auto k = menu::key_by_name(arg)) rt.key(*k);
        } else if (op == "take") {
            if (const auto k = menu::key_by_name(arg)) hlog->push_back("took " + std::to_string(rt.take_key(*k)));
        } else if (op == "flush") v.call(v.attribute(ctx, "flushKeyEvent"), std::vector<Value>{});
        else if (op == "transition") v.call(v.attribute(ctx, "getCurrentPage"), std::vector<Value>{});
        else if (op == "ctxsync") {
            v.then_call(v.attribute(ctx, "sync"), arg.empty() ? std::vector<Value>{} : std::vector<Value>{Value::number(std::strtof(arg.c_str(), nullptr))}, {});
            return ret;
        } else if (op == "wremove") v.call(v.attribute(g_objs->at(arg), "remove"), std::vector<Value>{});
        else if (op == "wappend") v.call(v.attribute(g_objs->at(arg), "append"), std::vector<Value>{});
    }
    return ret;
}

int main() {
    const Bytes layout_text = read_file(std::getenv("GT4_RT_LAYOUT"));
    const Bytes script_text = read_file(std::getenv("GT4_RT_SCRIPT"));
    for (int mode = 0; mode < 2; ++mode) {
        // In Prologue mode the reader has the Prologue's config script and not the retail's (Runtime::is_prologue).
        menu::Runtime rt([mode](const std::string& name) -> std::optional<Bytes> {
            if (mode == 1 && name == "config/config-prologue.adc") return Bytes{1, 2, 3};
            return std::nullopt;
        });
        script::Vm& vm = rt.vm();
        const auto mod = std::make_shared<script::Module>();
        mod->name = "menu";
        menu::install_actor_natives(rt, *mod);
        std::map<std::string, Value> objs;
        g_objs = &objs;
        bool ready = true, shown = true;
        rt.transition_ready = [&ready] { return ready; };
        rt.transition_shown = [&shown] { return shown; };
        const W project = rt.start_layout(menu::parse_layout(layout_text));
        Finder at = [&](const std::string& path) -> W {
            W cur = project;
            for (const std::string& part : split(path, '/')) {
                if (!cur) break;
                cur = cur->child(part);
            }
            return cur;
        };
        auto hlog = std::make_shared<std::vector<std::string>>();
        size_t logged = 0, handled = 0;
        auto report = [&](const std::string& head) {
            std::printf("> %s\n", head.c_str());
            const auto& log = rt.log();
            for (; logged < log.size(); ++logged) std::printf("  log %s\n", log[logged].c_str());
            for (; handled < hlog->size(); ++handled) std::printf("  h %s\n", (*hlog)[handled].c_str());
            std::string pages;
            for (const auto& p : rt.open_pages()) pages += p->name + " ";
            std::string st;
            state(project, st);
            std::printf("  pages [%s] focus %s idle %d finished %d frame %llu repeat %d pad %x wanted '%s' state=%016llx\n", pages.c_str(),
                        rt.focused() ? path_of(rt.focused()).c_str() : "-", rt.idle(), rt.finished(), (unsigned long long)rt.frame(), rt.key_repeated(), rt.pad().buttons,
                        rt.wanted_project().c_str(), (unsigned long long)fnv(st));
            char b[64];
            std::snprintf(b, sizeof b, "  motion %llu cover %a", (unsigned long long)rt.motion_frame(), double(rt.fade_cover()));
            std::printf("%s\n", b);
        };
        std::printf("== mode %d\n", mode);
        report("start");
        std::istringstream lines(std::string(script_text.begin(), script_text.end()));
        for (std::string line; std::getline(lines, line);) {
            if (line.empty() || line[0] == '#') continue;
            std::istringstream in(line);
            std::vector<std::string> t;
            for (std::string x; in >> x;) t.push_back(x);
            const std::string& cmd = t[0];
            try {
                if (cmd == "def") {
                    const W w = at(t[1]);
                    if (!w) throw std::runtime_error("no widget " + t[1]);
                    auto steps = std::make_shared<std::vector<std::string>>(t.begin() + 3, t.end());
                    const std::string name = t[1] + "." + t[2];
                    w->define(t[2], script::Vm::native(name, [&rt, steps, hlog, name, at](script::Vm& v, const Value&, script::Args a) {
                        std::string seen = name + "(" + std::to_string(a.size()) + ")";
                        for (const Value& x : a) {
                            seen += " " + x.to_string();
                            if (const auto o = x.as<menu::Object>(); o && !o->get("keysym").is_nil()) seen += "[" + o->get("keysym").to_string() + "]";
                        }
                        hlog->push_back("f" + std::to_string(rt.frame()) + " call " + seen);
                        return exec(rt, v, steps, 0, hlog, name, at);
                    }));
                } else if (cmd == "open") {
                    const W w = at(t[1]);
                    if (!w) throw std::runtime_error("no widget " + t[1]);
                    vm.call(vm.attribute(rt.context(), t.size() > 2 && t[2] == "push" ? "pushPage" : "startPage"), std::vector<Value>{menu::widget_value(w)});
                } else if (cmd == "close") {
                    vm.call(vm.attribute(rt.context(), "closePage"), t.size() > 1 ? std::vector<Value>{menu::widget_value(at(t[1]))} : std::vector<Value>{});
                } else if (cmd == "finish") {
                    vm.call(vm.attribute(rt.context(), "finish"), std::vector<Value>{});
                } else if (cmd == "focus") {
                    const W w = at(t[1]);
                    if (!w || !w->page()) throw std::runtime_error("no widget " + t[1]);
                    rt.set_focus(*w->page(), w);
                } else if (cmd == "key") {
                    const auto k = menu::key_by_name(t[1]);
                    if (!k) throw std::runtime_error("no key " + t[1]);
                    rt.key(*k, t.size() > 2 && t[2] == "repeat");
                } else if (cmd == "take") {
                    const auto k = menu::key_by_name(t[1]);
                    hlog->push_back("took " + std::to_string(rt.take_key(*k)));
                } else if (cmd == "pad") {
                    menu::Runtime::Pad p;
                    p.buttons = std::strtoul(t[1].c_str(), nullptr, 16);
                    if (t.size() > 2) p.sticks[0] = std::strtof(t[2].c_str(), nullptr);
                    rt.set_pad(p);
                } else if (cmd == "update") {
                    for (int n = std::atoi(t[1].c_str()); n > 0; --n) rt.update();
                } else if (cmd == "settle") {
                    hlog->push_back("settled " + std::to_string(rt.settle(t.size() > 1 ? std::atoi(t[1].c_str()) : 600)));
                } else if (cmd == "event") {
                    const W w = at(t[2]);
                    auto e = std::make_shared<menu::Object>(t[1]);
                    e->set("widget", menu::widget_value(w));
                    e->set("context", rt.context());
                    e->set("keysym", Value::integer(t.size() > 3 ? menu::keysym(*menu::key_by_name(t[3])) : 0));
                    rt.push_event(menu::object_value(e));
                } else if (cmd == "scripted") {
                    auto e = std::make_shared<menu::Object>("MScriptEvent");
                    e->set("context", rt.context());
                    e->set("module", menu::widget_value(at(t[1])));
                    e->set("function", Value::string(t[2]));
                    e->set("args", Value::array({Value::integer(7), Value::string("x")}));
                    rt.push_event(menu::object_value(e));
                } else if (cmd == "ctx") {
                    const Value ctx = rt.context();
                    vm.member(ctx, t[1].c_str())->set(vm, Value::integer(std::atoi(t[2].c_str())));
                } else if (cmd == "ready") {
                    ready = t[1] != "0";
                } else if (cmd == "shown") {
                    shown = t[1] != "0";
                } else if (cmd == "prop") {
                    // prop <widget> <name> <type> <value>: a layout property of the widget, replaced when it has one
                    const W w = at(t[1]);
                    if (!w) throw std::runtime_error("no widget " + t[1]);
                    auto& props = w->data.properties;
                    props.erase(std::remove_if(props.begin(), props.end(), [&](const menu::Property& p) { return p.name == t[2]; }), props.end());
                    menu::Property p;
                    p.name = t[2], p.type = t[3], p.values = {t[4] == "-" ? std::string() : t[4]};
                    props.push_back(p);
                } else if (cmd == "unfocus") {
                    const W w = at(t[1]);
                    if (!w) throw std::runtime_error("no widget " + t[1]);
                    rt.set_focus(*w, nullptr);
                } else if (cmd == "defval") {
                    const W w = at(t[1]);
                    if (!w) throw std::runtime_error("no widget " + t[1]);
                    w->define(t[2], Value::integer(std::atoi(t[3].c_str())));
                } else if (cmd == "ctxf") {
                    vm.member(rt.context(), t[1].c_str())->set(vm, Value::number(std::strtof(t[2].c_str(), nullptr)));
                } else if (cmd == "make" || cmd == "call" || cmd == "callctx" || cmd == "setctx" || cmd == "attach") {
                    auto arg = [&](const std::string& x) -> Value {
                        if (x == "nil") return Value{};
                        if (x[0] == '@') return menu::widget_value(at(x.substr(1)));
                        if (x[0] == '$') return objs.at(x.substr(1));
                        char* end = nullptr;
                        const double d = std::strtod(x.c_str(), &end);
                        if (end && *end == 0 && !x.empty()) return x.find_first_of(".e") == std::string::npos ? Value::integer(int(d)) : Value::number(float(d));
                        return Value::string(x);
                    };
                    if (cmd == "make") {
                        std::vector<Value> args;
                        for (size_t i = 3; i < t.size(); ++i) args.push_back(arg(t[i]));
                        objs[t[1]] = vm.call(mod->find(t[2])->value, args);
                        hlog->push_back("made " + t[1] + " " + objs[t[1]].to_string());
                    } else if (cmd == "call" || cmd == "callctx") {
                        std::vector<Value> args;
                        for (size_t i = cmd == "call" ? 3 : 2; i < t.size(); ++i) args.push_back(arg(t[i]));
                        const Value of = cmd == "call" ? objs.at(t[1]) : rt.context();
                        hlog->push_back(t[cmd == "call" ? 2 : 1] + " => " + vm.call(vm.attribute(of, t[cmd == "call" ? 2 : 1].c_str()), args).to_string());
                    } else if (cmd == "setctx") {
                        vm.member(rt.context(), t[1].c_str())->set(vm, arg(t[2]));
                    } else {
                        const W w = at(t[2]);
                        if (!w) throw std::runtime_error("no widget " + t[2]);
                        menu::attach_actor(*w, objs.at(t[1]));
                    }
                } else if (cmd == "watch") {
                    // watch <id> <widget> <function> <interval>: an MScriptWatcher of the function, appended
                    const W w = at(t[2]);
                    if (!w) throw std::runtime_error("no widget " + t[2]);
                    objs[t[1]] = vm.call(mod->find("MScriptWatcher")->value, std::vector<Value>{rt.context(), vm.attribute(menu::widget_value(w), t[3])});
                    vm.member(objs.at(t[1]), "interval")->set(vm, Value::integer(std::atoi(t[4].c_str())));
                    vm.call(vm.attribute(objs.at(t[1]), "append"), std::vector<Value>{});
                } else if (cmd == "wremove") {
                    vm.call(vm.attribute(objs.at(t[1]), "remove"), std::vector<Value>{});
                } else if (cmd == "wappend") {
                    vm.call(vm.attribute(objs.at(t[1]), "append"), std::vector<Value>{});
                } else if (cmd == "ask") {
                    const Value v = vm.attribute(rt.context(), t[1].c_str());
                    hlog->push_back("ask " + t[1] + " = " + v.to_string());
                } else {
                    throw std::runtime_error("unknown command " + cmd);
                }
                report(line);
            } catch (const std::exception& e) {
                report(line + " => ERR " + e.what());
            }
        }
    }
}
