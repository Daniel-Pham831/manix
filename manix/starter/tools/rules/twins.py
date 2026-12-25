from files import Problem
from rust_text import closing, find_outside

SAME = 28
MASK, BASE, PRIME = (1 << 40) - 1, 1_000_003, (1 << 61) - 1
TOP = pow(BASE, SAME, PRIME)
SKIP = ("test", "bridge")


def listed_variant(tokens, at):
    texts = [t.text for t in tokens[at:at + 5]]
    if texts[:1] == ["|"]:
        return listed_variant(tokens, at + 1)
    if len(texts) < 4 or texts[1] != "::" or not texts[0][0].isupper():
        return 0
    end = closing(tokens, at + 3) + 1 if texts[3] in "({" else at + 3
    return end if end < len(tokens) and (tokens[end].text == "|" or tokens[at - 1].text == "|") else 0


def end_of_what_is_no_code(tokens, at):
    token = tokens[at]
    if token.text == "#":
        return closing(tokens, at + 1 + (tokens[at + 1].text == "!")) + 1
    if token.kind == "word" and token.text == "use":
        return find_outside(tokens, at, len(tokens), {";"}) + 1
    if token.kind == "word" and token.text == "fn" and tokens[at + 1].kind == "word":
        return find_outside(tokens, at, len(tokens), {"{", ";"})
    return listed_variant(tokens, at)


def code_only(tokens):
    at = 0
    while at < len(tokens):
        end = end_of_what_is_no_code(tokens, at)
        if not end:
            yield tokens[at]
        at = end or at + 1


def check(sources):
    seen, told = {}, set()
    for source in sources:
        if source.language != ".rs" or source.kind in SKIP or source.only_declares:
            continue
        kept = list(code_only(source.tokens))
        numbers, key, at = [hash(t.text) & MASK for t in kept], 0, 0
        silent_until = 0
        for end, number in enumerate(numbers):
            key = (key * BASE + number) % PRIME
            at = end - SAME + 1
            if at < 0:
                continue
            if at > 0:
                key = (key - numbers[at - 1] * TOP) % PRIME
            path, line, before = seen.setdefault(key, (source.path, kept[at].line, at))
            if at < silent_until or path == source.path and at - before < SAME:
                continue
            silent_until = at + SAME
            if (path, source.path, line) not in told:
                told.add((path, source.path, line))
                yield Problem(source.path, kept[at].line, "twins", f"the same code as {path}:{line}",
                              "a fix in one of them leaves the other wrong", "keep it once, in the _core or _node that both can use")
