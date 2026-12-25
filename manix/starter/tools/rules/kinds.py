import re

from files import KINDS, Problem
from names import kind_of_type

ENGINE = {"godot"}
MAY_USE = {
    "core": {"core", "data"},
    "data": {"data"},
    "node": {"core", "data"},
    "bridge": {"bridge", "core", "data"},
    "tool": set(KINDS) - {"test"},
    "test": set(KINDS),
}
USES_ENGINE = {"node", "bridge", "test"}
JOBS = {
    "core": "rules and decisions, without Godot, clock, disk or sound",
    "data": "types without behaviour beyond checks",
    "node": "a Godot class: it hands input to the core it owns and turns its events into signals",
    "bridge": "carrying values over a border that Rust cannot check",
    "tool": "a command on the developer's machine",
    "test": "a test",
}
FIXES = {
    ("node", "node"): "emit a signal and connect it in the scene",
    ("core", "node"): "take the value as an argument, such as the seconds that passed, and return what should happen",
    ("data", "core"): "move the behaviour to the _core and keep the plain values here",
}
OUTSIDE = {"fs", "net", "thread", "env", "process", "io"}
CLOCKS = {"Instant", "SystemTime"}
ORDERLESS = {"HashMap", "HashSet"}


class Known:
    def __init__(self, sources):
        self.crates = {s.crate for s in sources if s.crate}
        self.kinds = {}
        for source in sources:
            for item in source.items if source.kind else ():
                if item.public and item.word != "mod":
                    self.kinds.setdefault((source.crate, item.name), set()).add(kind_of_type(item.name) or source.kind)

    def look_up(self, source, parts):
        crate = source.crate if parts[0] in ("crate", "self", "super") else parts[0]
        if crate not in self.crates:
            return set()
        for part in parts[1:]:
            found = self.kinds.get((crate, part)) if part == parts[-1] or part[0].isupper() else None
            if found:
                return found
        for part in parts[1:]:
            tail = part.rsplit("_", 1)
            if len(tail) == 2 and tail[1] in KINDS and part.islower():
                return {tail[1]}
        return {kind for kind in map(kind_of_type, parts[1:]) if kind}


def check(source, known):
    if source.language != ".rs" or not source.crate or not source.kind:
        return
    for path in source.paths:
        yield from check_path(source, path, known)
    if source.kind in ("core", "data"):
        yield from check_pure(source)


def check_path(source, path, known):
    name, kind = "::".join(path.parts), source.kind
    if path.glob and kind not in ("test", "bridge"):
        yield Problem(source.path, path.line, "glob-import", f"{name}::* is imported", "nobody can tell what this file uses",
                      "name what it needs")
    if path.parts[0] in ENGINE and kind not in USES_ENGINE:
        yield Problem(source.path, path.line, "engine", f"a _{kind} uses the engine: {name}", f"its job is {JOBS[kind]}",
                      "take plain values as arguments and let a _node talk to Godot")
    found = known.look_up(source, path.parts)
    if found and not found & MAY_USE[kind]:
        used = sorted(found)[0]
        fix = FIXES.get((kind, used), f"a _{kind} may use {', '.join(sorted(MAY_USE[kind]))}; move this code to the file whose job it is")
        yield Problem(source.path, path.line, "kind-uses", f"a _{kind} uses {name}, a _{used}", f"the job of a _{kind} is {JOBS[kind]}", fix)


def check_pure(source):
    for token in source.tokens:
        if token.kind == "word" and token.text in CLOCKS | ORDERLESS or token.text in ("println", "eprintln", "print"):
            fix = "use a Vec or a BTreeMap" if token.text in ORDERLESS else "take the value as an argument"
            yield Problem(source.path, token.line, "pure", f"a _{source.kind} uses {token.text}",
                          "the same input must give the same result on every machine and in every test", fix)
    for path in source.paths:
        if path.parts[0] == "std" and len(path.parts) > 1 and path.parts[1] in OUTSIDE:
            yield Problem(source.path, path.line, "pure", f"a _{source.kind} uses {'::'.join(path.parts)}",
                          "it must work without a disk, a network or a clock", "let a _node do it and pass the result in")


def check_crates(sources):
    for manifest in [s for s in sources if s.path.startswith("crates/") and s.name == "Cargo.toml"]:
        if not re.search(r"^godot\b", manifest.text, re.M):
            continue
        for source in sources:
            if source.crate == manifest.crate and source.kind == "core":
                yield Problem(source.path, 1, "pure-crate", "a _core in a crate that depends on godot",
                              "the compiler keeps Godot out of the rules only when their crate cannot reach it",
                              "move it to crates/rules")
