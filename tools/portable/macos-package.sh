#!/usr/bin/env bash
# Builds the unsigned macOS preview: Precept.app (the layout `nsh package
# --target macos` writes) around the Desktop binary, with the daemon, CLI, MCP
# server and hook helper beside it in Contents/MacOS, signed ad hoc and zipped
# with ditto. Runs on a macOS host with Xcode's command line tools.
#
#   tools/portable/macos-package.sh <version> <build> <rust-target> <out-dir>
#
# The Desktop has its own entry (launch options, IPC inputs, window
# attributes), so it is built with cargo rather than through nsh's host.
set -euo pipefail
version=${1:?version} build=${2:?build} target=${3:?rust target} out=${4:?out dir}
case $target in
x86_64-apple-darwin) arch=x86_64 ;;
aarch64-apple-darwin) arch=arm64 ;;
*) echo "unsupported target $target" >&2; exit 2 ;;
esac
repo=$(cd "$(dirname "$0")/../.." && pwd)
cd "$repo"

cargo build --release --locked --target "$target" -p preceptd -p precept -p precept-mcp --bins
cargo build --release --locked --target "$target" \
  --manifest-path apps/Cargo.toml -p precept-ui --features native --bin precept-desktop

work=$(mktemp -d)
app="$work/Precept.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "apps/target/$target/release/precept-desktop" "$app/Contents/MacOS/"
for b in preceptd precept precept-mcp precept-hook; do
  cp "target/$target/release/$b" "$app/Contents/MacOS/"
done

# AppIcon.icns from the 1024 px source (artwork inset as macOS icons are).
iconset="$work/AppIcon.iconset"
mkdir -p "$iconset"
src=apps/ui/assets/precept-macos.png
for size in 16 32 128 256 512; do
  sips -z $size $size "$src" --out "$iconset/icon_${size}x${size}.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) "$src" --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"

cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Precept</string>
  <key>CFBundleDisplayName</key><string>Precept</string>
  <key>CFBundleIdentifier</key><string>org.precept.operator</string>
  <key>CFBundleExecutable</key><string>precept-desktop</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$build</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist"

# Every executable must be this architecture.
for f in "$app"/Contents/MacOS/*; do
  file "$f"
  lipo -archs "$f" | grep -qx "$arch" || { echo "$f is not $arch" >&2; exit 1; }
done

# Smoke: the packaged daemon starts on macOS, answers the packaged CLI and
# creates a Profile,
# from a fresh private state like the Desktop's Start (x86_64 under Rosetta
# on an Apple silicon runner; skipped with a warning where it is missing).
if arch -"$arch" /usr/bin/true 2>/dev/null; then
  # The physical path: macOS's /tmp is a link, and a Profile path refuses links.
  smoke=$(cd "$(mktemp -d /tmp/psmoke.XXXX)" && pwd -P)
  chmod 700 "$smoke"
  mkdir -m 700 "$smoke/state"
  rt="$smoke/state/runtime"
  "$app/Contents/MacOS/preceptd" --state-dir "$smoke/state" --runtime-dir "$rt" \
    --endpoint "$rt/control.sock" >"$smoke/daemon.log" 2>&1 &
  daemon=$!
  ok=
  for _ in $(seq 1 60); do
    if "$app/Contents/MacOS/precept" --runtime-dir "$rt" --endpoint "$rt/control.sock" health >/dev/null 2>&1; then
      ok=1
      break
    fi
    kill -0 "$daemon" 2>/dev/null || break
    sleep 0.25
  done
  # The Profile is written with an atomic no-replace rename: create one in
  # the private state and see it selected (the Desktop's first step).
  created=
  if [[ -n $ok ]] && "$app/Contents/MacOS/precept" --runtime-dir "$rt" --endpoint "$rt/control.sock" \
    profile create "$smoke/state/profile.sqlite3" >"$smoke/create.log" 2>&1 &&
    "$app/Contents/MacOS/precept" --runtime-dir "$rt" --endpoint "$rt/control.sock" profile info |
    grep -q '"selected":true'; then
    created=1
  fi
  kill "$daemon" 2>/dev/null || true
  wait "$daemon" 2>/dev/null || true
  if [[ -z $ok || -z $created ]]; then
    echo "::error::the packaged preceptd did not answer or create a Profile on macOS"
    cat "$smoke/daemon.log" "$smoke/create.log" >&2 2>/dev/null || true
    exit 1
  fi
  echo "smoke: preceptd answered and created a Profile"
  rm -rf "$smoke"
else
  echo "::warning::cannot run $arch binaries on this runner; daemon smoke skipped"
fi

# Ad hoc: runs where the quarantine flag is cleared; not notarized.
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"

# One folder: the app with its README and licence, zipped with ditto (it
# keeps the signature's extended attributes).
folder="$work/Precept"
mkdir -p "$folder"
mv "$app" "$folder/"
cp tools/portable/README-macos.txt "$folder/README.txt"
cp LICENSE "$folder/LICENSE.txt"
mkdir -p "$out"
zip="$out/precept-$version-macos-$arch-preview.zip"
ditto -c -k --keepParent "$folder" "$zip"
shasum -a 256 "$zip"
