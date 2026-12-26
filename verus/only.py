"""only.py DIR FUNCTION...: assume the body of every function but these.

NAME is a function of receiver.rs, FILE.NAME one of another file of the module.
"""
import pathlib
import re
import sys

root, targets = pathlib.Path(sys.argv[1]), set(sys.argv[2:])
fn = re.compile(r"^(\s*)(pub(\([^)]*\))? )?(const )?fn (\w+)")
for name in ("header", "record", "repair", "receiver", "emit"):
    path = root / "cap_part" / f"{name}.rs"
    out = []
    for line in path.read_text(encoding="utf-8").split("\n"):
        m = fn.match(line)
        if m and (m[5] if name == "receiver" else f"{name}.{m[5]}") not in targets:
            out.append(m[1] + "#[verifier::external_body]")
        out.append(line)
    path.write_text("\n".join(out), encoding="utf-8", newline="\n")
