#!/usr/bin/env sh
# SPDX-License-Identifier: MIT OR Apache-2.0
# Fails if any tracked Rust source file lacks the required SPDX header on line 1.
set -eu
HEADER='// SPDX-License-Identifier: MIT OR Apache-2.0'
status=0
for f in $(git ls-files '*.rs'); do
    first=$(head -n 1 "$f" | tr -d '\r')
    if [ "$first" != "$HEADER" ]; then
        echo "missing SPDX header: $f" >&2
        status=1
    fi
done
if [ "$status" -eq 0 ]; then echo "SPDX check passed"; fi
exit "$status"
