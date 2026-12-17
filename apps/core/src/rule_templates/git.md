+++
key = "git"
title = "Git changes"
tags = ["git", "review"]
enforcement = "advisory"
priority = 0
+++
# Git changes

Before committing, inspect the staged diff with `git diff --cached`.
Check for secrets, generated output and unrelated edits.

Stage only changes that belong together. Use partial staging for mixed files.
Rewriting shared history or force-pushing requires an explicit operator request.
