import re

from files import Problem
from rust_text import closing, find_outside

COMPARES_TEXT = {"data", "test", "bridge"}
WAITS = re.compile(r"^(sleep|sleep_ms|get_process_frames|get_frames_drawn|frame_delay|(wait|skip|delay|after|retry)_?frames?|frames?_?(left|to_wait|waited|to_skip|until)|call_deferred|set_deferred)$")
WAITING_KINDS = {"test", "tool"}
GODOT_WAITS = re.compile(r"\bawait\s+(?:get_tree\(\)|tree)\.(?:process_frame|physics_frame|create_timer)|\bOS\.delay_|\bcall_deferred\b")
HEARD = ("EventData", "MessageData")
GLOBALS = {"thread_local", "OnceLock", "LazyLock", "OnceCell", "LazyCell", "lazy_static"}


def check(source, known):
    if source.language == ".gd":
        yield from check_godot(source)
    if source.language != ".rs" or not source.crate:
        return
    yield from check_words(source)
    yield from check_inline_tests(source)
    if source.kind not in COMPARES_TEXT:
        yield from check_text(source, known)
    if source.kind not in ("test", "tool"):
        yield from check_arms(source, known)


class Declared:
    def __init__(self, sources):
        self.enums, self.texts = set(), set()
        for source in sources:
            for item in source.items:
                if item.word == "enum" and (source.kind in ("core", "data") or item.name.endswith("Data")):
                    self.enums.add(item.name)
            for i, token in enumerate(source.tokens[:-6]):
                if token.text == "const" and source.tokens[i + 2].text == ":" and "str" in [t.text for t in source.tokens[i + 3:i + 6]] and source.tokens[i + 3].text == "&":
                    self.texts.add(source.tokens[i + 1].text)


WATCHED = {"allow", "expect", "unwrap", "unsafe", "static", *GLOBALS}


def check_words(source):
    tokens, bridge, test = source.tokens, source.kind == "bridge", source.kind == "test"
    for i, token in enumerate(tokens):
        if token.kind != "word" or token.text not in WATCHED and not WAITS.match(token.text):
            continue
        after = tokens[i + 1].text if i + 1 < len(tokens) else ""
        before = tokens[i - 1].text if i else ""
        if token.text in ("allow", "expect") and after == "(" and before in ("[", ","):
            yield Problem(source.path, token.line, "allow", f"a warning is switched off with {token.text}",
                          "the warning is right more often than the person who silences it", "change the code until the warning is gone")
        if token.text == "unwrap" and after == "(" and before == "." and not test:
            yield Problem(source.path, token.line, "unwrap", "unwrap", "when it fails, the report says nothing about what was missing",
                          "return an error, or use `expect` with the reason why it cannot fail")
        if token.text == "unsafe" and not bridge:
            yield Problem(source.path, token.line, "unsafe", "unsafe outside a _bridge",
                          "a mistake here crashes the app far away from its cause", "move it to a _bridge file and give it a safe function")
        if not bridge and (token.text in GLOBALS or token.text == "static"):
            yield Problem(source.path, token.line, "global", f"global state: {token.text} {after}".strip(),
                          "whoever changes it cannot be found, and two tests at once disturb each other",
                          "give it an owner that passes it on, such as the _node of the scene")
        if WAITS.match(token.text) and source.kind not in WAITING_KINDS:
            yield waits(source, token.line, token.text)


def waits(source, line, what):
    return Problem(source.path, line, "waiting", f"{what} waits for luck",
                   "it hides that nobody says when the other thing is ready, and a slower phone brings the fault back",
                   "react to the event or signal that says it is ready, or make the order a state of its own")


def check_godot(source):
    for n, line in enumerate(source.text.split("\n"), 1):
        if "/tests/" not in source.path and "/bench/" not in source.path and GODOT_WAITS.search(line):
            yield waits(source, n, GODOT_WAITS.search(line)[0])
        if re.match(r"\s*static var\b", line):
            yield Problem(source.path, n, "global", "global state: static var", "whoever changes it cannot be found",
                          "keep it in the node that owns it")


def check_inline_tests(source):
    tokens, code = source.tokens, source.kind != "test"
    for i, token in enumerate(tokens[:-2]):
        block = token.text == "mod" and tokens[i + 1].text in ("tests", "test") and tokens[i + 2].text == "{"
        if block or code and token.text == "#" and tokens[i + 2].text == "test":
            yield Problem(source.path, token.line, "inline-test", "a test inside the code it tests",
                          "the test is hard to find and counts as code",
                          f"move it to {source.stem}_test.rs beside this file, with `#[cfg(test)] mod {source.stem}_test;` in mod.rs")


def is_text(token, known):
    return token.kind == "string" or token.text in known.texts


def readers_of_text(tokens):
    lines = set()
    for i, token in enumerate(tokens[:-1]):
        if token.text == "impl":
            opens = find_outside(tokens, i, len(tokens), {"{"})
            if opens < len(tokens) and tokens[opens - 1].text.endswith("Data"):
                lines.update(range(tokens[opens].line, tokens[closing(tokens, opens)].line + 1))
    return lines


def check_text(source, known):
    tokens, reads = source.tokens, readers_of_text(source.tokens)
    for i, token in enumerate(tokens):
        if token.kind == "mark" and token.text in ("==", "!=") and 0 < i < len(tokens) - 1:
            near = [t for t in (tokens[i - 1], tokens[i + 1], tokens[min(i + 2, len(tokens) - 1)]) if is_text(t, known)]
            if token.line not in reads and near and (near[0] is not tokens[min(i + 2, len(tokens) - 1)] or tokens[i + 1].text in "&*("):
                yield compares(source, token.line, near[0].text)
    for found in source.matches:
        for arm in found:
            text = next((t for t in arm.pattern if is_text(t, known)), None)
            if text and arm.line not in reads and not any(t.text == "if" for t in arm.pattern[:arm.pattern.index(text)]):
                yield compares(source, arm.line, text.text)


def compares(source, line, text):
    return Problem(source.path, line, "name-string", f"behaviour is chosen by comparing with {text}",
                   "a new or misspelt name falls through in silence, and the compiler cannot list who must handle it",
                   "read the text into an enum once, in `read` of a type whose name ends in Data, or make the behaviour a field of the data that the name stands for")


def bare(pattern):
    texts = [t.text for t in pattern]
    if "if" in texts:
        return "", False
    wrapper = texts[0] if len(texts) > 3 and texts[0] in ("Some", "Ok", "Err") and texts[1] == "(" and closing(pattern, 1) == len(texts) - 1 else ""
    inside = pattern[2:-1] if wrapper else pattern
    fits = all(t.text in ("_", "(", ")", ",", "..", "&", "ref", "mut", "@", "|") or t.kind == "word" and t.text[0].islower() and t.text not in ("true", "false") for t in inside)
    return wrapper, bool(inside) and fits


def hears_one_only(source, known):
    tokens = source.tokens
    for i, token in enumerate(tokens[:-1]):
        if token.text == "matches" and tokens[i + 1].text == "!":
            pattern = tokens[i:closing(tokens, i + 2)]
        elif token.text == "let" and token.kind == "word":
            pattern = tokens[i:find_outside(tokens, i, min(i + 40, len(tokens)), {"=", ";"})]
        else:
            continue
        name = next((t.text for n, t in enumerate(pattern[:-1]) if t.text in known.enums and t.text.endswith(HEARD) and pattern[n + 1].text == "::"), None)
        if name:
            yield Problem(source.path, token.line, "wildcard-arm", f"only one variant of {name} is looked at",
                          "a new variant would be ignored here without a word", f"use `match` and list every variant of {name}")


def check_arms(source, known):
    yield from hears_one_only(source, known)
    for found in source.matches:
        ours = [a for a in found if any(t.text in known.enums and a.pattern[i + 1:i + 2] and a.pattern[i + 1].text == "::" for i, t in enumerate(a.pattern))]
        wrappers = {"", *(a.pattern[0].text for a in ours)}
        for arm in found:
            wrapper, catches = bare(arm.pattern)
            if ours and catches and wrapper in wrappers:
                name = next(t.text for t in ours[0].pattern if t.text in known.enums)
                yield Problem(source.path, arm.line, "wildcard-arm", f"`{' '.join(t.text for t in arm.pattern)}` catches the rest of {name}",
                              "a new variant would be ignored here without a word", f"list the variants of {name} that need nothing, so the compiler asks about the next one")
