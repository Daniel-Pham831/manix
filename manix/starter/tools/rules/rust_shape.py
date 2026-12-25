from collections import namedtuple

from rust_text import closing, find_outside

Item = namedtuple("Item", "word name line public")
Path = namedtuple("Path", "parts line glob imported at")
Arm = namedtuple("Arm", "pattern line")

TYPE_WORDS = {"struct", "enum", "trait", "type", "union"}
NAMED = TYPE_WORDS | {"fn", "const", "static", "mod"}


def items(tokens):
    found = []
    for i, token in enumerate(tokens[:-1]):
        after = tokens[i + 1]
        if token.kind != "word" or token.text not in NAMED or after.kind != "word" or after.text in ("fn", "mut", "unsafe"):
            continue
        before = i - 1
        while before >= 0 and tokens[before].text in ("const", "unsafe", "async", "extern"):
            before -= 1
        public = before >= 0 and (tokens[before].text == "pub" or tokens[before].text == ")" and "pub" in [t.text for t in tokens[max(0, before - 4):before]])
        found.append(Item(token.text, after.text, token.line, public))
    return found


def functions(tokens):
    found = []
    for i, token in enumerate(tokens[:-1]):
        if token.text == "fn" and token.kind == "word" and tokens[i + 1].kind == "word":
            body = find_outside_head(tokens, i + 2)
            if body is not None:
                found.append((tokens[i + 1].text, token.line, tokens[closing(tokens, body)].line))
    return found


def find_outside_head(tokens, at):
    while at < len(tokens):
        text = tokens[at].text if tokens[at].kind == "mark" else ""
        if text == "{":
            return at
        if text == ";":
            return None
        at = closing(tokens, at) + 1 if text in ("(", "[") else at + 1
    return None


def use_tree(tokens, at, prefix, out, at_use):
    parts = list(prefix)
    while at < len(tokens):
        token = tokens[at]
        if token.text == "{":
            end = closing(tokens, at)
            inner = at + 1
            while inner < end:
                inner = use_tree(tokens, inner, parts, out, at_use) + 1
            return end + 1
        if token.text == "*":
            out.append(Path(tuple(parts), token.line, True, True, at_use))
            return at + 1
        if token.text in (",", ";", "}"):
            if len(parts) > len(prefix):
                out.append(Path(tuple(parts), token.line, False, True, at_use))
            return at
        if token.text == "as":
            out.append(Path(tuple(parts), token.line, False, True, at_use))
            return at + 2
        if token.kind == "word":
            parts.append(token.text)
        at += 1
    return at


def paths(tokens):
    found, i = [], 0
    while i < len(tokens):
        token = tokens[i]
        if token.kind == "word" and token.text == "use":
            end = find_outside(tokens, i, len(tokens), {";"})
            use_tree(tokens, i + 1, (), found, i)
            i = end + 1
            continue
        if token.kind == "word" and i + 1 < len(tokens) and tokens[i + 1].text == "::":
            parts, start = [token.text], i
            while i + 2 < len(tokens) and tokens[i + 1].text == "::" and tokens[i + 2].kind == "word":
                i += 2
                parts.append(tokens[i].text)
            found.append(Path(tuple(parts), token.line, False, False, start))
        i += 1
    return found


def arms(tokens, body):
    end, at, found = closing(tokens, body), body + 1, []
    while at < end:
        while tokens[at].text == "#":
            at = closing(tokens, at + 1) + 1
        arrow = find_outside(tokens, at, end, {"=>"})
        if arrow >= end:
            break
        found.append(Arm(tokens[at:arrow], tokens[at].line))
        at = arrow + 1
        if tokens[at].text == "{":
            at = closing(tokens, at) + 1
            if at < end and tokens[at].text == ",":
                at += 1
        else:
            at = find_outside(tokens, at, end, {","}) + 1
    return found


def matches(tokens):
    for i, token in enumerate(tokens):
        if token.kind == "word" and token.text == "match" and (i == 0 or tokens[i - 1].text != "."):
            body = find_outside(tokens, i + 1, len(tokens), {"{"})
            if body < len(tokens):
                yield arms(tokens, body)
