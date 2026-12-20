# Development

## Build and check

```bash
cargo build --locked --release
./check.sh
```

Checks require Cargo, rustfmt, Clippy, Node and `dbus-run-session`. The production
host additionally needs systemd, KDE Plasma 6 on Wayland, KDialog, GNU coreutils,
sudo and Waydroid/LXC, including `/usr/bin/lxc-wait`.

For an isolated desktop monitor check, close Android and wait for the controller
to exit, then run:

```bash
cargo run --locked --release -- monitor-check
```

This starts no Android app, samples the controller briefly, and unloads its KDE
listener before exiting.

## Layout

| Path | Responsibility |
| --- | --- |
| `src/main.rs`, `src/policy.rs` | D-Bus activation, launch queue and window lifecycle |
| `src/progress.rs` | KDialog startup feedback |
| `src/sleep.rs` | Pre-sleep shutdown verification and transition markers |
| `src/installer.rs`, `src/setup.rs` | Installation, configuration and GPU selection |
| `src/monitor_check.rs` | Explicit live desktop diagnostic |
| `assets/` | KWin listener and Polkit rule template |
| `systemd/` | Sleep unit and container-service drop-in |
| `tests/` | Host-integration tests and recorded behavior fixtures |

## Invariants

- Minimized windows count. Closing the last Android window starts a 15-second
  shutdown delay; reopening cancels it. Stale KDE reports never authorize shutdown.
- Startup work is bounded and serialized. Do not infer app closure from process exit.
- Stop Android before sleep, verify `STOPPED`, cancel stale launch requests, and
  never automatically reopen Android after waking.
- Preserve app data, Houdini, unrelated INI properties, first-install backups and
  original display dimensions. Never force a live Android resize by default.
- Root paths are fixed; environment variables cannot redirect administrative writes.
  The sleep service executes a separate root-owned binary. Polkit permits only the
  installing user's active local desktop to start/stop the container service.
- Configuration writes preserve metadata and replace files atomically. Reject
  malformed or ambiguous input before modification. Application code forbids unsafe.
- Keep publications, private app data and runtime logs out of Git.

## Installed integration

User files live under `XDG_DATA_HOME` (default `~/.local/share`): the executable,
listener, D-Bus activation file and managed `on-demand.*.desktop` shortcuts.
Administrative files are the Polkit rule, a sleep executable under
`/usr/local/libexec`, the sleep unit, and the managed container-service drop-in.
Android boot startup is disabled. There is no additional resident privileged daemon.

The original configuration backup is
`/var/lib/waydroid/waydroid.cfg.before-on-demand`. GPU selection uses the independent
`waydroid.cfg.before-intel-selection` backup. Uninstall restores managed lifecycle
and display keys while preserving graphics settings.

## Validation and limits

Validated on Fedora KDE Plasma Wayland, 2026-12-20:

- 36 unit tests, including 640 recorded lifecycle events and 18 setup cases.
- External comparison replayed all 18 setup cases against both implementations,
  with no unstable recordings. Fixtures remain as native regression tests.
- Formatting, Clippy, private D-Bus checks, Polkit scope and KDE listener tests pass.
- A native live-monitor sample received healthy snapshots and unloaded cleanly:
  approximately 4,300 KB RSS and no measured CPU ticks over six seconds. This
  describes the helper only and is not a steady-state or Android usage guarantee.
- An isolated systemd test verified ordering, cleanup and failure blocking without
  suspending the laptop. The sleep guard's deployed ownership and dependencies
  were checked; a real sleep/wake cycle remains to be observed.
- Live installation completed successfully. Both installed executables match the
  checked release build, the sleep executable is root-owned, the obsolete setup
  helper is absent, and Intel rendering and ARM translation settings are preserved.
- [GitHub checks](https://github.com/akshay-abraham/waydroid-on-demand/actions/runs/50561011973)
  passed for the implementation and repository layout.

Remaining live checks: a real sleep/wake cycle, sustained app stability, and
minimize/last-window-close behavior on the current configuration. Earlier logs
included input timeouts, memory pressure, an Android `reboot,vold-failed` shutdown,
and host graphics faults around resume. A redirect trigger is unconfirmed.
Other desktops, distributions and Waydroid image combinations are unverified.
