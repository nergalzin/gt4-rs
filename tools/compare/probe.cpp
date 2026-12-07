// Probe: runs every readable script's top level on the C++ interpreter and dumps what it leaves, for comparison with gt4rs.
#include "gt4r/disc/disc.h"
#include "gt4r/script/adc.h"
#include "gt4r/script/vm.h"
#include <algorithm>
#include <bit>
#include <cstdio>
#include <fstream>
#include <set>
using namespace gt4r;
using namespace gt4r::script;

static std::string esc(const std::string& s) {
    std::string o;
    for (unsigned char c : s) {
        if (c >= 32 && c < 127 && c != '\\') o += char(c);
        else { char b[8]; std::snprintf(b, sizeof b, "\\x%02x", c); o += b; }
    }
    return o;
}
static std::string dump(const Value& v, int depth) {
    char b[40];
    switch (v.kind) {
    case Kind::Nil: return "nil";
    case Kind::Int: return "i:" + std::to_string(v.i);
    case Kind::Float: std::snprintf(b, sizeof b, "f:%08x", std::bit_cast<uint32_t>(v.f)); return b;
    case Kind::String: return "s:\"" + esc(v.as_string()) + "\"";
    case Kind::Array: {
        if (depth <= 0) return "[...]";
        std::string o = "[";
        for (const Value& x : *v.items()) o += dump(x, depth - 1) + ",";
        return o + "]";
    }
    case Kind::Object: {
        if (auto s = v.as<Stub>()) return "stub:" + s->path;
        if (auto in = v.as<Instance>()) {
            if (depth <= 0) return "obj:" + in->cls->path() + "{...}";
            std::string o = "obj:" + in->cls->path() + "{";
            for (auto& [k, c] : in->attributes) o += k + "=" + dump(c->value, depth - 1) + ";";
            return o + "}";
        }
        return "object";
    }
    case Kind::Module: return "mod:" + v.as<Module>()->path();
    case Kind::Function: return "fn:" + v.as<Function>()->name;
    default: return "ref";
    }
}
static void walk(const std::shared_ptr<Module>& m, std::set<Module*>& seen, std::string& out) {
    if (!seen.insert(m.get()).second) return;
    out += "# " + m->path() + (m->is_class ? " class" : " module") + (m->base ? " base=" + m->base->path() : "") + "\n";
    for (const auto& a : m->attributes) out += "  attribute " + a + "\n";
    for (auto& [k, c] : m->members) {
        out += "  " + k + " = " + dump(c->value, 4) + "\n";
    }
    for (auto& [k, c] : m->members)
        if (c->value.kind == Kind::Module)
            if (auto sub = c->value.as<Module>(); sub && sub->parent.lock() == m) walk(sub, seen, out);
}
static uint64_t fnv(const std::string& s) {
    uint64_t h = 1469598103934665603ull;
    for (unsigned char c : s) h = (h ^ c) * 1099511628211ull;
    return h;
}

int main(int argc, char** argv) {
    const std::unique_ptr<Disc> disc = Disc::open(argv[1]);
    const std::string outdir = argv[2];
    auto loader = [&](const std::string& n) -> std::optional<Bytes> {
        std::string path = n;
        while (!path.empty() && path[0] == '/') path.erase(0, 1);
        const gt3r::Volume::Entry* e = disc->volume().find(path + ".adc");
        if (!e) return std::nullopt;
        return disc->volume().read(*e);
    };
    std::vector<std::string> paths;
    for (const auto& e : disc->volume().entries())
        if (e.path.size() > 4 && e.path.compare(e.path.size() - 4, 4, ".adc") == 0 && Script::readable(Script::version_of(disc->volume().read(e)))) paths.push_back(e.path);
    std::sort(paths.begin(), paths.end());
    for (const std::string& p : paths) {
        Vm vm(loader);
        vm.stub_natives = true, vm.budget = 5'000'000;
        std::string err = "";
        bool ok = true;
        try { vm.require("/" + p.substr(0, p.size() - 4)); } catch (const ScriptError& e) { ok = false, err = e.what(); }
        std::string out;
        std::set<Module*> seen;
        walk(vm.root(), seen, out);
        std::string uses;
        u64 total = 0;
        for (auto& [k, n] : vm.stub_uses) uses += k + "=" + std::to_string(n) + "\n", total += n;
        std::string name = p;
        for (char& c : name) if (c == '/') c = '_';
        std::ofstream(outdir + "/" + name + ".txt") << out << "## stub uses\n" << uses << "## output\n" << [&] { std::string o; for (auto& l : vm.output) o += l + "\n"; return o; }();
        std::printf("%s\t%s\t%llu\t%llu\t%zu\t%zu\t%016llx\t%s\n", p.c_str(), ok ? "OK" : "ERR", (unsigned long long)vm.instructions, (unsigned long long)total, vm.stub_uses.size(), vm.output.size(), (unsigned long long)fnv(out + uses), err.c_str());
    }
}
