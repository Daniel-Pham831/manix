from files import KINDS, Problem, camel, snake
from rust_shape import TYPE_WORDS
from rust_text import closing, find_outside

NO_MAIN_TYPE = ("test", "tool")
SUFFIXES = {camel(k): k for k in KINDS if k not in NO_MAIN_TYPE}

SMALL = 40
SAVED_SENT_OR_TUNED = {"Serialize", "Deserialize"}
STANDS_ALONE = ("node", "bridge", "tool")
MAY_LIVE_IN = {
    "data": ("data", "core", "node", "tool", "bridge"),
    "core": ("core",),
    "node": ("node",),
    "bridge": ("bridge",),
}


def kind_of_type(name):
    for suffix, kind in SUFFIXES.items():
        if name.endswith(suffix) and name != suffix:
            return kind
    return ""


def check(source):
    if source.language != ".rs" or not source.crate:
        return
    if source.only_declares:
        yield from check_declares(source)
        return
    if not source.kind:
        yield Problem(source.path, 1, "file-name", f"{source.name} does not end in its kind",
                      "the kind in the name tells what the file may do and use before anybody opens it",
                      f"rename it to <job>_<kind>.rs, where the kind is one of {', '.join(KINDS)}; AGENTS.md says which")
        return
    yield from check_types(source)


def check_types(source):
    types = [i for i in source.items if i.word in TYPE_WORDS]
    wanted, of_the_feature = camel(source.stem.removesuffix("_bridge")), source.stem == f"{source.feature}_{source.kind}"
    if source.kind not in NO_MAIN_TYPE and not any(i.name == wanted and i.public for i in types):
        if not of_the_feature or not any(i.public and (kind_of_type(i.name) or "bridge") == source.kind for i in types):
            near = next((i.name for i in types if i.public), "its main type")
            yield Problem(source.path, 1, "main-type", f"no public type {wanted} in {source.name}",
                          "a type and its file have one name, so either leads to the other without a search",
                          f"name {near} {wanted}, or name the file after the type it holds")
    for item in types:
        kind = kind_of_type(item.name)
        if kind and source.kind != "test" and source.kind not in MAY_LIVE_IN[kind]:
            yield Problem(source.path, item.line, "stray-type", f"{item.name} is declared in {source.name}",
                          f"a _{source.kind} file does another job than a _{kind}, and mixed files hide which one changed",
                          f"move it to a file of the kind {' or '.join('_' + k for k in MAY_LIVE_IN[kind])}, or drop {camel(kind)} from the name of a small helper")


def has_a_state(source):
    tokens = source.tokens
    for i, token in enumerate(tokens[:-1]):
        if token.text == "struct" and tokens[i + 1].text == camel(source.stem):
            opens = find_outside_generics(tokens, i + 2)
            return opens is not None and closing(tokens, opens) > opens + 1
    return False


def find_outside_generics(tokens, at):
    for i in range(at, len(tokens)):
        if tokens[i].text in ("{", "("):
            return i
        if tokens[i].text == ";":
            return None
    return None


def check_features(sources):
    code = [s for s in sources if s.language == ".rs" and s.crate and s.kind]
    folders, flat, users = {}, {}, {}
    for source in code:
        if source.folder:
            folders.setdefault(source.folder, []).append(source)
        else:
            flat.setdefault((source.crate, source.feature), []).append(source)
        for name in {t.text for t in source.tokens if t.kind == "word"} if source.kind != "test" else ():
            users.setdefault(name, set()).add((source.crate, source.feature))
    for (crate, feature), files in flat.items():
        jobs = [s for s in files if s.kind != "test"]
        folder = f"{files[0].path.rsplit('/', 1)[0]}/{feature}"
        if len(jobs) > 1 or jobs and folder in folders:
            yield from (needs_a_folder(s, folder) for s in files)
    for folder, files in folders.items():
        jobs = [s for s in files if s.kind != "test"]
        if len(jobs) == 1:
            yield lonely(jobs[0], folder)
            continue
        for source in files:
            yield from check_owner(source, [s for s in files if s is not source], users)


def needs_a_folder(source, folder):
    return Problem(source.path, 1, "file-folder", f"{source.name} is one of several files of a feature that has no folder",
                   "a feature that lives in one folder is found, read and deleted as one thing", f"move it to {folder}/{source.name}")


def lonely(source, folder):
    return Problem(source.path, 1, "lonely-folder", f"the folder {source.feature} is there for {source.name} alone",
                   "a folder and its mod.rs are two more places to open before the code",
                   f"move {source.name} and its test up to {folder.rsplit('/', 1)[0]}/ and declare them in lib.rs")


def check_owner(source, beside, users):
    fellow = next((s for s in beside if s.kind == source.kind and s.stem == f"{s.feature}_{s.kind}"), None)
    owner = owner_of(source, beside)
    lines = source.text.count("\n")
    if source.kind == "data" and owner and not stands_alone(source, users):
        yield fragment(source, owner, "only this feature uses it, and it is neither saved nor sent nor tuned")
    elif source.kind != "data" and owner and lines < SMALL:
        yield fragment(source, owner, f"it has {lines} lines and an owner beside it")
    elif fellow and (source.kind == "data" or source.kind == "core" and not has_a_state(source)):
        yield fragment(source, fellow, f"the feature has a _{source.kind} file already")


def owner_of(source, beside):
    if source.kind in STANDS_ALONE:
        return None
    names = {i.name for i in source.items if i.public}
    for kind in MAY_LIVE_IN.get(source.kind, ("test",) if source.kind == "test" else ()):
        found = [s for s in beside if s.kind == kind]
        if found:
            return max(found, key=lambda s: (sum(t.text in names for t in s.tokens), s.path))
    return None


def stands_alone(source, users):
    if any(t.text in SAVED_SENT_OR_TUNED for t in source.tokens):
        return True
    names = [i.name for i in source.items if i.public and i.word in TYPE_WORDS]
    outside = set().union(*(users.get(n, set()) for n in names)) - {(source.crate, source.feature)}
    return len(outside) > 1


def fragment(source, owner, what):
    return Problem(source.path, 1, "fragment", f"{source.name} is a piece of {owner.name}: {what}",
                   "small pieces hide how a feature works: whoever changes one has to open them all",
                   f"merge it into {owner.path}")


def check_declares(source):
    tokens, at = source.tokens, 0
    while at < len(tokens):
        if tokens[at].text == "#":
            at = closing(tokens, at + 1 + (tokens[at + 1].text == "!")) + 1
            continue
        end = find_outside(tokens, at, len(tokens), {";"})
        said = [t.text for t in tokens[at:end] if t.text not in ("pub", "(", ")", "crate", "super")]
        if said[:1] not in (["mod"], ["use"]) or said[0] == "mod" and "{" in said:
            yield Problem(source.path, tokens[at].line, "only-declares", f"{source.name} holds more than declarations: {' '.join(said[:3])}",
                          "nobody looks for code in a file that is named after its folder",
                          "move it to a file of the right kind; here only `mod` and `use` stay")
            return
        at = end + 1
