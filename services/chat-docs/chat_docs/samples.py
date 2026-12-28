"""python -m chat_docs.samples OUTPUT_DIR [TEMPLATE_DIR]: makes the files of samples/."""

import json
import sys
from pathlib import Path

from .tools import make_tools, run

SAMPLES = Path(__file__).parents[1] / "samples"


def main() -> None:
    target = Path(sys.argv[1])
    target.mkdir(parents=True, exist_ok=True)
    for tool in make_tools(Path(sys.argv[2]) if len(sys.argv) > 2 else None):
        file = run(tool, json.loads((SAMPLES / f"{tool.suffix}.json").read_text()))
        (target / f"sample.{tool.suffix}").write_bytes(file.content)
        print(file.outline)


if __name__ == "__main__":
    main()
