#!/usr/bin/env python3
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import check
import comments
import examples
import files


def found_in(path, text):
    sources = {p: files.Source(p, t) for p, t in {**examples.DATA, path: text}.items()}
    return [p for p in check.problems(sources) if p.path == path]


class Rules(unittest.TestCase):
    def test_every_bad_example_is_found_for_its_own_reason(self):
        for rule, path, text in examples.BAD:
            with self.subTest(rule=rule, text=text[:120]):
                found = found_in(path, text)
                self.assertEqual({p.rule for p in found}, {rule}, "\n".join(map(str, found)))

    def test_every_good_example_passes(self):
        for path, text in examples.GOOD:
            with self.subTest(path=path, text=text[:120]):
                self.assertEqual(found_in(path, text), [])

    def test_every_message_says_what_why_and_the_fix(self):
        for _, path, text in examples.BAD:
            for problem in found_in(path, text):
                self.assertTrue(problem.what and problem.why and problem.fix and problem.line > 0, problem)

    def test_every_rule_has_a_bad_example(self):
        written = set()
        for name in ("comments", "sizes", "names", "kinds", "habits", "twins"):
            text = (Path(comments.__file__).parent / f"{name}.py").read_text()
            written |= {part.split('"')[1] for part in text.split("Problem(")[1:] for part in [part.split("\n")[0]] if '"' in part}
        self.assertEqual(written - {e[0] for e in examples.BAD}, set())


if __name__ == "__main__":
    unittest.main()
