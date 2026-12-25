import ast
import io
import re
import tokenize

from files import Problem

WHY = "agents use comments to justify a wrong fix, and nothing fails when a comment goes stale"
FIX = "delete it, and move what it said into a better name, a type, an error message, a test that fails when the trap is sprung, or a page in docs"
SLASHES = re.compile(r'"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])*\'|(?P<note>//[^\n]*|/\*.*?\*/)', re.S)
HASHES = re.compile(r'"""(?:.|\n)*?"""|\'\'\'(?:.|\n)*?\'\'\'|"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])*\'|(?P<note>(?<![^\s])#[^\n]*)')
SCENE = re.compile(r'"(?:\\.|[^"\\])*"|(?P<note>;[^\n]*)')
GODOT_TEXT = re.compile(r'"""(?:.|\n)*?"""|"(?:\\.|[^"\\\n])*"|\'(?:\\.|[^\'\\\n])*\'|(?P<note>\#[^\n]*)')
SHELL_HEREDOC = re.compile(r"<<-?\s*['\"]?(\w+)['\"]?.*?\n(?:.|\n)*?\n\s*\1\b")


def by_pattern(pattern, text):
    return [(text.count("\n", 0, m.start("note")) + 1, m["note"]) for m in pattern.finditer(text) if m["note"]]


def in_python(text):
    found = [(t.start[0], t.string) for t in tokenize.generate_tokens(io.StringIO(text).readline) if t.type == tokenize.COMMENT]
    tree = ast.parse(text)
    for node in ast.walk(tree):
        if isinstance(node, (ast.Module, ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)) and ast.get_docstring(node) is not None:
            found.append((node.body[0].lineno, '"""' + ast.get_docstring(node).split("\n")[0]))
    return found


def comments_of(source):
    language, text = source.language, source.text
    if language == ".rs":
        return source.split[1]
    if language == ".py":
        return in_python(text)
    if language == ".sh":
        return by_pattern(HASHES, SHELL_HEREDOC.sub(lambda m: "\n" * m[0].count("\n"), text))
    if language == ".gd":
        return by_pattern(GODOT_TEXT, text)
    if language in (".toml", ".yml", ".yaml"):
        return by_pattern(HASHES, text)
    if language in (".tscn", ".tres"):
        return by_pattern(SCENE, text)
    return by_pattern(SLASHES, text)


def check(source):
    try:
        found = list(comments_of(source))
    except (SyntaxError, tokenize.TokenError) as mistake:
        line = getattr(mistake, "lineno", None) or 1
        yield Problem(source.path, line, "syntax", f"Python cannot read it: {mistake}",
                      "no other rule can look at a file that does not parse", "finish the edit")
        return
    for line, text in found:
        if line == 1 and text.startswith("#!") and source.language != ".rs":
            continue
        yield Problem(source.path, line, "comment", f"a comment: {text.strip()[:60]!r}", WHY, FIX)
