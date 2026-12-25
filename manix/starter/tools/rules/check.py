#!/usr/bin/env python3
import json
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import comments
import habits
import kinds
import names
import sizes
import twins
from files import ROOT, read


def problems(sources):
    found, all_sources = [], list(sources.values())
    for source in all_sources:
        found += comments.check(source)
    known, declared = kinds.Known(all_sources), habits.Declared(all_sources)
    for source in all_sources:
        found += sizes.check(source)
        found += names.check(source)
        found += kinds.check(source, known)
        found += habits.check(source, declared)
    found += kinds.check_crates(all_sources)
    found += names.check_fragments(all_sources)
    found += twins.check(all_sources)
    return sorted(set(found), key=lambda p: (p.path, p.line, p.rule))


def everything(root=ROOT):
    return problems(read(root))


def after_an_edit():
    edited = Path(json.load(sys.stdin).get("tool_input", {}).get("file_path") or "/")
    if not edited.resolve().is_relative_to(ROOT):
        return 0
    path = str(edited.resolve().relative_to(ROOT))
    found = [p for p in everything() if p.path == path]
    if found:
        print("\n".join(map(str, found)), "\nAGENTS.md has the table and the reasons.", file=sys.stderr)
    return 2 if found else 0


def main(args):
    if args == ["--hook"]:
        return after_an_edit()
    if args == ["--json"]:
        print(json.dumps([p.__dict__ for p in everything()]))
        return 0
    begin, wanted = time.time(), tuple(a for a in args if not a.startswith("-"))
    found = [p for p in everything() if not wanted or p.path.startswith(wanted) or p.rule in wanted]
    for problem in found:
        print(problem)
    print(f"{len(found)} problems against AGENTS.md, {time.time() - begin:.1f} s")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
