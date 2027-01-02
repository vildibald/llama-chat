"""Times of day and durations. A workbook has them as parts of a day, and only the number format of
the cell tells what they are."""

import re
from datetime import date, datetime, time, timedelta
from typing import Any

from openpyxl.utils.datetime import CALENDAR_WINDOWS_1900, to_excel

DAY = re.compile(r"\d{4}-\d{2}-\d{2}")
TIME = re.compile(r"(\d{1,5}):([0-5]\d)(?::([0-5]\d))?")
# What stands in a format code for itself: quoted texts, single characters, colors and languages.
# The hours in [hh] go on after 24.
LITERAL = re.compile(r'"[^"]*"|[\\_*].|\[(?!(?:h+|m+|s+)\])[^\]]*\]', re.IGNORECASE)
ELAPSED = re.compile(r"\[(h+|m+|s+)\]", re.IGNORECASE)
WORDS = re.compile(r"General|AM/PM|A/P", re.IGNORECASE)
SECONDS = 24 * 60 * 60


def is_time(code: str) -> bool:
    """Whether cells with this format show hours, minutes or seconds."""
    plain = WORDS.sub("", LITERAL.sub("", code.partition(";")[0])).lower()
    return "h" in plain or "s" in plain or "[m" in plain


def check_code(code: str) -> None:
    """Excel wants to repair a whole workbook when one format is broken."""
    plain = WORDS.sub("", ELAPSED.sub("h", LITERAL.sub("", code)))
    if any(one in plain for one in '"[]\\'):
        raise ValueError(f"the number format {code!r} is incomplete")
    if plain.count(";") > 3:
        raise ValueError(f"the number format {code!r} has more than four parts")
    if strange := {one for one in plain if one.isalpha() and one.lower() not in "ymdhseb"}:
        raise ValueError(
            f"the number format {code!r} needs quotes around texts such as {min(strange)!r}"
        )


def parse(text: str) -> float | None:
    """A time such as 8:30, or 30:00 for a duration, as a part of a day."""
    match = TIME.fullmatch(text.strip())
    if match is None:
        return None
    hours, minutes, seconds = (int(one or 0) for one in match.groups())
    return (hours * 3600 + minutes * 60 + seconds) / SECONDS


def moment(text: str, epoch: datetime) -> float | None:
    """A day with a time, such as 2026-05-01 08:30. Raises ValueError if there is no such day."""
    day, _, rest = text.strip().replace("T", " ").partition(" ")
    part = parse(rest)
    if part is None or part >= 1 or not DAY.fullmatch(day):
        return None
    return to_excel(date.fromisoformat(day), epoch) + part


def show(days: float) -> str:
    """The other way round, so that what was read can be written again."""
    total = round(abs(days) * SECONDS)
    hours, rest = divmod(total, 3600)
    minutes, seconds = divmod(rest, 60)
    sign = "-" if days < 0 and total else ""
    return f"{sign}{hours}:{minutes:02}" + (f":{seconds:02}" if seconds else "")


def readable(value: Any, epoch: datetime = CALENDAR_WINDOWS_1900) -> str:
    """What openpyxl makes of a cell with the format of a date or a time."""
    if isinstance(value, timedelta):
        return show(value.total_seconds() / SECONDS)
    if isinstance(value, time):
        return show(to_excel(value))
    if isinstance(value, datetime):
        value = nearest(value)
        if value.time() != time() and value.year <= 1904:
            # A sum of hours that is more than a day.
            return show(to_excel(value, epoch))
        if value.time() == time():
            return value.date().isoformat()
        return f"{value.date().isoformat()} {show(to_excel(value.time()))}"
    return value.isoformat()


def nearest(value: datetime) -> datetime:
    """Parts of a day are not exact."""
    return (value + timedelta(microseconds=500_000)).replace(microsecond=0)
