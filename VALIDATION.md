# Validation

Checks performed on Fedora KDE Plasma Wayland, 2026-12-19:

- 19 Rust tests pass, including replay of 640 events recorded from the Python
  lifecycle reference.
- An isolated real D-Bus session verifies the controller's method signatures,
  JSON validation, package validation, and compositor-only window reports.
- Rust formatting and Clippy with warnings denied pass.
- The KDE JavaScript mock verifies initial windows, window addition and removal,
  minimized windows, and periodic snapshots.
- Installer tests use temporary files and verify configuration preservation,
  repeated installation, and restoration of both lifecycle properties.
- Polkit tests check service/action/user restrictions and the active local desktop
  fallback needed by D-Bus activated processes.
- A live KDE observation run received healthy snapshots, exited cleanly, and
  unloaded its script without starting Android. One six-second idle sample of the
  optimized controller reported 4,064 KB resident memory and no CPU ticks at the
  measurement's resolution. These are not guaranteed steady-state bounds or
  Android/application resource measurements.

GitHub also passed the same automated checks: https://github.com/akshay-abraham/waydroid-on-demand/actions/runs/50468806755

Not yet verified:

- Installing the Polkit rule and modified Waydroid properties on the live system.
- Launching Economist from the installed managed shortcut.
- Actual last-window shutdown and reopening after shutdown.
- Concurrent Economist and Audible windows and minimized audio playback.

Those checks require running `python3 install.py` with administrator
authentication and having both Android apps installed. Automated state-machine
tests cover the decisions but do not substitute for those app checks.
