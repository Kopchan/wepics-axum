#!/usr/bin/env python3
"""Replace the README download table between its marker comments.

    .github/scripts/update-readme.py <table-file> [readme-file]
"""

from __future__ import annotations

import re
import sys
from pathlib import Path


def main() -> None:
    table_path = Path(sys.argv[1])
    readme_path = Path(sys.argv[2]) if len(sys.argv) > 2 else Path("README.md")

    table = table_path.read_text(encoding="utf-8").strip()
    with readme_path.open(encoding="utf-8", newline="") as handle:
        readme = handle.read()

    newline = "\r\n" if "\r\n" in readme else "\n"
    table = table.replace("\r\n", "\n").replace("\n", newline)

    pattern = re.compile(
        r"(<!-- downloads:start -->\r?\n)(.*?)(\r?\n<!-- downloads:end -->)",
        re.S,
    )
    matches = list(pattern.finditer(readme))
    if len(matches) != 1:
        raise SystemExit(
            "README.md must contain exactly one downloads:start/downloads:end block"
        )

    updated = pattern.sub(
        lambda match: match.group(1) + table + match.group(3),
        readme,
        count=1,
    )
    if updated == readme:
        print("README unchanged")
        return

    with readme_path.open("w", encoding="utf-8", newline="") as handle:
        handle.write(updated)
    print(f"updated {readme_path}")


if __name__ == "__main__":
    main()