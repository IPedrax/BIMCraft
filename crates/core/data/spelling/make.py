#!/usr/bin/env python3
"""Makes english.txt.gz from an unpacked SCOWL (http://wordlist.aspell.net): python3 make.py scowl-2020.12.07

A line is a word, then who spells it so (`<` American, `>` British, `=` both), then how common it is: 0, the most, to 7.
Left out: Australian and Canadian lists, variants, possessives and what is rarer than SCOWL's level 60."""
import gzip
import pathlib
import sys
import unicodedata

LEVELS = ["10", "20", "35", "40", "50", "55", "60"]
KINDS = ["words", "upper", "contractions", "proper-names", "abbreviations"]
here = pathlib.Path(__file__).parent
found = {}
for by, lists in {"=": ["english"], "<": ["american"], ">": ["british", "british_z"]}.items():
    for name in lists:
        for kind in KINDS:
            for rank, level in enumerate(LEVELS):
                path = pathlib.Path(sys.argv[1], "final", f"{name}-{kind}.{level}")
                if not path.exists():
                    continue
                for word in path.read_text("iso-8859-1").split():
                    if word.endswith("'s") or not word.replace("'", "").isalpha():
                        continue
                    was = found.get(word)
                    if was is None:
                        found[word] = (by, rank)
                    else:
                        found[word] = (by if was[0] == by else "=", min(rank, was[1]))
def plain(word):
    return "".join(c for c in unicodedata.normalize("NFD", word) if not unicodedata.combining(c))


# A word with an accent is as often written without: cafe, facade.
for word, how in list(found.items()):
    found.setdefault(plain(word), how)
for line in (here / "building.txt").read_text().splitlines():
    if line and not line.startswith("#") and found.get(line, ("",))[0]:
        print("already in the list:", line, file=sys.stderr)
text = "".join(f"{w}{by}{rank}\n" for w, (by, rank) in sorted(found.items()))
(here / "english.txt.gz").write_bytes(gzip.compress(text.encode(), 9, mtime=0))
print(len(found), "words")
