"""Fail on missing or repeated acceptance evidence, including a zero-test run."""
from collections import Counter
from pathlib import Path
import re
import sys

output = Path(sys.argv[1]).read_text()
target = sys.argv[2]
if target == "verifier":
    checks = re.findall(r"^PASS ([0-9]+) ", output, flags=re.MULTILINE)
    if checks != [f"{i:02}" for i in range(1, 9)]:
        raise SystemExit("Expected checks 01 through 08 exactly once in order")
else:
    results = Counter(re.findall(r"^test (\w+) \.\.\. ok$", output, flags=re.MULTILINE))
    paths = sorted(Path("tests").glob("t[1-6]_*.rs")) if target == "all" else [Path("tests") / f"{target}.rs"]
    if target == "all" and len(paths) != 6:
        raise SystemExit("Expected six integration targets")
    if target == "all":
        paths.append(Path("tests/clients.rs"))
    for path in paths:
        names = re.findall(r"^#\[test\]\n(?:#\[cfg.*\]\n)*fn (\w+)\(", path.read_text(), flags=re.MULTILINE)
        if not names or any(results[name] != 1 for name in names):
            raise SystemExit(f"Missing or repeated tests in {path}")
