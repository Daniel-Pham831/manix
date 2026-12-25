import re
from collections import namedtuple

Token = namedtuple("Token", "kind text line")

SHAPE = re.compile(r"""
  \s*(?:
    (?P<comment>//[^\n]*)
  | (?P<block>/\*)
  | (?P<raw>[bc]?r(?P<hashes>\#*)"(?:.|\n)*?"(?P=hashes))
  | (?P<string>[bc]?"(?:\\(?:.|\n)|[^"\\])*")
  | (?P<char>b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[^}]*\}|.)|[^\\'\n])')
  | (?P<lifetime>'[A-Za-z_]\w*)
  | (?P<word>(?:r\#)?[^\W\d]\w*)
  | (?P<number>\d[\w]*(?:\.\d[\w]*)?)
  | (?P<mark>::|=>|->|==|!=|<=|&&|\|\||\.\.=|\.\.\.|\.\.|\S)
  | (?P<end>\Z))
""", re.X)
OPEN = {"(": ")", "[": "]", "{": "}"}
CLOSE = set(OPEN.values())


def block_end(text, at):
    depth = 0
    for found in re.compile(r"/\*|\*/").finditer(text, at):
        depth += 1 if found[0] == "/*" else -1
        if depth == 0:
            return found.end()
    return len(text)


def split(text):
    tokens, comments, at, line = [], [], 0, 1
    while at < len(text):
        found = SHAPE.match(text, at)
        kind = found.lastgroup
        if kind == "end":
            break
        kind = "raw" if kind == "hashes" else kind
        begin, end = found.start(kind), found.end()
        if kind == "block":
            end = block_end(text, begin)
        if begin > at:
            line += text.count("\n", at, begin)
        piece = text[begin:end]
        if kind in ("comment", "block"):
            comments.append((line, piece))
        else:
            tokens.append(Token("string" if kind == "raw" else kind, piece, line))
        if kind in ("raw", "string", "block"):
            line += piece.count("\n")
        at = end
    return tokens, comments


def closing(tokens, at):
    depth = 0
    for i in range(at, len(tokens)):
        text = tokens[i].text if tokens[i].kind == "mark" else ""
        if text in OPEN:
            depth += 1
        elif text in CLOSE:
            depth -= 1
            if depth == 0:
                return i
    return len(tokens) - 1


def find_outside(tokens, at, end, wanted):
    while at < end:
        if tokens[at].kind == "mark" and tokens[at].text in wanted:
            return at
        at = closing(tokens, at) + 1 if tokens[at].kind == "mark" and tokens[at].text in OPEN else at + 1
    return end
