"""The parts of an Office file. Those that nobody touches are written back byte for byte."""

import posixpath
import zipfile
from collections.abc import Iterator
from hashlib import sha256
from io import BytesIO
from typing import Any

from lxml import etree

RELATIONS = "{http://schemas.openxmlformats.org/package/2006/relationships}"
TYPES = "{http://schemas.openxmlformats.org/package/2006/content-types}"
LINKS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
CONTENT_TYPES = "[Content_Types].xml"


def parse(content: bytes) -> Any:
    """Without anything from outside of the file."""
    parser = etree.XMLParser(resolve_entities=False, no_network=True, load_dtd=False)
    return etree.fromstring(content, parser)


class Package:
    def __init__(self, content: bytes) -> None:
        self.trees: dict[str, Any] = {}
        self.before: dict[str, bytes] = {}
        with zipfile.ZipFile(BytesIO(content)) as archive:
            self.parts = {
                entry.filename: archive.read(entry)
                for entry in archive.infolist()
                if not entry.is_dir()
            }

    def tree(self, name: str) -> Any:
        """The part as elements. What changes in them is saved."""
        if name not in self.trees:
            self.trees[name] = parse(self.parts[name])
            self.before[name] = digest(self.trees[name])
        return self.trees[name]

    def add(self, name: str, content: bytes, kind: str) -> None:
        self.parts[name] = content
        self.tree(CONTENT_TYPES).append(
            etree.Element(f"{TYPES}Override", PartName=f"/{name}", ContentType=kind)
        )

    def kind(self, name: str) -> str:
        types = self.tree(CONTENT_TYPES)
        for one in types.iter(f"{TYPES}Override"):
            if one.get("PartName", "").lower() == f"/{name}".lower():
                return one.get("ContentType")
        end = name.rpartition(".")[2].lower()
        for one in types.iter(f"{TYPES}Default"):
            if one.get("Extension", "").lower() == end:
                return one.get("ContentType")
        return ""

    def remove(self, name: str) -> None:
        del self.parts[name]
        self.trees.pop(name, None)
        for one in list(self.tree(CONTENT_TYPES).iter(f"{TYPES}Override")):
            if one.get("PartName") == f"/{name}":
                one.getparent().remove(one)

    def relations(self, name: str) -> Iterator[tuple[Any, str, str]]:
        """Each with its element, its kind and the part that it leads to."""
        path = relations_of(name)
        if path not in self.parts:
            return
        for one in list(self.tree(path)):
            if isinstance(one.tag, str) and one.get("TargetMode") != "External":
                target = one.get("Target", "")
                target = posixpath.normpath(posixpath.join("/", posixpath.dirname(name), target))
                yield one, one.get("Type", "").rpartition("/")[2], target.lstrip("/")

    def relate(self, name: str, target: str, kind: str) -> str:
        path = relations_of(name)
        if path not in self.parts:
            self.parts[path] = f'<Relationships xmlns="{RELATIONS[1:-1]}"/>'.encode()
        tree = self.tree(path)
        used = {one.get("Id") for one in tree}
        number = next(n for n in range(1, len(used) + 2) if f"rId{n}" not in used)
        etree.SubElement(
            tree,
            f"{RELATIONS}Relationship",
            Id=f"rId{number}",
            Type=f"{LINKS}/{kind}",
            Target=f"/{target}",
        )
        return f"rId{number}"

    def reachable(self) -> set[str]:
        found, left = set(), [""]
        while left:
            for _, _, target in self.relations(left.pop()):
                if target in self.parts and target not in found:
                    found.add(target)
                    left.append(target)
        return found

    def free_name(self, pattern: str) -> str:
        return next(name for n in range(1, 100_000) if (name := pattern % n) not in self.parts)

    def save(self) -> bytes:
        out = BytesIO()
        with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
            for name, content in self.parts.items():
                if name in self.trees and digest(self.trees[name]) != self.before[name]:
                    content = etree.tostring(
                        self.trees[name], xml_declaration=True, encoding="UTF-8", standalone=True
                    )
                archive.writestr(name, content)
        return out.getvalue()


def digest(tree: Any) -> bytes:
    return sha256(etree.tostring(tree)).digest()


def relations_of(name: str) -> str:
    folder, _, file = name.rpartition("/")
    return f"{folder}/_rels/{file}.rels".lstrip("/")
