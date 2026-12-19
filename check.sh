#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
cargo fmt --manifest-path rust/app/Cargo.toml --check
cargo test --locked --manifest-path rust/app/Cargo.toml
dbus-run-session -- env WAYDROID_TEST_DBUS=1 cargo test --locked --manifest-path rust/app/Cargo.toml dbus_contract
cargo clippy --locked --manifest-path rust/app/Cargo.toml --all-targets -- -D warnings
python3 -m unittest -v test_setup.py test_graphics.py
python3 -m py_compile install.py setup_system.py
node --check windows.js
node test_windows.js
