# Current state

The Rust controller replaces a new, uninstalled Python prototype. The runtime is
standalone; Python is used only by the installer and reference recordings.

Core checks: 19 Rust tests; 640 Python-reference lifecycle events; private D-Bus
method/sender validation; JavaScript window-listener mock; installer configuration
preservation and rollback; Rust formatting and Clippy with warnings denied.

The desktop/system integration has not been installed. It needs one administrator
authentication through `python3 install.py`. Only that setup changes the Waydroid
configuration and adds the narrow service-control Polkit rule.

See ../TODO.md for installation and live app validation status.
