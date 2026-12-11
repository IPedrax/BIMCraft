#!/usr/bin/env python3
"""Translate empty gettext entries via a LibreTranslate-compatible API.

Install polib first: python -m pip install polib
See --help for usage. Translations are marked fuzzy by default so they fall
back to English until a human reviews them; use --accept only if you intend
to publish machine translations without that review.
"""

from __future__ import annotations

import argparse
import collections
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

try:
    import polib
except ImportError:
    raise SystemExit("Missing dependency: install it with `python -m pip install polib`.")

PLACEHOLDER_RE = re.compile(r"\{[^{}]*\}")


def translate(text: str, *, endpoint: str, source: str, target: str, api_key: str | None) -> str:
    """Send one protected string to a LibreTranslate-compatible endpoint."""
    placeholders: list[str] = []

    def protect(match: re.Match[str]) -> str:
        token = f"BIMCRAFTPH{len(placeholders):04d}TOKEN"
        placeholders.append(match.group(0))
        return token

    protected = PLACEHOLDER_RE.sub(protect, text)
    url = endpoint.rstrip("/")
    if not url.endswith("/translate"):
        url += "/translate"

    payload: dict[str, str] = {
        "q": protected,
        "source": source,
        "target": target,
        "format": "text",
    }
    if api_key:
        payload["api_key"] = api_key

    request = urllib.request.Request(
        url,
        data=urllib.parse.urlencode(payload).encode("utf-8"),
        headers={"Content-Type": "application/x-www-form-urlencoded"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            result = json.loads(response.read().decode("utf-8"))
    except (urllib.error.URLError, TimeoutError, UnicodeDecodeError, json.JSONDecodeError) as exc:
        raise RuntimeError(f"Translation request failed: {exc}") from exc

    translated = result.get("translatedText") if isinstance(result, dict) else None
    if not isinstance(translated, str):
        raise RuntimeError("Translation API response has no string `translatedText` field")

    for index, original in enumerate(placeholders):
        token = f"BIMCRAFTPH{index:04d}TOKEN"
        if translated.count(token) != 1:
            raise RuntimeError(f"Translation changed or dropped placeholder {original!r}")
        translated = translated.replace(token, original)

    if collections.Counter(PLACEHOLDER_RE.findall(text)) != collections.Counter(PLACEHOLDER_RE.findall(translated)):
        raise RuntimeError("Translation did not preserve the source placeholders")
    return translated


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog", help="gettext PO file to process, e.g. translations/ui/pl.po")
    parser.add_argument("--endpoint", required=True, help="LibreTranslate-compatible server URL")
    parser.add_argument("--source", default="en", help="source language code (default: en)")
    parser.add_argument("--target", default="pl", help="target language code (default: pl)")
    parser.add_argument("--api-key", default=os.environ.get("LIBRETRANSLATE_API_KEY"), help="API key; defaults to LIBRETRANSLATE_API_KEY")
    parser.add_argument("--write", action="store_true", help="write changes back to the PO file; otherwise preview only")
    parser.add_argument("--accept", action="store_true", help="do not mark new machine translations fuzzy (review before using)")
    args = parser.parse_args()

    try:
        catalog = polib.pofile(args.catalog)
    except (OSError, polib.POFileError) as exc:
        print(f"Cannot read {args.catalog}: {exc}", file=sys.stderr)
        return 2

    pending = [entry for entry in catalog if not entry.obsolete and not entry.msgstr.strip() and entry.msgid]
    if not pending:
        print("No empty translations found.")
        return 0

    print(f"Found {len(pending)} empty entries. Sending their English text to {args.endpoint}.")
    print("Do not use an endpoint you trust with this catalog's contents.")

    translations: list[tuple[polib.POEntry, str]] = []
    try:
        for entry in pending:
            result = translate(
                entry.msgid,
                endpoint=args.endpoint,
                source=args.source,
                target=args.target,
                api_key=args.api_key,
            )
            translations.append((entry, result))
    except RuntimeError as exc:
        print(exc, file=sys.stderr)
        print("No changes written.", file=sys.stderr)
        return 1

    for entry, result in translations:
        print(f"{entry.msgid!r} -> {result!r}")
        entry.msgstr = result
        if not args.accept and "fuzzy" not in entry.flags:
            entry.flags.append("fuzzy")

    if args.write:
        catalog.save(args.catalog)
        print(f"Wrote {len(translations)} translations to {args.catalog}.")
        if not args.accept:
            print("New entries are marked fuzzy and will fall back to English until reviewed.")
    else:
        print("Preview only; pass --write to save. Newly translated entries will be fuzzy by default.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
