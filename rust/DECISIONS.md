# Decisions

Accepted from the user conversation, 2026-12-19:

- Replace the uninstalled Python runtime draft with a standalone Rust controller.
- Target this Fedora KDE Plasma Wayland desktop, using the existing Waydroid CLI.
- One shared Android container; minimize keeps apps alive; closing the final Android
  window stops the session and service after 15 seconds.
- Preserve the working software rendering and ARM translation settings.
- No boot service for the controller. D-Bus activation starts it on demand.
- Keep KDE's required JavaScript listener and a one-time Python installer.
- Match lifecycle decisions, rather than Python's diagnostic formatting.
- A stale monitor must never authorize shutdown. Bound the launch queue and logs.
- Use zbus for desktop IPC and serde_json for snapshots. No application unsafe code.

Desktop integration must be validated in the real session after installation.
