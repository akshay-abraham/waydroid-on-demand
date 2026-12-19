# Implementation map

- Lifecycle policy: Python reference characterized by ten tests; Rust implementation in app/src/policy.rs.
- Runtime: standalone Rust D-Bus service/client in app/src/main.rs.
- Kept: windows.js (KDE's scripting API), install.py and setup_system.py (one-time setup).
- Reference: reference/ contains the uninstalled Python runtime draft and tests.
- Validation: Rust unit tests, replayed policy traces, private D-Bus integration,
  JavaScript mock, fmt and Clippy. Actual KDE windows require the user's desktop.
- No production Python cutover: the original was a new, uninstalled draft.
