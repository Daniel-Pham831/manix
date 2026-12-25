from files import KINDS, Problem, camel, snake
from rust_shape import TYPE_WORDS
from rust_text import closing, find_outside

NO_MAIN_TYPE = ("test", "tool")
SUFFIXES = {camel(k): k for k in KINDS if k not in NO_MAIN_TYPE}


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
    yield from check_folder(source)
    yield from check_types(source)


def check_folder(source):
    parts = source.path.split("/")
    if len(parts) < 5:
        yield Problem(source.path, 1, "file-folder", f"{source.name} is not in a folder named after its feature",
                      "a feature that lives in one folder is found, read and deleted as one thing",
                      f"move it to {'/'.join(parts[:3])}/<feature>/{source.name}")


def is_the_file_of_its_feature(source):
    parts = source.path.split("/")
    return source.stem == f"{parts[-2]}_{source.kind}"


def check_types(source):
    types = [i for i in source.items if i.word in TYPE_WORDS]
    wanted, of_the_feature = camel(source.stem.removesuffix("_bridge")), is_the_file_of_its_feature(source)
    if source.kind not in NO_MAIN_TYPE and not any(i.name == wanted and i.public for i in types):
        if not of_the_feature or not any(i.public and kind_of_type(i.name) == source.kind for i in types):
            near = next((i.name for i in types if i.public), "its main type")
            yield Problem(source.path, 1, "main-type", f"no public type {wanted} in {source.name}",
                          "a type and its file have one name, so either leads to the other without a search",
                          f"name {near} {wanted}, or name the file after the type it holds")
    for item in types:
        kind = kind_of_type(item.name)
        if kind and item.name != wanted and not (of_the_feature and kind == source.kind):
            yield Problem(source.path, item.line, "stray-type", f"{item.name} is declared in {source.name}",
                          f"its name promises the file {snake(item.name)}.rs, or the _{kind} file of its feature",
                          f"move it there, or drop {camel(kind)} from the name of a small helper")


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


def check_fragments(sources):
    for source in sources:
        if source.language != ".rs" or source.kind not in ("core", "data"):
            continue
        folder = source.path.rsplit("/", 1)[0]
        feature = f"{folder.rsplit('/', 1)[-1]}_{source.kind}.rs"
        brothers = [s for s in sources if s.kind == source.kind and s.path.rsplit("/", 1)[0] == folder]
        alone = len(brothers) == 1 or source.name == feature or source.kind == "core" and has_a_state(source)
        if not alone:
            yield Problem(source.path, 1, "fragment", f"{source.name} is a piece of {feature}",
                          "one feature is read as one _core and one _data file, and small pieces hide how it works",
                          f"move it into {folder}/{feature}; a second _core is right only for a job with a state of its own")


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
