"""only.py DIR FUNCTION... [--assume FUNCTION...]: verify these functions and no others.

The body of every other function is assumed. With --assume, only of those named there, and the
rest is kept out of the proof: Verus then refuses a proof that uses it.
NAME is a function of receiver.rs, FILE.NAME one of another file of the module.
"""
import pathlib
import re
import sys

root, names = pathlib.Path(sys.argv[1]), sys.argv[2:]
listed = "--assume" in names
at = names.index("--assume") if listed else len(names)
targets, assumed = set(names[:at]), set(names[at + 1:])
missing = targets | assumed
fn = re.compile(r"^(\s*)(pub(\([^)]*\))? )?(const )?fn (\w+)")
for name in ("header", "record", "repair", "receiver", "emit"):
    path = root / "cap_part" / f"{name}.rs"
    out = []
    for line in path.read_text(encoding="utf-8").split("\n"):
        m = fn.match(line)
        if m:
            function = m[5] if name == "receiver" else f"{name}.{m[5]}"
            missing.discard(function)
            if function not in targets:
                body = not listed or function in assumed
                out.append(m[1] + ("#[verifier::external_body]" if body else "#[verifier::external]"))
        out.append(line)
    path.write_text("\n".join(out), encoding="utf-8", newline="\n")
if missing:
    sys.exit(f"no such function: {' '.join(sorted(missing))}")
