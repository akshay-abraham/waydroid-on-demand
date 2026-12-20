# Waydroid on demand

Open Android apps from KDE's application menu. Android runs while you need it,
then shuts down when you're finished.

```mermaid
flowchart LR
    A[Open app] --> B[Android starts]
    B --> C[Use app]
    C --> D[Close last window]
    D -->|15 seconds| E[Android stops]
```

- Minimized apps keep running.
- Startup progress and recent logs appear in a small dialog.
- Laptop sleep stops Android first. It stays off after waking.
- Nothing from this helper starts at boot or login.

## Install

Requires KDE Plasma 6 on Wayland, a working Waydroid installation, KDialog,
Cargo with toolchain 1.88+, sudo and LXC. Tested on Fedora KDE.

```bash
git clone https://github.com/akshay-abraham/waydroid-on-demand.git
cd waydroid-on-demand
cargo run --locked --release -- install
```

Run as your desktop user. Setup requests sudo and closes Android once. Then open
**Economist (on demand)** from your application menu.

[Usage and troubleshooting](docs/OPERATIONS.md) ·
[Development and validation](docs/DEVELOPMENT.md)

[MIT License](LICENSE)
