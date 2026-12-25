import ast
import re

import rust_shape
from files import CODE, Problem

FILE, FUNCTION = 600, 60
WHY_FILE = "a file this long does more than one job"


def python_functions(text):
    try:
        tree = ast.parse(text)
    except SyntaxError:
        return []
    found = [n for n in ast.walk(tree) if isinstance(n, (ast.FunctionDef, ast.AsyncFunctionDef))]
    return [(n.name, n.lineno, n.end_lineno) for n in found]


def godot_functions(text):
    found, lines = [], text.split("\n")
    for n, line in enumerate(lines):
        head = re.match(r"(\s*)(?:static )?func (\w+)", line)
        if not head:
            continue
        end = last = n
        for m in range(n + 1, len(lines)):
            if lines[m].strip() and not re.match(re.escape(head[1]) + r"[\s)\]}]", lines[m]):
                break
            last = m if lines[m].strip() else last
            end = last
        found.append((head[2], n + 1, end + 1))
    return found


def functions_of(source):
    if source.language == ".rs":
        return rust_shape.functions(source.tokens)
    if source.language == ".py":
        return python_functions(source.text)
    return godot_functions(source.text) if source.language == ".gd" else []


def check(source):
    if source.language not in CODE:
        return
    lines = source.text.count("\n") + (not source.text.endswith("\n"))
    if lines > FILE:
        yield Problem(source.path, FILE, "file-size", f"{lines} lines, and {FILE} is the limit", WHY_FILE,
                      "split it by job, never by line count: find the part with a state of its own and give it a feature folder or a file of its own")
    for name, begin, end in functions_of(source):
        if end - begin + 1 > FUNCTION:
            yield Problem(source.path, begin, "function-size", f"{name} has {end - begin + 1} lines, and {FUNCTION} is the limit",
                          "a function that long does several things in an order nobody can check",
                          "give each step a name and a function of its own, or turn a table in code into data")
