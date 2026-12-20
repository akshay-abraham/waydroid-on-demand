//! Explicit developer diagnostic; never runs from an app shortcut.
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::fs;
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};
use zbus::blocking::{Connection, Proxy};

fn cpu_ticks(pid: u32) -> Result<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let fields: Vec<_> = stat
        .rsplit_once(')')
        .context("Malformed process stat")?
        .1
        .split_whitespace()
        .collect();
    Ok(fields.get(11).context("Missing user CPU")?.parse::<u64>()?
        + fields
            .get(12)
            .context("Missing system CPU")?
            .parse::<u64>()?)
}

fn status(bus: &Connection) -> Result<Value> {
    let value: String = crate::proxy(bus)?.call("Status", &())?;
    Ok(serde_json::from_str(&value)?)
}

pub fn run() -> Result<()> {
    let bus = Connection::session()?;
    ensure!(
        !zbus::blocking::fdo::DBusProxy::new(&bus)?.name_has_owner(crate::NAME.try_into()?)?,
        "Another controller is running; close Android and wait for it to stop before the isolated monitor check."
    );
    let binary = std::env::current_exe()?;
    fs::write(
        binary
            .parent()
            .context("Missing executable directory")?
            .join("windows.js"),
        include_bytes!("../assets/windows.js"),
    )?;
    let mut child = Command::new(&binary).arg("daemon").spawn()?;
    let result = (|| {
        let start = Instant::now();
        loop {
            ensure!(
                child.try_wait()?.is_none(),
                "Controller exited before monitoring was ready"
            );
            if status(&bus).is_ok_and(|s| s["monitor_healthy"] == true) {
                break;
            }
            ensure!(
                start.elapsed() < Duration::from_secs(15),
                "No healthy KDE snapshot within 15 seconds"
            );
            thread::sleep(Duration::from_millis(200));
        }
        let ticks = cpu_ticks(child.id())?;
        let start = Instant::now();
        thread::sleep(Duration::from_secs(6));
        let cpu_delta = cpu_ticks(child.id())?.saturating_sub(ticks);
        let elapsed = start.elapsed().as_secs_f64();
        let ticks_per_second = Command::new("/usr/bin/getconf").arg("CLK_TCK").output()?;
        ensure!(
            ticks_per_second.status.success(),
            "Could not read CPU clock frequency"
        );
        let hz = std::str::from_utf8(&ticks_per_second.stdout)?
            .trim()
            .parse::<f64>()?;
        ensure!(hz > 0.0, "Invalid CPU clock frequency");
        let memory = fs::read_to_string(format!("/proc/{}/status", child.id()))?
            .lines()
            .find(|line| line.starts_with("VmRSS:"))
            .context("Missing memory measurement")?
            .to_owned();
        let final_status = status(&bus)?;
        ensure!(
            final_status["monitor_healthy"] == true,
            "KDE monitor became unhealthy"
        );
        println!(
            "{}",
            serde_json::to_string_pretty(
                &json!({"live_kde_monitor":final_status,"memory":memory,"cpu_percent_of_one_core":cpu_delta as f64/hz/elapsed*100.0,"sample_seconds":elapsed})
            )?
        );
        Ok(())
    })();
    if child.try_wait()?.is_none() {
        if let Ok(api) = crate::proxy(&bus) {
            let _: zbus::Result<()> = api.call("Quit", &());
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while child.try_wait()?.is_none() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(100));
        }
        if child.try_wait()?.is_none() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    let scripting = Proxy::new(&bus, "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting")?;
    let loaded: bool = scripting.call("isScriptLoaded", &(crate::SCRIPT,))?;
    if loaded {
        crate::unload_monitor(&bus);
        bail!("Controller exited without unloading its KDE listener");
    }
    result?;
    println!("Controller exited and KDE listener unloaded. Android was not started.");
    Ok(())
}
