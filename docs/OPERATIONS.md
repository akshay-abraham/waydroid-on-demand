# Usage and troubleshooting

## Installation

From the repository directory:

```bash
cargo run --locked --release -- install
```

Use the generated **Economist (on demand)** shortcut. Waydroid's original shortcut
bypasses this integration. Apps, Android images and any required ARM translation
must already work in Waydroid. This is a source installation; prebuilt packages
are not provided.

The default uses one shared Android window and preserves the original display
dimensions. Optional settings, for compatible systems:

```bash
cargo run --locked --release -- install --portrait
cargo run --locked --release -- install --multi-window
```

These options can expose Waydroid display problems. Installation preserves app
data, ARM translation and the current GPU selection.

Register another installed app:

```bash
~/.local/share/waydroid-on-demand/waydroid-on-demand refresh com.example.app
```

## Sleep

A required systemd guard stops the container and verifies LXC `STOPPED` before
standard systemd sleep modes proceed. It blocks new starts during preparation
and cancels old queued launches. After waking, Android stays off until the next
shortcut click. Sleep closes Android apps and interrupts playback.

The container has a 60-second stop deadline; the guard has an 80-second deadline.
If stopping or verification fails, the sleep attempt fails and the reason is
recorded in the journal. No additional resident sleep process is used. Host GPU
resume problems may still require separate investigation.

## Graphics

On a hybrid-GPU laptop, explicitly select a detected Intel i915/xe render node:

```bash
cargo run --locked --release -- graphics intel
```

Restore the saved graphics settings:

```bash
cargo run --locked --release -- graphics restore
```

Both operations stop Android. The first selection saves a separate backup;
repeated selection preserves that original backup. App data and ARM translation
are preserved. Graphics selection remains in place after launcher uninstall.

## Audio

Android has a separate media-volume setting. While audio plays:

```bash
sudo waydroid shell -- cmd media_session volume --stream 3 --get
```

Choose a level within the reported range. For example, if the range is 0–15:

```bash
sudo waydroid shell -- cmd media_session volume --stream 3 --set 12
```

The launcher does not change volume automatically.

## Status and recovery

```bash
~/.local/share/waydroid-on-demand/waydroid-on-demand status
journalctl --user -t waydroid-on-demand -n 80 --no-pager
tail -n 80 ~/.local/state/waydroid-on-demand/controller.log
journalctl -u waydroid-on-demand-sleep.service -n 40 --no-pager
```

`status` does not activate a stopped controller. `quit` stops only the controller.
To stop Android manually when convenient:

```bash
waydroid session stop
sudo systemctl stop waydroid-container
```

## Uninstall

```bash
cargo run --locked --release -- uninstall
```

Uninstall stops Android, removes this integration and restores the saved lifecycle
and display settings. Apps, their data, ARM translation and GPU settings remain.
Android boot startup remains disabled.
