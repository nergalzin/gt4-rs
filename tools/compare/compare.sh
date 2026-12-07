#!/usr/bin/env bash
# Runs every readable script's top level on GT4 Revisited's C++ interpreter and on this crate's, and compares what each
# leaves (status, instructions run, stand-in uses, the whole state of the interpreter, error messages).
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

# 3. Compare.
total=$(wc -l < "$work/cpp.tsv")
if cmp -s "$work/cpp.tsv" "$work/rs.tsv" && diff -rq "$work/cpp" "$work/rs" > /dev/null; then
    echo "identical: $total scripts, every column and every state dump"
else
    echo "DIFFERENT. Scripts that differ:"
    diff "$work/cpp.tsv" "$work/rs.tsv" | grep '^[<>]' | cut -f1,2 | sort -u | head -40
    echo "(dumps in $work/cpp and $work/rs: diff -r)"
    exit 1
fi
