//! Native one-time installation and graphics commands. No Python subprocesses.
use crate::setup::{self, Config, Paths};
use anyhow::{Context, Result, bail, ensure};
use nix::unistd::{User, geteuid, getuid};
use serde_json::Value;
use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;
use zbus::blocking::{Connection, Proxy};

fn run(program: &str, args: &[&str]) -> Result<()> {
    // Interactive setup inherits the terminal for sudo and useful diagnostics.
    let mut child = Command::new(program)
        .args(args)
        .spawn()
        .with_context(|| format!("Could not run {program}"))?;
    let start = std::time::Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "{program} {} failed ({status})",
                args.join(" ")
            );
            return Ok(());
        }
        if start.elapsed() >= std::time::Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{program} timed out");
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}
fn text(path: &Path) -> Result<&str> {
    path.to_str().context("Path is not valid UTF-8")
}

fn stop_controller(bus: &Connection) -> Result<()> {
    if zbus::blocking::fdo::DBusProxy::new(bus)?.name_has_owner(crate::NAME.try_into()?)? {
        let _: () = crate::proxy(bus)?.call("Quit", &())?;
    }
    Ok(())
}

fn desktop_user() -> Result<User> {
    ensure!(
        !geteuid().is_root(),
        "Run as your desktop user; this command requests sudo for administrative steps."
    );
    ensure!(
        env::var("XDG_SESSION_TYPE").is_ok_and(|s| s == "wayland")
            && env::var("XDG_CURRENT_DESKTOP").is_ok_and(|s| s.contains("KDE")),
        "This integration requires a KDE Plasma Wayland desktop."
    );
    User::from_uid(getuid())?.context("Could not resolve the desktop user")
}

pub fn portrait_geometry(value: &Value) -> Option<(u32, u32)> {
    let outputs = value["outputs"].as_array()?;
    let screen = outputs
        .iter()
        .filter(|o| o["enabled"].as_bool() == Some(true) && o["connected"].as_bool() == Some(true))
        .min_by_key(|o| o["priority"].as_u64().filter(|n| *n != 0).unwrap_or(999))?;
    let scale = screen.get("scale").map_or(Some(1.0), Value::as_f64)?;
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let width = ((screen["size"]["width"].as_f64()? / scale) as i64 - 32).min(480);
    let height = (screen["size"]["height"].as_f64()? / scale) as i64 - 64;
    if !(160..=9999).contains(&width) || !(160..=9999).contains(&height) {
        return None;
    }
    Some((width as u32, height as u32))
}

fn portrait_size() -> (u32, u32) {
    Command::new("/usr/bin/timeout")
        .args(["5", "kscreen-doctor", "-j"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice(&output.stdout).ok())
        .and_then(|value| portrait_geometry(&value))
        .unwrap_or((480, 720))
}

fn activation_text(binary: &Path) -> Result<String> {
    let value = text(binary)?;
    let quoted = if value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/_-.".contains(c))
    {
        value.to_owned()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    };
    Ok(format!(
        "[D-BUS Service]\nName={}\nExec={quoted} daemon\n",
        crate::NAME
    ))
}

pub fn install(args: &[String], remove: bool) -> Result<()> {
    for arg in args {
        ensure!(
            !remove && matches!(arg.as_str(), "--multi-window" | "--portrait"),
            "Unknown option: {arg}"
        );
    }
    let user = desktop_user()?;
    let bus = Connection::session()?;
    if !remove {
        ensure!(
            zbus::blocking::fdo::DBusProxy::new(&bus)?
                .name_has_owner("org.kde.KWin".try_into()?)?,
            "KDE window manager is unavailable."
        );
    }
    let data = crate::data_home()?;
    ensure!(
        data.is_absolute(),
        "XDG_DATA_HOME must be an absolute path."
    );
    let target = data.join(crate::SCRIPT);
    let binary = target.join("waydroid-on-demand");
    let activation = data.join("dbus-1/services/local.WaydroidOnDemand.service");
    let source = env::current_exe()?;
    let multi = args.iter().any(|s| s == "--multi-window");
    let portrait = args.iter().any(|s| s == "--portrait");
    let dimensions = if portrait {
        Some(portrait_size())
    } else {
        None
    };
    println!(
        "Setup will close Android apps. Android stays disabled at boot and stops before laptop sleep."
    );
    run("/usr/bin/sudo", &["-v"])?;
    stop_controller(&bus)?;
    let _ = run(crate::WAYDROID, &["session", "stop"]);
    if remove {
        run(
            "/usr/bin/sudo",
            &[text(&source)?, "admin", "remove", &user.name],
        )?;
        setup::remove_file(&activation)?;
        if let Ok(entries) = fs::read_dir(data.join("applications")) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if name.to_string_lossy().starts_with("on-demand.")
                    && name.to_string_lossy().ends_with(".desktop")
                    && fs::read_to_string(entry.path())
                        .is_ok_and(|s| s.contains(&binary.to_string_lossy().to_string()))
                {
                    fs::remove_file(entry.path())?;
                }
            }
        }
        // Delete only our known installed files, retaining any unrelated files.
        for name in ["windows.js", "setup_system.py", "waydroid-on-demand"] {
            setup::remove_file(&target.join(name))?;
        }
        let _ = fs::remove_dir(&target);
        println!("Removed integration. Android apps and data were preserved; Android is stopped.");
        return Ok(());
    }
    let mode = if multi {
        "multi-window"
    } else {
        "single-window"
    };
    let (width, height) = dimensions.map_or_else(
        || ("native".into(), "native".into()),
        |(w, h)| (w.to_string(), h.to_string()),
    );
    run(
        "/usr/bin/sudo",
        &[
            text(&source)?,
            "admin",
            "install",
            &user.name,
            mode,
            &width,
            &height,
        ],
    )?;
    fs::create_dir_all(&target)?;
    setup::write_mode(
        &target.join("windows.js"),
        include_bytes!("../assets/windows.js"),
        0o644,
    )?;
    setup::copy_executable(&source, &binary)?;
    // Remove the obsolete installed Python helper only after native setup succeeds.
    setup::remove_file(&target.join("setup_system.py"))?;
    setup::write_mode(&activation, activation_text(&binary)?.as_bytes(), 0o644)?;
    let dbus = Proxy::new(
        &bus,
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
    )?;
    let _: () = dbus.call("ReloadConfig", &())?;
    run(text(&binary)?, &["refresh"])?;
    let _ = run("/usr/bin/kbuildsycoca6", &["--noincremental"]);
    println!("Installed. Open Economist (on demand) from your application menu.");
    Ok(())
}

pub fn graphics(action: &str) -> Result<()> {
    let _ = desktop_user()?;
    let paths = Paths::default();
    match action {
        "intel" => println!(
            "Intel render node: {}",
            setup::intel_node(&paths)?.display()
        ),
        "restore" => ensure!(
            paths.graphics_backup.exists(),
            "No saved graphics configuration exists."
        ),
        _ => bail!("Expected graphics intel or graphics restore"),
    }
    run("/usr/bin/sudo", &["-v"])?;
    stop_controller(&Connection::session()?)?;
    let _ = run(crate::WAYDROID, &["session", "stop"]);
    run(
        "/usr/bin/sudo",
        &[text(&env::current_exe()?)?, "admin", "graphics", action],
    )?;
    println!(
        "Graphics configuration applied. Android is stopped. Open Economist (on demand) when ready."
    );
    Ok(())
}

pub fn admin(args: &[String]) -> Result<()> {
    setup::require_root()?;
    let paths = Paths::default();
    let action = args
        .first()
        .context("Missing administrative action")?
        .as_str();
    if action == "graphics" {
        let operation = args.get(1).context("Expected intel or restore")?;
        ensure!(
            args.len() == 2 && matches!(operation.as_str(), "intel" | "restore"),
            "Expected intel or restore"
        );
        run("/usr/bin/systemctl", &["stop", crate::SERVICE])?;
        setup::graphics(&paths, operation == "restore")?;
        return run(crate::WAYDROID, &["upgrade", "-o"]);
    }
    ensure!(
        matches!(action, "install" | "remove"),
        "Unknown administrative action"
    );
    let username = args.get(1).context("Missing desktop user")?;
    let user = User::from_name(username)?.context("Unknown desktop user")?;
    ensure!(!user.uid.is_root(), "A regular desktop user is required.");
    let mut multi = false;
    let mut dimensions = None;
    if action == "install" {
        ensure!(args.len() == 5, "Expected user, mode, width and height");
        multi = match args[2].as_str() {
            "single-window" => false,
            "multi-window" => true,
            _ => bail!("Expected single-window or multi-window"),
        };
        if args[3] != "native" || args[4] != "native" {
            let (width, height) = (args[3].parse::<u32>()?, args[4].parse::<u32>()?);
            ensure!(
                (160..=9999).contains(&width) && (160..=9999).contains(&height),
                "Android display dimensions are outside supported bounds."
            );
            dimensions = Some((width, height));
        }
        ensure!(
            Path::new("/usr/bin/lxc-wait").is_file(),
            "LXC's /usr/bin/lxc-wait is required."
        );
    } else {
        ensure!(args.len() == 2, "Expected desktop user only");
    }
    run("/usr/bin/systemctl", &["stop", crate::SERVICE])?;
    // Read after the service has stopped so a concurrent session teardown
    // cannot update the file between our snapshot and the atomic replacement.
    let mut cfg = Config::load(&paths.config)?;
    cfg.initialized()?;
    if action == "install" {
        if !paths.backup.exists() {
            setup::copy_preserving(&paths.config, &paths.backup)?;
        }
        cfg.install(&Config::load(&paths.backup)?, multi, dimensions)?;
        setup::write_mode(
            &paths.rule,
            setup::polkit_rule(username, user.uid.as_raw())?.as_bytes(),
            0o644,
        )?;
        cfg.save(&paths.config)?;
        setup::sleep_install(&paths, &env::current_exe()?)?;
        run(crate::WAYDROID, &["upgrade", "-o"])?;
        run("/usr/bin/systemctl", &["disable", crate::SERVICE])?;
        run("/usr/bin/systemctl", &["daemon-reload"])?;
        run(
            "/usr/bin/systemctl",
            &["enable", "waydroid-on-demand-sleep.service"],
        )?;
    } else {
        if paths.backup.exists() {
            cfg.restore_lifecycle(&Config::load(&paths.backup)?);
        }
        cfg.save(&paths.config)?;
        setup::remove_file(&paths.rule)?;
        let _ = run(
            "/usr/bin/systemctl",
            &["disable", "--now", "waydroid-on-demand-sleep.service"],
        );
        setup::sleep_remove(&paths)?;
        run("/usr/bin/systemctl", &["daemon-reload"])?;
        run(crate::WAYDROID, &["upgrade", "-o"])?;
        setup::remove_file(&paths.backup)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portrait_uses_primary_scaled_screen_and_rejects_bad_geometry() {
        let value = serde_json::json!({"outputs":[{"enabled":true,"connected":true,"priority":1,"scale":1,"size":{"width":1366,"height":768}}]});
        assert_eq!(portrait_geometry(&value), Some((480, 704)));
        let bad = serde_json::json!({"outputs":[{"enabled":true,"connected":true,"scale":0,"size":{"width":1366,"height":768}}]});
        assert_eq!(portrait_geometry(&bad), None);
    }
    #[test]
    fn activation_path_preserves_spaces_and_literal_shell_characters() -> Result<()> {
        assert!(
            activation_text(Path::new("/tmp/controller"))?.contains("Exec=/tmp/controller daemon")
        );
        assert!(activation_text(Path::new("/tmp/a b/'quoted'/$app"))?.contains("'\\''quoted'\\''"));
        Ok(())
    }
}
