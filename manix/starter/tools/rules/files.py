import os
from dataclasses import dataclass
from functools import cached_property
from pathlib import Path

import rust_shape
import rust_text

ROOT = Path(__file__).resolve().parents[2]
KINDS = ("core", "data", "node", "bridge", "tool", "test")
CODE = {".rs", ".gd", ".py", ".sh", ".gdshader", ".swift", ".c", ".h", ".kt", ".java"}
OTHER = {".toml", ".tscn", ".tres", ".yml", ".yaml"}
SKIPPED = {"target", "build", "bin", "__pycache__"}


@dataclass(frozen=True)
class Problem:
    path: str
    line: int
    rule: str
    what: str
    why: str
    fix: str

    def __str__(self):
        return f"{self.path}:{self.line}: [{self.rule}] {self.what}\n    why: {self.why}\n    fix: {self.fix}"


class Source:
    def __init__(self, path, text):
        self.path, self.text = path, text

    @cached_property
    def split(self):
        return rust_text.split(self.text) if self.language == ".rs" else ([], [])

    @property
    def tokens(self):
        return self.split[0]

    @cached_property
    def items(self):
        return rust_shape.items(self.tokens)

    @cached_property
    def paths(self):
        return rust_shape.paths(self.tokens)

    @cached_property
    def matches(self):
        return list(rust_shape.matches(self.tokens))

    @cached_property
    def name(self):
        return self.path.rsplit("/", 1)[-1]

    @cached_property
    def stem(self):
        return self.name.rsplit(".", 1)[0]

    @cached_property
    def language(self):
        return "." + self.name.rsplit(".", 1)[1]

    @cached_property
    def crate(self):
        parts = self.path.split("/")
        return parts[1] if parts[0] == "crates" and len(parts) > 2 else ""

    @cached_property
    def only_declares(self):
        return self.name in ("lib.rs", "mod.rs")

    @cached_property
    def kind(self):
        last = self.stem.rsplit("_", 1)
        return last[1] if self.language == ".rs" and len(last) == 2 and last[1] in KINDS else ""

    @cached_property
    def folder(self):
        parts = self.path.split("/")
        return "/".join(parts[:-1]) if len(parts) > 4 else ""

    @cached_property
    def feature(self):
        return self.folder.rsplit("/", 1)[-1] or self.stem.removesuffix(f"_{self.kind}")


def camel(snake):
    return "".join(word[:1].upper() + word[1:] for word in snake.split("_"))


def snake(name):
    return "".join("_" + c.lower() if c.isupper() and i else c.lower() for i, c in enumerate(name))


def read(root=ROOT):
    found = {}
    for folder, inside, names in os.walk(root):
        inside[:] = sorted(d for d in inside if d not in SKIPPED and not d.startswith("."))
        for name in sorted(names):
            path = Path(folder, name)
            if path.suffix in CODE | OTHER:
                relative = path.relative_to(root).as_posix()
                found[relative] = Source(relative, path.read_text("utf8", "replace"))
    return found
