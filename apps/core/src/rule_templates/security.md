+++
key = "security"
title = "Security boundaries"
tags = ["security", "review"]
enforcement = "advisory"
priority = 0
+++
# Security boundaries

Before a file or process operation, check its target and scope against the
authority granted by the caller. Keep these checks in the operation itself,
even when a cooperative hook runs first.

For diagnostics, report an error category and counts. Omit credentials,
personal paths, raw conversations and preference values.
