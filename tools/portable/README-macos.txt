Precept macOS x86_64 preview - development build, not a release

This archive is built by the Release workflow as a workflow artifact only. It
is unsigned and not notarized, has no installer, background service or update
channel, and carries no support claim. It exists to try Precept on an Intel
Mac or an x86_64 macOS virtual machine.

Layout
  bin/preceptd          local daemon; the only Profile write owner
  bin/precept           operator CLI
  bin/precept-mcp       project-bound MCP stdio server
  bin/precept-hook      session-start and pre-tool hook helper
  bin/precept-desktop   the Desktop (a bare binary, not an .app bundle)
  LICENSE.txt           Apache License 2.0 (Copyright 2026 ybakiame)

Before first use
Extract into a new private directory, then clear the download quarantine the
unsigned binaries carry (macOS refuses to run them otherwise):
  mkdir -m 700 ~/precept-preview && tar -xzf precept-*-macos-x86_64.tar.gz -C ~/precept-preview
  xattr -dr com.apple.quarantine ~/precept-preview

State lives outside this directory, in a private directory (mode 0700):
  install -d -m 700 ~/Library/Application\ Support/precept-preview

Start (from ~/precept-preview, with S set to that state directory)
  S=~/Library/Application\ Support/precept-preview
  ./bin/preceptd --state-dir "$S" --runtime-dir "$S/runtime" --endpoint "$S/runtime/control.sock"
In another terminal:
  ./bin/precept --runtime-dir "$S/runtime" --endpoint "$S/runtime/control.sock" health
  ./bin/precept-desktop --runtime-dir "$S/runtime" --endpoint "$S/runtime/control.sock"

The daemon never creates a Profile or enables writes by itself. Stop it with
Ctrl+C in its terminal.
