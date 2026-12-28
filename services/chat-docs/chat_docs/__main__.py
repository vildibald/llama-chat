"""python -m chat_docs: runs the server, with settings from environment variables."""

import logging
import os
import sys
from pathlib import Path

import uvicorn

from .server import app
from .tools import make_tools


def main() -> None:
    logging.basicConfig(
        level=logging.INFO, format="%(asctime)s %(levelname)s %(name)s: %(message)s"
    )
    # It logs every request.
    logging.getLogger("mcp").setLevel(logging.WARNING)
    key = os.environ.get("CHAT_DOCS_KEY", "")
    if not key:
        sys.exit("CHAT_DOCS_KEY is not set")
    host, _, port = os.environ.get("CHAT_DOCS_LISTEN", "0.0.0.0:8090").rpartition(":")
    if not host or not port.isdecimal():
        sys.exit("CHAT_DOCS_LISTEN must be an address and a port, such as 0.0.0.0:8090")
    folder = os.environ.get("CHAT_DOCS_TEMPLATES")
    if folder and not Path(folder).is_dir():
        sys.exit(f"CHAT_DOCS_TEMPLATES: {folder} is not a folder")
    try:
        tools = make_tools(Path(folder) if folder else None)
    except ValueError as error:
        sys.exit(str(error))
    uvicorn.run(app(tools, key), host=host.strip("[]"), port=int(port), access_log=False)


main()
