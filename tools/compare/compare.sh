#!/usr/bin/env bash
# Runs the same work on GT4 Revisited's C++ code and on this crate's, and compares what each leaves:
#   - every readable script's top level (status, instructions run, stand-in uses, the whole state of the interpreter, errors);
#   - the rectangle of every widget after packing each page of four projects (retail rules);
#   - the live widgets of those pages: every attribute a script can read, after building, packing, resizing, copying, appending
#     and renaming;
#   - the actors, transitions and watchers, driven by a script of commands (what each answers, the page after it);
#   - every member the classes register, called on every widget of those pages (what it answers and the state after);
#   - the select boxes' layout, the focus search (candidates, first focus) and the visible conditions on those pages;
#   - the menu runtime: pages, the focus, keys and the pad, the event thread's waits and loops, watchers, the context's natives.
#
#   tools/compare/compare.sh <disc.iso> <GT4-revisited folder, already built with cmake/ninja in build/>
#
# Needs a C++ compiler. Writes into $TMPDIR (or /tmp): cpp/ and rs/ hold one text dump per script.
set -euo pipefail

iso=${1:?usage: compare.sh <disc.iso> <GT4-revisited folder>}
cxx=${2:?usage: compare.sh <disc.iso> <GT4-revisited folder>}
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
work=${TMPDIR:-/tmp}/gt4rs-compare
rm -rf "$work"; mkdir -p "$work/cpp" "$work/rs"

# 1. The C++ probe, linked against the C++ project's own build.
b="$cxx/build"
libs=("$b"/libgt4r_engine.a "$b"/libgt3r_engine.a /usr/lib/libSDL3.so /usr/lib/libz.so
      "$b"/_deps/libchdr-build/libchdr-static.a "$b"/_deps/libchdr-build/deps/lzma-*/libchdr-lzma.a
      "$b"/_deps/libchdr-build/deps/miniz-*/libminiz.a "$b"/_deps/libchdr-build/deps/zstd-*/libzstd.a "$b"/libspeexdec.a)
c++ -O2 -std=c++20 -DNDEBUG -DGT3R_GLES=1 -I"$cxx/src" -I"$cxx/engine/gt3r/src" -I"$b/generated" \
    -I"$b/_deps/libchdr-src/include" "$here/probe.cpp" -o "$work/probe_cpp" "${libs[@]}" -lm
"$work/probe_cpp" "$iso" "$work/cpp" > "$work/cpp.tsv" 2> /dev/null

# 2. The same on this crate.
(cd "$root" && cargo build --release --example script_dump 2> /dev/null)
"$root/target/release/examples/script_dump" "$iso" "$work/rs" > "$work/rs.tsv"

# 3. Layout packing: every widget's rectangle after packing each page of four projects (retail rules, as the C++ port).
c++ -O2 -std=c++20 -DNDEBUG -DGT3R_GLES=1 -I"$cxx/src" -I"$cxx/engine/gt3r/src" -I"$b/generated" \
    -I"$b/_deps/libchdr-src/include" "$here/probe_packing.cpp" -o "$work/probe_packing" "${libs[@]}" -lm
"$work/probe_packing" "$iso" > "$work/pack_cpp.tsv" 2> /dev/null
(cd "$root" && cargo build --release --example packing_dump 2> /dev/null)
"$root/target/release/examples/packing_dump" "$iso" > "$work/pack_rs.tsv"

# 4. Live widgets: build, read, pack, resize, copy, append and rename every page of four projects.
c++ -O2 -std=c++20 -DNDEBUG -DGT3R_GLES=1 -I"$cxx/src" -I"$cxx/engine/gt3r/src" -I"$b/generated" \
    -I"$b/_deps/libchdr-src/include" "$here/probe_widgets.cpp" -o "$work/probe_widgets" "${libs[@]}" -lm
"$work/probe_widgets" "$iso" > "$work/w_cpp.txt" 2> /dev/null
(cd "$root" && cargo build --release --example widget_dump 2> /dev/null)
"$root/target/release/examples/widget_dump" "$iso" > "$work/w_rs.txt"

# 5. Widget classes: select boxes, the focus search and visible conditions on those pages.
c++ -O2 -std=c++20 -DNDEBUG -DGT3R_GLES=1 -I"$cxx/src" -I"$cxx/engine/gt3r/src" -I"$b/generated" \
    -I"$b/_deps/libchdr-src/include" "$here/probe_classes.cpp" -o "$work/probe_classes" "${libs[@]}" -lm
"$work/probe_classes" "$iso" > "$work/c_cpp.txt" 2> /dev/null
(cd "$root" && cargo build --release --example class_dump 2> /dev/null)
"$root/target/release/examples/class_dump" "$iso" > "$work/c_rs.txt"

# 6. Keys and frames: the classes driven by keys over three pictures each, on the widgets of those pages and on a page made for it
#    (tools/compare/synthetic.mproject: select boxes with rows, a scroll box and a scroll window with their clip and space).
c++ -O2 -std=c++20 -DNDEBUG -DGT3R_GLES=1 -I"$cxx/src" -I"$cxx/engine/gt3r/src" -I"$b/generated" \
    -I"$b/_deps/libchdr-src/include" "$here/probe_keys.cpp" -o "$work/probe_keys" "${libs[@]}" -lm
export GT4_SYNTHETIC="$here/synthetic.mproject"
"$work/probe_keys" "$iso" > "$work/k_cpp.txt" 2> /dev/null
(cd "$root" && cargo build --release --example key_dump 2> /dev/null)
"$root/target/release/examples/key_dump" "$iso" > "$work/k_rs.txt" 2> /dev/null

# 7. Members: every name the classes register, called on every widget of those pages and on the made page: what each answers (read,
#    write, call with five sets of arguments) and a digest of the widget and the page after it.
c++ -O2 -std=c++20 -DNDEBUG -DGT3R_GLES=1 -I"$cxx/src" -I"$cxx/engine/gt3r/src" -I"$b/generated" \
    -I"$b/_deps/libchdr-src/include" "$here/probe_members.cpp" -o "$work/probe_members" "${libs[@]}" -lm
export GT4_NAMES="$here/member_names.txt"
"$work/probe_members" "$iso" > "$work/m_cpp.txt" 2> /dev/null
(cd "$root" && cargo build --release --example member_dump 2> /dev/null)
"$root/target/release/examples/member_dump" "$iso" > "$work/m_rs.txt" 2> /dev/null

# 8. Actors, transitions, watchers: tools/compare/actor_script.txt drives them on a page made for it (actors.mproject), as the retail
#    game and as Prologue: what each command answers, the page after it, every picture of a transition.
c++ -O2 -std=c++20 -DNDEBUG -DGT3R_GLES=1 -I"$cxx/src" -I"$cxx/engine/gt3r/src" -I"$b/generated" \
    -I"$b/_deps/libchdr-src/include" "$here/probe_actors.cpp" -o "$work/probe_actors" "${libs[@]}" -lm
export GT4_ACTORS_LAYOUT="$here/actors.mproject" GT4_ACTORS_SCRIPT="$here/actor_script.txt"
"$work/probe_actors" > "$work/a_cpp.txt" 2> /dev/null
(cd "$root" && cargo build --release --example actor_dump 2> /dev/null)
"$root/target/release/examples/actor_dump" > "$work/a_rs.txt" 2> /dev/null

# 9. The menu runtime: tools/compare/runtime_script.txt drives pages, the focus, keys, the pad, the event thread (waits, nested loops,
#    watchers) and the context's natives on synthetic.mproject, as the retail game and as Prologue: what the runtime logged, what
#    the handlers the script defined did, the pages, the focus and a digest of every widget after each command.
c++ -O2 -std=c++20 -DNDEBUG -DGT3R_GLES=1 -I"$cxx/src" -I"$cxx/engine/gt3r/src" -I"$b/generated" \
    -I"$b/_deps/libchdr-src/include" "$here/probe_runtime.cpp" -o "$work/probe_runtime" "${libs[@]}" -lm
export GT4_RT_LAYOUT="$here/synthetic.mproject" GT4_RT_SCRIPT="$here/runtime_script.txt"
"$work/probe_runtime" > "$work/r_cpp.txt" 2> /dev/null
(cd "$root" && cargo build --release --example runtime_dump 2> /dev/null)
"$root/target/release/examples/runtime_dump" > "$work/r_rs.txt" 2> /dev/null

# 10. Compare.
status=0
total=$(wc -l < "$work/cpp.tsv")
if cmp -s "$work/cpp.tsv" "$work/rs.tsv" && diff -rq "$work/cpp" "$work/rs" > /dev/null; then
    echo "scripts:  identical: $total scripts, every column and every state dump"
else
    echo "scripts:  DIFFERENT. Scripts that differ:"
    diff "$work/cpp.tsv" "$work/rs.tsv" | grep '^[<>]' | cut -f1,2 | sort -u | head -40
    echo "(dumps in $work/cpp and $work/rs: diff -r)"
    status=1
fi
widgets=$(wc -l < "$work/pack_cpp.tsv")
if cmp -s "$work/pack_cpp.tsv" "$work/pack_rs.tsv"; then
    echo "packing:  identical: $widgets widgets, every rectangle to the bit"
else
    echo "packing:  DIFFERENT. First widgets that differ:"
    diff "$work/pack_cpp.tsv" "$work/pack_rs.tsv" | grep '^[<>]' | head -10
    status=1
fi
lines=$(wc -l < "$work/w_cpp.txt")
if cmp -s "$work/w_cpp.txt" "$work/w_rs.txt"; then
    echo "widgets:  identical: $lines lines of attributes and tree operations"
else
    echo "widgets:  DIFFERENT. First lines that differ:"
    diff "$work/w_cpp.txt" "$work/w_rs.txt" | grep '^[<>]' | head -10
    status=1
fi
lines=$(wc -l < "$work/c_cpp.txt")
if cmp -s "$work/c_cpp.txt" "$work/c_rs.txt"; then
    echo "classes:  identical: $lines lines of select boxes, focus candidates and visible conditions"
else
    echo "classes:  DIFFERENT. First lines that differ:"
    diff "$work/c_cpp.txt" "$work/c_rs.txt" | grep '^[<>]' | head -10 | cut -c1-300
    status=1
fi
steps=$(wc -l < "$work/k_cpp.txt")
if cmp -s "$work/k_cpp.txt" "$work/k_rs.txt"; then
    echo "keys:     identical: $steps steps (every property of every widget, the sounds, the key's answer)"
else
    echo "keys:     DIFFERENT. First steps that differ:"
    diff "$work/k_cpp.txt" "$work/k_rs.txt" | grep '^[<>]' | head -10 | cut -c1-300
    status=1
fi
lines=$(wc -l < "$work/m_cpp.txt")
if cmp -s "$work/m_cpp.txt" "$work/m_rs.txt"; then
    echo "members:  identical: $lines lines (every member of every class, what it answers and the state after it)"
else
    echo "members:  DIFFERENT. First lines that differ:"
    diff "$work/m_cpp.txt" "$work/m_rs.txt" | grep '^[<>]' | head -10 | cut -c1-300
    status=1
fi
lines=$(wc -l < "$work/a_cpp.txt")
if cmp -s "$work/a_cpp.txt" "$work/a_rs.txt"; then
    echo "actors:   identical: $lines lines (every actor, transition and watcher: what each command answers, the page after it)"
else
    echo "actors:   DIFFERENT. First lines that differ:"
    diff "$work/a_cpp.txt" "$work/a_rs.txt" | grep '^[<>]' | head -10 | cut -c1-300
    status=1
fi
lines=$(wc -l < "$work/r_cpp.txt")
if cmp -s "$work/r_cpp.txt" "$work/r_rs.txt"; then
    echo "runtime:  identical: $lines lines (pages, focus, keys, the pad, the event thread, watchers, the context's natives)"
else
    echo "runtime:  DIFFERENT. First lines that differ:"
    diff "$work/r_cpp.txt" "$work/r_rs.txt" | grep '^[<>]' | head -10 | cut -c1-300
    status=1
fi
exit $status
