Precept macOS preview - development build, not a release

This archive is built by the Release workflow as a workflow artifact only. It
is signed ad hoc, not notarized, has no installer, background service or
update channel, and carries no support claim. It exists to try Precept on a
Mac or a macOS virtual machine of the archive's architecture.

Layout
  Precept.app                         the Desktop
  Precept.app/Contents/MacOS/preceptd       local daemon; the only Profile write owner
  Precept.app/Contents/MacOS/precept        operator CLI
  Precept.app/Contents/MacOS/precept-mcp    project-bound MCP stdio server
  Precept.app/Contents/MacOS/precept-hook   session-start and pre-tool hook helper
  LICENSE.txt                         Apache License 2.0 (Copyright 2026 ybakiame)

Before first use
Move Precept.app to Applications, then clear the download quarantine the
ad hoc signature does not lift (macOS refuses to open the app otherwise):
  xattr -dr com.apple.quarantine /Applications/Precept.app

Start
Open Precept. In Runtime checks, This computer, press Start daemon: the
Desktop runs the preceptd inside the app in the background with its private
state in ~/.local/state/precept, and connects once it answers. The daemon
keeps running after the Desktop quits; stop it with
  pkill -x preceptd

The daemon never creates a Profile or enables writes by itself.
