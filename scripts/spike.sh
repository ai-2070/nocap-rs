#!/usr/bin/env bash
# Translate modules of Net's wire crate with Charon and Aeneas and record what
# they say. A failure of either tool is a result, not a script error.
#   spike.sh setup               fetch the pinned tools and Net into $WORK
#   spike.sh run <name> <item> [charon options]   translate the items at <item>
#   spike.sh probe               translate each receiver method on its own, from a
#                                copy of Net with a few equivalent edits
# Runs on Linux from the repo root. $WORK (about 4 GB) may be a tmpfs, $OUT
# receives the logs and the generated Lean.
set -euo pipefail
root=$PWD
WORK=${WORK:-$root/target/spike/work} OUT=${OUT:-$root/target/spike/out}
export RUSTUP_HOME=$WORK/rustup CARGO_HOME=$WORK/cargo PATH=$WORK/aeneas:$PATH
wire=$WORK/net/net/crates/net/wire
# The hash: BLAKE2's generic plumbing cannot be translated, and a proof should
# hold for any hash function.
opaque=(--opaque 'crate::cap_part::record::_::derive')
pin() { sed -n "s/^$1 = \"\(.*\)\"/\1/p" "$root/pins.toml"; }

setup() {
  mkdir -p "$WORK/aeneas" "$OUT"
  local pids=() p
  # The Lean library is not needed to translate.
  ( curl -sSfL -o "$WORK/aeneas.tar.gz" "https://github.com/AeneasVerif/aeneas/releases/download/$(pin aeneas)/aeneas-linux-x86_64.tar.gz"
    echo "$(pin aeneas_sha256)  $WORK/aeneas.tar.gz" | sha256sum -c -
    tar -xzf "$WORK/aeneas.tar.gz" -C "$WORK/aeneas" --exclude=backends
    rm "$WORK/aeneas.tar.gz" ) & pids+=($!)
  rustup toolchain install "$(pin rust)" --profile minimal --no-self-update -c rustc-dev -c llvm-tools -c rust-src & pids+=($!)
  ( git init -q "$WORK/net"
    git -C "$WORK/net" fetch -q --depth 1 --filter=blob:none https://github.com/ai-2070/net "$(pin net)"
    git -C "$WORK/net" sparse-checkout set net/crates/net/wire
    git -C "$WORK/net" checkout -q FETCH_HEAD
    # Only the wire crate, so that cargo does not ask for the other members.
    cd "$WORK/net/net/crates/net" && rm -f rust-toolchain.toml
    printf '[workspace]\nmembers = ["wire"]\nresolver = "2"\n[workspace.package]\nversion = "0.50.0"\nrust-version = "1.100"\n' > Cargo.toml
  ) & pids+=($!)
  for p in "${pids[@]}"; do wait "$p"; done
  charon cargo --help > "$OUT/charon-help.txt" 2>&1 || true
  aeneas -help > "$OUT/aeneas-help.txt" 2>&1 || true
  (cd "$wire" && cargo "+$(pin rust)" fetch -q)
}

run() {
  local name=$1 item=$2 out=$OUT/$1 llbc=$WORK/$1.llbc; shift 2
  rm -rf "$out"; mkdir -p "$out"
  cd "$wire"
  set +e
  CARGO_TARGET_DIR=$WORK/target-$name charon cargo --preset=aeneas --start-from "$item" --dest-file "$llbc" "${opaque[@]}" "$@" > "$out/charon.log" 2>&1
  echo "charon exit $?" > "$out/summary.txt"
  if [ -f "$llbc" ]; then
    aeneas -backend lean -split-files -dest "$out/lean" "$llbc" > "$out/aeneas.log" 2>&1
    echo "aeneas exit $?" >> "$out/summary.txt"
  fi
  {
    for log in charon aeneas; do
      [ -f "$out/$log.log" ] || continue
      echo "--- $log: distinct errors"
      sed 's/\x1b\[[0-9;]*m//g' "$out/$log.log" | grep -iE '^\[?error|Uncaught' | sort | uniq -c | sort -rn | head -40
    done
    echo "--- generated"; find "$out/lean" -name '*.lean' -exec wc -l {} + 2>/dev/null
    echo "--- axioms and sorries"; grep -rnE '^axiom|sorry' "$out/lean" 2>/dev/null | cut -c1-200 | head -150
  } >> "$out/summary.txt"
  return 0
}

# Equivalent spellings of what Aeneas cannot read at all: a method passed as a
# function value, and Iterator::copied.
edited_copy() {
  rm -rf "$WORK/edited"; cp -r "$WORK/net/net/crates/net" "$WORK/edited"
  local src=$WORK/edited/wire/src/cap_part
  sed -i -e 's/map_or(0, VecDeque::len)/map_or(0, |q| q.len())/' \
    -e 's/is_some_and(Bitmap::is_full)/is_some_and(|b| b.is_full())/' \
    -e 's/map(PartRange::len)/map(|r| r.len())/' \
    -e 's/\.copied()/.map(|x| *x)/' "$src/receiver.rs"
  sed -i 's/map_or(0, <\[u8\]>::len)/map_or(0, |b| b.len())/' "$src/record.rs"
}

probe_one() {
  local method=$1 out=$OUT/probe/$1 target=$WORK/target-probe-$1
  rm -rf "$out"; mkdir -p "$out"
  cd "$WORK/edited/wire"
  set +e
  CARGO_TARGET_DIR=$target charon cargo --preset=aeneas --start-from "crate::cap_part::receiver::_::$method" \
    --dest-file "$WORK/probe-$method.llbc" "${opaque[@]}" > "$out/charon.log" 2>&1
  timeout 120 aeneas -backend lean -split-files -no-progress-bar -dest "$out/lean" "$WORK/probe-$method.llbc" > "$out/aeneas.log" 2>&1
  local code=$?
  rm -rf "$target" "$WORK/probe-$method.llbc"
  printf '%-20s aeneas exit %s, functions without a body %s, external models %s\n' "$method" "$code" \
    "$(cat "$out"/lean/Funs.lean 2>/dev/null | grep -c '^  sorry')" \
    "$(cat "$out"/lean/*External_Template.lean 2>/dev/null | grep -c '^axiom')"
}

probe() {
  mkdir -p "$OUT/probe"
  edited_copy
  # Each one builds the crate: as many at a time as cores and memory allow.
  local jobs; jobs=$(nproc); [ "$jobs" -le 6 ] || jobs=6
  printf '%s\n' receive tick apply_record apply_slice start_era evict_stream supersede_partials \
    expire_partials drop_partial update_completeness refuse_record touch missing |
    xargs -P "$jobs" -I{} bash "$root/scripts/spike.sh" probe_one {} | sort | tee "$OUT/probe/summary.txt"
}

"$@"
