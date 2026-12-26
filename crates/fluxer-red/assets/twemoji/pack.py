"""python3 pack.py /path/to/fluxer/fluxer_static/emoji (official commit 7369c27bfe53dbfe65fba534ef27d79b4291aeab)."""

import gzip
from pathlib import Path
import shutil
import sys

source = Path(sys.argv[1])
out = Path(__file__).parent
for name in ("NOTICE.md", "LICENSE"):
    shutil.copyfile(source / name, out / name)

files = sorted(source.glob("*.svg"))
assert len(files) == 3979
with (out / "index.txt").open("w", encoding="utf8", newline="\n") as index, (
    out / "emoji.gz"
).open("wb") as data:
    for i in range(0, len(files), 32):
        group = files[i:i + 32]
        keys = ["".join(chr(int(c, 16)) for c in p.stem.split("-")) for p in group]
        raw = b"\0".join(p.read_bytes() for p in group)
        block = gzip.compress(raw, compresslevel=9, mtime=0)
        print(len(block), *keys, file=index)
        data.write(block)
