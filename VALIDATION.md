# Validation

Checks performed on Fedora KDE Plasma Wayland, 2026-12-19:

- 22 Rust tests pass, including replay of 640 events recorded from the Python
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

GitHub also passed the updated automated checks: https://github.com/akshay-abraham/waydroid-on-demand/actions/runs/50471269427

Additional live findings and fixes:

- The initial service activation file was not discovered until the session bus was
  reloaded. The installer now reloads D-Bus after writing it; a regression test
  checks that the file exists before reload.
- The installed launcher started Android and KDE reported an Economist window.
- A slow cold start delayed KDE reports. The controller now keeps watching rather
  than exiting, and pauses automatic shutdown while reports are stale.
- The user reported SurfaceFlinger crashes and flickering. System coredump metadata
  confirmed ABRT and SEGV failures, including failures before portrait resizing.
  Runtime forced resizing has been removed. Single-window compatibility with
  A single-window portrait retry completed boot in approximately 56 seconds and
  initially opened Economist, but the user subsequently reported further composer
  and SurfaceFlinger crashes. The brief observation was insufficient to establish
  stability. Default installation now restores the original display dimensions;
  portrait sizing is explicit opt-in. Baseline display retesting is in progress.
- The KDialog window was opened, updated and closed on the real desktop.
- Four installer tests cover configuration preservation, activation reload,
  portrait geometry selection and display-tool fallback.
- After restoring native display dimensions, Android reported an unresponsive
  System UI. Host measurements showed memory pressure and heavy Economist CPU use.
  Generated properties mixed NVIDIA/Nouveau Vulkan on renderD128 with SwiftShader
  EGL. Sysfs identified the primary Intel i915 GPU as renderD129. The new GPU
  selector pins that detected Intel node and removes conflicting overrides.
- Two additional temporary-file tests cover Intel selection, ignoring a lower
  numbered Nouveau node, configuration preservation, repeated apply, restore,
  and refusing to modify configuration when no suitable Intel node exists.
- On the live host, applying Intel selection generated `gbm`, `mesa`, and
  `intel_hasvk` with renderD129, preserving Houdini. Live startup is being checked.

Not yet verified:

- Display stability with the original dimensions restored after the reboot.
- Android internet connectivity: the supplied ping diagnostic ran while Android
  was stopped, so it did not establish whether routing or DNS is failing.

Those checks require running `python3 install.py` with administrator
authentication with Economist installed. Automated state-machine
tests cover the decisions but do not substitute for those app checks.
