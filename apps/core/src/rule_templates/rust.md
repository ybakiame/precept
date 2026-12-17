+++
key = "rust"
title = "Rust changes"
tags = ["rust", "review"]
enforcement = "advisory"
priority = 0
+++
# Rust changes

When changing Rust behavior or validation, add a regression test in the crate
that owns the behavior. Run formatting and strict Clippy for the affected workspace.

Propagate unexpected errors to the caller. Use a fallback only when the API
defines one and a test covers that case.
