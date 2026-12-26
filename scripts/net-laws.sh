#!/usr/bin/env bash
# Run the laws in net/ against the pinned commit of Net.
#   net-laws.sh setup     check Net out into $WORK and add the laws
#   net-laws.sh test      cargo nocap test (options are passed on)
#   net-laws.sh mutants   break the receiver in known ways; a law must notice
# Run from the repository root. Net's repository is only read.
set -euo pipefail
root=$PWD
WORK=${WORK:-$root/target/net}
crates=$WORK/net/net/crates/net
pin() { sed -n "s/^$1 = \"\(.*\)\"/\1/p" "$root/pins.toml"; }

setup() {
  rm -rf "$WORK/net"; mkdir -p "$WORK"
  git init -q "$WORK/net"
  git -C "$WORK/net" fetch -q --depth 1 --filter=blob:none https://github.com/ai-2070/net "$(pin net)"
  git -C "$WORK/net" sparse-checkout set net/crates/net/wire
  git -C "$WORK/net" checkout -q FETCH_HEAD
  # Only the wire crate, so that cargo does not ask for the other members.
  rm "$crates/rust-toolchain.toml"
  printf '[workspace]\nmembers = ["wire"]\nresolver = "2"\n[workspace.package]\nversion = "0.50.0"\nrust-version = "1.100"\n' > "$crates/Cargo.toml"
  grep -q "^nocap = " "$crates/wire/Cargo.toml" ||   sed -i "s|^\[dev-dependencies\]\$|&\nnocap = { path = \"$root/crates/nocap\", features = [\"std\"] }|" "$crates/wire/Cargo.toml"
  cp "$root/net/receiver_laws.rs" "$crates/wire/src/cap_part/"
  printf '\n#[cfg(test)]\n#[path = "receiver_laws.rs"]\nmod laws;\n' >> "$crates/wire/src/cap_part/receiver.rs"
}

test() {
  cargo build -q -p cargo-nocap
  local bin=${CARGO_TARGET_DIR:-$root/target}/debug/cargo-nocap
  CARGO_TARGET_DIR=$WORK/target "$bin" nocap test --manifest-path "$crates/wire/Cargo.toml" --lib "$@"
}

# name | the law that must be refuted | sed expression on receiver.rs
mutations() {
  cat <<'LIST'
no-era-fence|an_older_era_is_fenced|s/if !lapsed {/if false {/
stale-records-apply|a_version_never_goes_back|s/if state.is_stale(&key, version) {/if false {/
partials-cross-revisions|only_whole_entries_are_held|/let id = PartialId {/,/};/s/^            revision,$/            revision: 0,/;s/ (id.era, id.revision) < version)/ false)/
no-stream-cap|receive_keeps_the_invariant|s/while self.streams.len() >= /while false \&\& self.streams.len() >= /
bytes-not-counted|receive_keeps_the_invariant|s/self.held_bytes -= old.body.len();/{}/
no-partial-cap|receive_keeps_the_invariant|s/while self.partial_count(peer) >= /while false \&\& self.partial_count(peer) >= /
expiry-off-by-one|a_tick_removes_what_has_expired|s/u64::from(e.expiry) <= secs)/u64::from(e.expiry) < secs)/
want-overflow|wants_name_what_is_missing|s/ranges.len() == MAX_WANT_RANGES || parts/parts/
LIST
}

mutant() {
  local name=$1 law=$2 edit=$3 dir=$WORK/mutant-$1 out
  rm -rf "$dir"; cp -a "$crates" "$dir"
  sed -i "$edit" "$dir/wire/src/cap_part/receiver.rs"
  if cmp -s "$dir/wire/src/cap_part/receiver.rs" "$crates/wire/src/cap_part/receiver.rs"; then
    echo "NOT APPLIED  $name"; return 1
  fi
  cp -a "$WORK/target" "$dir/target"
  out=$(CARGO_TARGET_DIR=$dir/target "$BIN" nocap test --manifest-path "$dir/wire/Cargo.toml" --lib 2> "$dir/err" || true)
  if grep -qE "^refuted +net_wire::cap_part::receiver::laws::$law " <<< "$out"; then
    echo "caught       $name by $law"
  else
    echo "MISSED       $name (expected $law)"; tail -5 "$dir/err"; grep -E '^(refuted|untested|ok|failed)' <<< "$out" || true
    return 1
  fi
  rm -rf "$dir"
}

mutants() {
  cargo build -q -p cargo-nocap
  export BIN=${CARGO_TARGET_DIR:-$root/target}/debug/cargo-nocap
  local jobs; jobs=$(nproc); [ "$jobs" -le 6 ] || jobs=6
  mutations | tr '\n' '\0' | xargs -0 -P "$jobs" -I{} bash -c '
    IFS="|" read -r name law edit <<< "$1"; bash "$0" mutant "$name" "$law" "$edit"' "$root/scripts/net-laws.sh" {}
}

"$@"
