# Waydroid on demand

Open an Android app from KDE's application menu. Start Waydroid when needed and
stop it 15 seconds after the last Android window closes.

Built for **KDE Plasma 6 on Wayland**, initially tested on Fedora. The controller
is a Rust binary; KDE runs a small JavaScript window listener. Startup feedback uses
the existing KDialog utility: a progress indicator, status, and five recent live
log lines. It closes when the app appears and displays an error if startup fails.
Python is used only
by the installer, not by the running controller. Waydroid itself has its own Python
components, which this project does not replace.

## Behavior

- Opening a managed shortcut starts the Waydroid system service and launches the app.
- The default shortcut is Economist. Android uses one shared window for compatibility.
- The original display dimensions are preserved by default. No script forces a
  resize on a running Android display. Optional portrait sizing is available with
  `python3 install.py --portrait` for systems where that display configuration works.
- Minimized windows and windows on other desktops keep Android running.
- Closing the last Android window starts a 15-second shutdown delay.
- Reopening an app during that delay cancels shutdown.
- The controller exits after shutdown. Nothing from this project runs at login or boot.
- Laptop sleep stops Android first and verifies the container is stopped. Android
  stays off after waking until the next shortcut click.
- Missing or stale KDE reports never authorize shutdown. The controller keeps watching
  through slow cold starts and resumes when KDE reports recover.

This automates resource use between app sessions. It does not improve Android's
rendering speed or remove the costs of software graphics and ARM translation.

## Requirements

- KDE Plasma 6, Wayland, an initialized and working Waydroid installation.
- Rust 1.88 or newer and Cargo to build the executable; KDialog for startup feedback.
- Python 3 and its `dbus` and GObject bindings for the installer. Fedora's Waydroid
  installation normally provides these.
- `sudo` for the one-time system configuration.
- LXC's `/usr/bin/lxc-wait`, provided by the host's Waydroid/LXC installation,
  for pre-sleep verification.

Apps and their APKs are not distributed by this project.
This is currently a source-based installer, not an RPM, DEB, or standalone
release download. It requires the build tools and an already working Waydroid
installation; it does not install Android images or ARM translation for you.

## Build and check

```bash
cargo test --locked --manifest-path rust/app/Cargo.toml
cargo clippy --locked --manifest-path rust/app/Cargo.toml --all-targets -- -D warnings
cargo fmt --manifest-path rust/app/Cargo.toml --check
cargo build --locked --release --manifest-path rust/app/Cargo.toml
```

## Install

Close or save work in Android first: installation stops Android once to apply
single-window compatibility mode.

```bash
python3 install.py
```

Run this as your desktop user, **not with `sudo`**. It requests administrator
permission only for the system changes.

For a fresh checkout:

```bash
git clone https://github.com/akshay-abraham/waydroid-on-demand.git
cd waydroid-on-demand
python3 install.py
```

Then search your application menu for **Economist (on demand)**. Pin this shortcut
rather than the original Android shortcut.

Register any other installed Android app by package name:

```bash
~/.local/share/waydroid-on-demand/waydroid-on-demand refresh com.example.app
```

Waydroid regenerates its own shortcuts on startup. This project uses separate
`on-demand.*.desktop` files so those updates cannot overwrite its launch commands.

## What installation changes

- Installs the controller and window listener under `~/.local/share/waydroid-on-demand/`.
- Adds a user D-Bus activation file under `~/.local/share/dbus-1/services/` and
  reloads the session bus so the new launcher works immediately.
- Adds the app shortcuts under `~/.local/share/applications/`.
- Disables `persist.waydroid.multi_windows` in `/var/lib/waydroid/waydroid.cfg`.
  Separate Android windows are opt-in with `python3 install.py --multi-window`.
  Some Waydroid images have launch/resize loops that crash SurfaceFlinger in that mode.
- Restores the original `persist.waydroid.width` and `persist.waydroid.height`
  values from the first installation backup, removing this tool's later size
  overrides. `--portrait` explicitly opts into dimensions based on the current screen.
- Disables Waydroid's automatic container suspend while apps are open, so its
  display timeout cannot freeze minimized audio playback. This controller handles
  stopping Android after the last window closes.
- Preserves all other configuration, including SwiftShader and Houdini properties.
- Saves the previous configuration as `/var/lib/waydroid/waydroid.cfg.before-on-demand`.
- Disables `waydroid-container.service` at boot.
- Adds `/etc/polkit-1/rules.d/49-waydroid-on-demand.rules`.
- Installs a root-owned copy of the Rust binary at
  `/usr/local/libexec/waydroid-on-demand-sleep`, a required pre-sleep systemd unit,
  and a container-service drop-in that blocks starts during sleep preparation.

The Polkit rule permits the installing user's **active local desktop session** to
start and stop **only** `waydroid-container.service`, without a password. It grants
no general shell, arbitrary command, other service, or service-editing permission.
There is no additional privileged resident daemon.

## Sleep behavior

Closing the lid or choosing Sleep runs a short-lived Rust command before
`sleep.target`. It marks the transition, stops `waydroid-container.service`, and
uses `lxc-wait` to verify `STOPPED`. The package's container shutdown handler also
terminates the Android desktop session. This applies to suspend, hibernate and
other standard systemd sleep modes that use `sleep.target`.

Sleep preparation interrupts Android playback and closes its apps. If stopping
or verification fails, the required guard fails the sleep attempt rather than
claiming Android stopped. Commands have deadlines; the container service gets
up to 60 seconds to stop, and the guard has an 80-second startup deadline.

After waking (or failed preparation), a short Rust cleanup command releases the
start block. It never starts Android. A transition marker invalidates old queued
launches even if the desktop controller was frozen before it saw the transition.
The controller checks this marker in its existing event loop while running; there
is no additional timer, watcher process, Python runtime, or resident sleep daemon.
The guard's active systemd state during sleep has no process behind it.

The systemd guard executes only the root-owned binary, not the desktop user's
writable executable. It runs fixed stop/verification commands and does not add
any new Polkit permissions. The installer remains Python; sleep handling is Rust.

This avoids carrying an Android graphics session through sleep. It cannot repair
host GPU-driver resume failures; a real sleep/wake check is still required.

## How it works

```text
App shortcut → D-Bus activation → Rust controller → existing Waydroid service
                                      ↑
                         KDE window events + heartbeat
                                      ↓
               no Android windows for 15 seconds → stop → exit
```

KDE reports actual window IDs and app classes, including minimized windows. The
controller counts all Android windows, not only the first app it launches.
Android processes may survive window closure, so process counts are not used.

The listener also sends a snapshot every three seconds. This detects a broken
monitor and repairs snapshots taken during window-removal signals. The controller
uses a bounded event channel, coalesces duplicate startup requests, and waits for
the first app window before dispatching another startup request. Launch commands
have startup deadlines; system commands have timeouts. Logs rotate at about
500 KB with one backup. Application code forbids `unsafe` Rust.

## Diagnostics

### Dual-GPU laptops

Waydroid can automatically choose the lowest numbered render node even when that
node belongs to an unsuitable discrete GPU. To explicitly select a detected Intel
GPU and remove conflicting software-rendering overrides:

```bash
python3 graphics.py intel
```

This stops Android, saves a separate graphics backup, updates only the DRM/GPU
settings, and regenerates Waydroid's configuration. Houdini and app data are
preserved. Restore the previous graphics settings with:

```bash
python3 graphics.py restore
```

This GPU selection is separate from launcher installation and stays in place if
the launcher is uninstalled. It is not automatically applied on other machines.

### Quiet audio

Android has its own media volume in addition to the Linux output and application
volume. While audio is playing, check Android's current level and allowed range:

```bash
sudo waydroid shell -- cmd media_session volume --stream 3 --get
```

On the tested installation, Android was at 5 out of 15 even though Linux and the
Waydroid playback stream were at 100%. Raise Android's media volume to a level
within the reported range, for example:

```bash
sudo waydroid shell -- cmd media_session volume --stream 3 --set 12
```

Listen and adjust as needed. The launcher does not change volume automatically.

### Status and logs

```bash
~/.local/share/waydroid-on-demand/waydroid-on-demand status
tail -n 80 ~/.local/state/waydroid-on-demand/controller.log
journalctl --user -t waydroid-on-demand -n 80 --no-pager
waydroid status
systemctl is-active waydroid-container.service
systemctl is-enabled waydroid-container.service
systemctl is-enabled waydroid-on-demand-sleep.service
journalctl -u waydroid-on-demand-sleep.service -n 40 --no-pager
```

`status` does not start the helper if it is stopped. To stop only the controller
and leave Android alone, use the same command with `quit` instead of `status`.

If monitoring fails, stop Android manually when convenient:

```bash
waydroid session stop
sudo systemctl stop waydroid-container
```

## Uninstall

From this source directory:

```bash
python3 install.py --uninstall
```

Uninstall stops Android, removes this project's launchers, activation file,
controller and Polkit rule, and restores the previous multi-window and suspend properties.
It also removes the sleep guard, root-owned executable, and managed container
drop-in, then reloads systemd.
Your Android apps, downloaded books, application data, graphics settings, and ARM
translation remain installed. Boot startup remains disabled.

## Validation limits

Automated tests cover lifecycle decisions and controller input handling. Actual
KDE window tracking, app startup, playback, and shutdown must also be checked on
the target desktop. New Waydroid image versions may have separate multi-window
compatibility issues. This project does not claim compatibility with every app,
Waydroid release, desktop, GPU, or Android media service.

The uninstalled Python draft is retained under `rust/reference/` solely for
behavioral comparison. It is not installed or used as a runtime fallback.
