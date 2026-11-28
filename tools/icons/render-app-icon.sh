#!/usr/bin/env bash
# Renders the Desktop's app icon from its SVG drawings into
# apps/ui/assets/precept.ico: 16, 20 and 24 px from the small drawing
# (heavier strokes), 32 to 256 px from the full one. Needs resvg and
# ImageMagick; run it after changing apps/ui/design/icon/*.svg and commit
# the .ico with them (the build embeds it; it never renders).
set -euo pipefail
repo=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
design="$repo/apps/ui/design/icon"
out="$repo/apps/ui/assets/precept.ico"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
pngs=()
for size in 16 20 24 32 40 48 64 256; do
  source="$design/app.svg"
  ((size <= 24)) && source="$design/app-small.svg"
  resvg -w "$size" -h "$size" "$source" "$work/$size.png"
  pngs+=("$work/$size.png")
done
mkdir -p "$(dirname "$out")"
# One PNG entry per size, exactly as rendered (Windows reads PNG entries at
# every size): a 6-byte header, a 16-byte directory entry each, then the data.
python3 - "$out" "${pngs[@]}" <<'PY'
import struct, sys
out, files = sys.argv[1], sys.argv[2:]
images = [open(f, "rb").read() for f in files]
sizes = [struct.unpack(">II", png[16:24])[0] for png in images]
head = struct.pack("<HHH", 0, 1, len(images))
offset = 6 + 16 * len(images)
entries = b""
for size, png in zip(sizes, images):
    side = 0 if size >= 256 else size
    entries += struct.pack("<BBBBHHII", side, side, 0, 0, 1, 32, len(png), offset)
    offset += len(png)
with open(out, "wb") as f:
    f.write(head + entries + b"".join(images))
PY
echo "wrote ${out#"$repo"/}"
