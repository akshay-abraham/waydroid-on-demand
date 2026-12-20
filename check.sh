#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
cargo fmt --check
cargo test --locked
dbus-run-session -- env WAYDROID_TEST_DBUS=1 cargo test --locked dbus_contract
cargo clippy --locked --all-targets -- -D warnings
node --check assets/windows.js
node tests/windows.js
