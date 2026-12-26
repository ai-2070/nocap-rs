#!/usr/bin/env bash
# Prove things about Net's capability-part receiver with Verus.
#   verus.sh setup     fetch Verus and the pinned Net, apply verus/*.patch
#   verus.sh prove     `cargo nocap check` on the functions in $PROVED
#   verus.sh tool      test `cargo nocap check` itself with the real Verus
#   verus.sh mutants   break the proved code in known ways; the proof must fail
#   verus.sh read      which of the receiver's functions does Verus read?
#   verus.sh same      Net's own tests and nocap's laws on the patched receiver
# Run from the repository root, on Linux or in Git Bash. Net's repository is only read.
set -euo pipefail
root=$PWD
WORK=${WORK:-$root/target/verus}
crates=$WORK/net/net/crates/net
# Everything `receive` runs, the other methods that change a receiver, and the checks of the
# decoder.
PROVED="receive receive_inner expire_partials evict_stream start_era apply_record apply_slice refuse_record touch
  update_completeness supersede_partials remove_partial drop_partial partial_count new lapsed insert_entry remove_entry
  is_stale compute_complete get set arrive clear is_full contains clamp_expiry unix_secs eq tick forget_peer forget_origin with_interest take_events
  header.decode header.validate header.slice_count_for header.offset header.data_len header.read"
# What those use without a proof of its body. `prove` keeps every other function out of the proof.
ASSUMED="default header.read_header header.is_refresh record.decode_exact record.entry_key record.decode_records"
pin() { sed -n "s/^$1 = \"\(.*\)\"/\1/p" "$root/pins.toml"; }
case $(uname -s) in Linux) os=x86-linux exe= ;; *) os=x86-win exe=.exe ;; esac
RUSTUP_TOOLCHAIN=$(pin verus_rust); export RUSTUP_TOOLCHAIN
native() { if command -v cygpath > /dev/null; then cygpath -m "$1"; else echo "$1"; fi; }
py() { if command -v python3 > /dev/null && python3 -c '' 2> /dev/null; then python3 -I "$@"; else python -I "$@"; fi; }

setup() {
  mkdir -p "$WORK/libs"
  local v zip=$WORK/verus.zip; v=$(pin verus)
  if [ ! -x "$WORK/verus-$os/verus$exe" ]; then
    curl -sSfL -o "$zip" "https://github.com/verus-lang/verus/releases/download/release/$v/verus-$v-$os.zip"
    echo "$(pin "verus_sha256_${os/-/_}")  $zip" | sha256sum -c --quiet
    unzip -q -o "$zip" -d "$WORK"; rm "$zip"
  fi
  rm -rf "$WORK/net" "$WORK/alone"
  git init -q "$WORK/net"
  git -C "$WORK/net" fetch -q --depth 1 --filter=blob:none https://github.com/ai-2070/net "$(pin net)"
  git -C "$WORK/net" -c core.autocrlf=false sparse-checkout set net/crates/net/wire
  git -C "$WORK/net" -c core.autocrlf=false checkout -q FETCH_HEAD
  # The module alone, as a crate of its own.
  mkdir -p "$WORK/alone"; cp -r "$crates/wire/src/cap_part" "$WORK/alone/"; rm "$WORK"/alone/cap_part/*tests.rs
  patch -s -p1 -d "$WORK/alone" < "$root/verus/annotate.patch"
  patch -s -p1 -d "$WORK/alone" < "$root/verus/alone.patch"
  cp "$root"/verus/{lib,models,lemmas,counter,fencing}.rs "$WORK/alone/"
  CARGO_TARGET_DIR=$WORK/deps cargo build -q --locked --manifest-path "$root/verus/deps/Cargo.toml"
  rm -f "$WORK"/libs/*
  find "$WORK/deps" -type f \( -name '*.rlib' -o -name '*.rmeta' \) ! -name 'libdeps*' ! -name metadata.rmeta -exec cp {} "$WORK/libs/" \;
}

# run NAME SRC FUNCTION...: verify FUNCTIONs, assuming the body of every other; log in $WORK/log
run() {
  local name=$1 src=$2 dir=$WORK/run/$1 libs c ex=() code=0; shift 2
  rm -rf "$dir"; mkdir -p "$dir" "$WORK/log"; cp -r "$src/." "$dir/"
  py "$(native "$root/verus/only.py")" "$(native "$dir")" "$@"
  libs=$(native "$WORK/libs")
  for c in bytes blake2; do ex+=(--extern "$c=$(ls "$libs"/lib$c-*.rlib | head -1)"); done
  (cd "$dir" && timeout 100 "$WORK/verus-$os/verus$exe" lib.rs --crate-type lib --crate-name cap --edition 2021 \
    "${ex[@]}" -L "dependency=$libs" --no-external-by-default --multiple-errors 20) > "$WORK/log/$name.log" 2>&1 || code=$?
  rm -rf "$dir"; return $code
}
result() { grep -oE '[0-9]+ verified, [0-9]+ errors' "$WORK/log/$1.log" || echo "not read"; }
# Its own tests, on small crates with known verdicts.
tool() {
  NOCAP_VERUS_DIR=$(native "$WORK/verus-$os") cargo test -p cargo-nocap --test check -- --include-ignored
}
prove() {
  local dir=$WORK/check
  rm -rf "$dir"; mkdir -p "$dir"; cp "$root"/verus/package/Cargo.{toml,lock} "$dir/"; cp -r "$WORK/alone" "$dir/src"
  py "$(native "$root/verus/only.py")" "$(native "$dir/src")" $PROVED --assume $ASSUMED
  cargo build -q -p cargo-nocap --target-dir "$WORK/nocap"
  NOCAP_VERUS_DIR=$(native "$WORK/verus-$os") CARGO_TARGET_DIR=$WORK/check-target "$WORK/nocap/debug/cargo-nocap$exe" \
    nocap check --manifest-path "$(native "$dir/Cargo.toml")" --locked "$@" -- --no-external-by-default --multiple-errors 20
}

# name | functions to verify | sed expression on the receiver, the decoder and the theorem.
# The theorem in fencing.rs is verified every time.
mutations() {
  cat <<'LIST'
stale-records-apply|apply_record|s/if state.is_stale(&key, version) {/if false {/
stale-off-by-one|is_stale|s/{ (e.era, e.revision) >= version }/{ (e.era, e.revision) > version }/
bytes-not-counted|insert_entry|s/self.held_bytes -= old.body.len();/{}/
no-byte-cap|apply_record|s/if over_count || over_bytes {/if over_count {/
wrong-version|apply_record|s/^                    revision,$/                    revision: 0,/
no-fence|receive_inner|s/if !lapsed {/if false {/
lapse-ignores-entries|lapsed|s/&& entries.all(/\&\& true || entries.all(/
older-era-ignored|receive_inner|s/if header.era < era => {/if header.era + 1 < era => {/
older-era-keeps-entries|start_era|s/^        if lower {/        if false {/
sweep-takes-current-era|update_completeness|s/x.1.era < era })/x.1.era <= era })/
sweep-not-recorded|update_completeness|s/state.swept = true;/state.swept = false;/
refresh-renews-version|receive_inner|s/entry.expiry = entry.expiry.max(expiry);/entry.revision = header.revision;/
part-counted-twice|set|s/(1 << (i % 64)) == 0 {/(1 << (i % 64)) != 1 {/
evicted-partials-stay|evict_stream|s/^            self.remove_partial(id);/            {}/
slices-of-any-count|receive_inner|s/if p.slice_count != framing.slice_count/if false/
tick-drops-stream-in-use|tick|s/&& !self.partials.keys().any(/\&\& self.partials.keys().any(/
forgotten-partials-stay|forget_origin|s/^            self.remove_partial(id);/            {}/
part-number-unchecked|header.decode|s/ || header.part_number >= header.part_count//
slice-index-unchecked|header.validate|s/if self.slice_index >= self.slice_count/if false/
theorem-without-lapse|unix_secs|s/==> !(#.trigger. calls.i.).reopens(states.i., s)$/==> (#[trigger] calls[i]) == calls[i]/
theorem-too-strong|unix_secs|s/version_of(k).0 >= b.streams/version_of(k).0 > b.streams/
LIST
}
mutant() {
  local name=$1 what=$2 edit=$3 dir=$WORK/mutant-$1 r
  rm -rf "$dir"; cp -r "$WORK/alone" "$dir"; sed -i "$edit" "$dir"/{fencing,cap_part/receiver,cap_part/header}.rs
  if diff -rq "$dir" "$WORK/alone" > /dev/null; then echo "NOT APPLIED  $name"; return 1; fi
  run "mutant-$name" "$dir" $what || true; r=$(result "mutant-$name"); rm -rf "$dir"
  if [[ $r == "not read" || $r == *", 0 errors" ]]; then echo "MISSED       $name ($r)"; return 1; fi
  echo "caught       $name ($r)"
}
mutants() {
  mutations | tr '\n' '\0' | xargs -0 -P 4 -I{} bash -c 'IFS="|" read -r name what edit <<< "$1"; bash "$0" mutant "$name" "$what" "$edit"' "$root/scripts/verus.sh" {}
}

read_one() { run "read-$1" "$WORK/alone" "$1" || true; echo "$1: $(result "read-$1")"; }
read() {
  local all=$WORK/read.txt jobs; jobs=$(nproc); [ "$jobs" -le 6 ] || jobs=6
  grep -oE '^ *(pub(\([^)]*\))? )?(const )?fn [a-z_]+' "$crates/wire/src/cap_part/receiver.rs" | awk '{print $NF}' | sort -u |
    xargs -P "$jobs" -I{} bash "$root/scripts/verus.sh" read_one {} | sort > "$all"
  echo "read $(grep -vc 'not read' "$all") of $(wc -l < "$all") functions; not read: $(sed -n 's/: not read//p' "$all" | tr '\n' ' ')"
}

same() {
  local src=$crates/wire/src
  printf '[workspace]\nmembers = ["wire"]\nresolver = "2"\n[workspace.package]\nversion = "0.50.0"\nrust-version = "1.100"\n' > "$crates/Cargo.toml"
  rm -f "$crates/rust-toolchain.toml"
  if ! grep -q '^vstd = ' "$crates/wire/Cargo.toml"; then
    patch -s -p1 -d "$src" < "$root/verus/annotate.patch"
    cp "$root"/verus/{models,lemmas,counter}.rs "$src/"; cp "$root/net/receiver_laws.rs" "$src/cap_part/"
    sed -i "s|^\[dependencies\]\$|&\nvstd = \"=$(pin vstd)\"|; s|^\[dev-dependencies\]\$|&\nnocap = { path = \"$(native "$root/crates/nocap")\", features = [\"std\"] }|" "$crates/wire/Cargo.toml"
    sed -i 's/^#!\[deny(missing_docs)\]$/#![allow(missing_docs, unexpected_cfgs)]/' "$src/lib.rs"
    printf '#[cfg(verus_only)]\nmod models;\n#[cfg(verus_only)]\nmod lemmas;\nmod counter;\n' >> "$src/lib.rs"
    printf '\n#[cfg(test)]\n#[path = "receiver_laws.rs"]\nmod laws;\n' >> "$src/cap_part/receiver.rs"
  fi
  cargo build -q -p cargo-nocap --target-dir "$WORK/nocap"
  export CARGO_TARGET_DIR=$WORK/target
  cargo test -q --manifest-path "$crates/wire/Cargo.toml" --lib cap_part -- --skip laws::
  "$WORK/nocap/debug/cargo-nocap$exe" nocap test --manifest-path "$crates/wire/Cargo.toml" --lib
}

"$@"
