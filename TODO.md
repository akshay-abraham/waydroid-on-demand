# Status

Project: `~/waydroid-on-demand`.

## Complete

- [x] Inspect Fedora KDE Wayland and existing Waydroid installation.
- [x] Define shared-container lifecycle and minimize/close behavior.
- [x] Write and pass ten Python reference lifecycle tests.
- [x] Write Rust controller and lifecycle policy.
- [x] Write KDE window monitor and installer draft.
- [x] Move project from Downloads to home.
- [x] Confirm GitHub CLI authentication after network permission update.

## In progress

- [x] Compile Rust; run tests, formatter, and Clippy.
- [x] Exercise private D-Bus integration and startup/shutdown races.
- [x] Check the window monitor against the live KDE desktop.
- [x] Update installer to deploy the Rust binary.
- [x] Preserve working graphics/ARM settings and verify rollback.
- [x] Add README, license, automated checks, and install/uninstall documentation.
- [x] Create GitHub repository and make it public at the user's request.
- [x] Push the checked source and verify GitHub checks (run 50468806755 passed).

## Desktop validation

- [x] Install initial integration.
- [x] Apply updated single-window portrait configuration and startup dialog.
- [x] Start Economist from the new shortcut (D-Bus discovery fixed).
- [ ] Verify minimizing keeps Android running and closing the last window stops it.
- [ ] Verify sustained Economist startup with original display dimensions; the
  short portrait-mode check was followed by further compositor crashes.
- [ ] Diagnose Android internet connectivity after stable startup.
- [x] Build and live-test the simple KDialog startup/log window.
- [x] Measure controller memory and CPU on the real session (brief idle sample; see VALIDATION.md).

The updated integration is installed. Portrait overrides have been removed for
display recovery. Internet diagnosis and a sustained stability check remain pending.
