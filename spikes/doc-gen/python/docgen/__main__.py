"""python -m docgen INPUT_DIR OUTPUT_DIR TEMPLATE_PPTX

The template is written for deckwright, which has none of its own.
"""

import sys
from pathlib import Path

from . import deck, document, model, workbook


def main() -> None:
    source, target, template = map(Path, sys.argv[1:])
    for name, suffix, kind, render in [
        ("workbook", "xlsx", model.Workbook, workbook.render),
        ("document", "docx", model.Document, document.render),
        ("deck", "pptx", model.Deck, deck.render),
    ]:
        content = kind.model_validate_json((source / f"{name}.json").read_bytes())
        (target / f"{name}.{suffix}").write_bytes(render(content))
    empty = deck.template()
    # Reading the slides adds their list, which deckwright needs even when it is empty.
    assert not len(empty.slides)
    empty.save(template)


main()
