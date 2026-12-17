+++
key = "testing"
title = "Testing changes"
tags = ["testing", "review"]
enforcement = "advisory"
priority = 0
+++
# Testing changes

When behavior changes, test the smallest layer that can demonstrate the result.
Use pure tests for parsing, validation and state transitions. Exercise user flows
through named headless controls.

For native window or input behavior, run a native check or mark it untested.
Report the exact commands and distinguish headless results from native results.
