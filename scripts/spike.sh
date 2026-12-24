#!/usr/bin/env bash
# Translate one module of Net's wire crate with Charon and Aeneas and record
# what they say. A failure of either tool is a result, not a script error.
# usage: spike.sh <name> <item path>     (Linux; run from the repo root)
set -euo pipefail
name=$1 item=$2
root=$PWD
pin() { sed -n "s/^$1 = \"\(.*\)\"/\1/p" "$root/pins.toml"; }
work=$root/target/spike out=$root/target/spike/out/$name
mkdir -p "$work/aeneas" "$out"

curl -sSfL -o "$work/aeneas.tar.gz" \
  "https://github.com/AeneasVerif/aeneas/releases/download/$(pin aeneas)/aeneas-linux-x86_64.tar.gz" &
fetch=$!
rustup toolchain install "$(pin rust)" --profile minimal -c rustc-dev -c llvm-tools -c rust-src &
rust=$!
git init -q "$work/net"
git -C "$work/net" fetch -q --depth 1 https://github.com/ai-2070/net "$(pin net)"
git -C "$work/net" checkout -q FETCH_HEAD
wait $fetch; wait $rust
echo "$(pin aeneas_sha256)  $work/aeneas.tar.gz" | sha256sum -c -
# The Lean library is not needed to translate.
tar -xzf "$work/aeneas.tar.gz" -C "$work/aeneas" --exclude=backends
export PATH=$work/aeneas:$PATH

charon cargo --help > "$out/charon-help.txt" 2>&1 || true
aeneas -help > "$out/aeneas-help.txt" 2>&1 || true

cd "$work/net/net/crates/net/wire"
set +e
charon cargo --preset=aeneas --start-from "$item" --dest-file "$out/$name.llbc" > "$out/charon.log" 2>&1
echo "charon exit $?" | tee "$out/summary.txt"
if [ -f "$out/$name.llbc" ]; then
  aeneas -backend lean -split-files -dest "$out/lean" "$out/$name.llbc" > "$out/aeneas.log" 2>&1
  echo "aeneas exit $?" | tee -a "$out/summary.txt"
fi
{
  for log in charon aeneas; do
    [ -f "$out/$log.log" ] || continue
    echo "--- $log: distinct errors"
    sed 's/\x1b\[[0-9;]*m//g' "$out/$log.log" | grep -iE '^\[?error|^error|Uncaught' | sort | uniq -c | sort -rn | head -40
  done
  echo "--- generated"; find "$out/lean" -name '*.lean' -exec wc -l {} + 2>/dev/null
  echo "--- axioms and sorries"; grep -rnE '^axiom|sorry' "$out/lean" 2>/dev/null | cut -c1-200 | head -150
} | tee -a "$out/summary.txt"
rm -f "$out/$name.llbc"
