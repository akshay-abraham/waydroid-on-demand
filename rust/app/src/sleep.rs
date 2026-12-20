//! A root-owned, short-lived sleep barrier. No additional resident process.
use anyhow::{Context, Result, bail};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone)]
pub struct Gate {
    directory: PathBuf,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            directory: "/run/waydroid-on-demand".into(),
        }
    }
}

impl Gate {
    pub fn epoch(&self) -> Result<Option<String>> {
        match fs::read_to_string(self.directory.join("epoch")) {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    pub fn ensure_awake(&self, epoch: &Option<String>) -> Result<()> {
        if self.directory.join("sleeping").try_exists()? || self.epoch()? != *epoch {
            bail!("Android was stopped for system sleep. Open the shortcut again after waking.");
        }
        Ok(())
    }

    fn begin(&self) -> Result<()> {
        fs::create_dir_all(&self.directory)?;
        fs::write(self.directory.join("sleeping"), b"sleep preparation\n")?;
        let epoch = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let temporary = self.directory.join("epoch.new");
        fs::write(&temporary, epoch.to_string())?;
        fs::rename(temporary, self.directory.join("epoch"))?;
        Ok(())
    }

    pub fn finish(&self) -> Result<()> {
        match fs::remove_file(self.directory.join("sleeping")) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

fn prepare_with(gate: &Gate, mut run: impl FnMut(&str, &[&str], u64) -> Result<()>) -> Result<()> {
    gate.begin()?;
    // The package's SIGTERM handler stops LXC and terminates its user session.
    // These are fixed commands; no paths or arguments come from user input.
    run(
        "/usr/bin/systemctl",
        &["--no-ask-password", "stop", super::SERVICE],
        70,
    )
    .context("Could not stop Waydroid before sleep")?;
    run(
        "/usr/bin/lxc-wait",
        &[
            "-P",
            "/var/lib/waydroid/lxc",
            "-n",
            "waydroid",
            "-s",
            "STOPPED",
            "-t",
            "5",
        ],
        7,
    )
    .context("Android container did not reach STOPPED; refusing sleep")?;
    Ok(())
}

pub fn prepare() -> Result<()> {
    println!("Stopping Waydroid before system sleep.");
    prepare_with(&Gate::default(), super::execute)?;
    println!("Verified Android container is STOPPED. Android will stay off after waking.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary_gate() -> Result<Gate> {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        Ok(Gate {
            directory: std::env::temp_dir()
                .join(format!("waydroid-sleep-{}-{unique}", std::process::id())),
        })
    }

    #[test]
    fn sleep_blocks_launch_and_resume_invalidates_old_requests() -> Result<()> {
        let gate = temporary_gate()?;
        let old = gate.epoch()?;
        gate.ensure_awake(&old)?;
        prepare_with(&gate, |_, _, _| Ok(()))?;
        let new = gate.epoch()?;
        assert_ne!(old, new);
        assert!(gate.ensure_awake(&old).is_err());
        assert!(gate.ensure_awake(&new).is_err());
        gate.finish()?;
        assert!(gate.ensure_awake(&old).is_err());
        gate.ensure_awake(&new)?;
        gate.finish()?;
        fs::remove_dir_all(gate.directory)?;
        Ok(())
    }

    #[test]
    fn stop_is_completed_before_container_verification() -> Result<()> {
        let gate = temporary_gate()?;
        let mut commands = Vec::new();
        prepare_with(&gate, |program, args, _| {
            assert!(gate.directory.join("sleeping").exists());
            commands.push((program.to_owned(), args.join(" ")));
            Ok(())
        })?;
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].0, "/usr/bin/systemctl");
        assert!(commands[0].1.contains("stop waydroid-container.service"));
        assert_eq!(commands[1].0, "/usr/bin/lxc-wait");
        assert!(commands[1].1.contains("-s STOPPED"));
        fs::remove_dir_all(gate.directory)?;
        Ok(())
    }

    #[test]
    fn stop_failure_does_not_allow_sleep_or_silently_verify() -> Result<()> {
        let gate = temporary_gate()?;
        let mut calls = 0;
        assert!(
            prepare_with(&gate, |_, _, _| {
                calls += 1;
                bail!("stop failed")
            })
            .is_err()
        );
        assert_eq!(calls, 1);
        assert!(gate.ensure_awake(&gate.epoch()?).is_err());
        // systemd's ExecStopPost runs this cleanup on failed preparation too.
        gate.finish()?;
        gate.ensure_awake(&gate.epoch()?)?;
        fs::remove_dir_all(gate.directory)?;
        Ok(())
    }

    #[test]
    fn verification_failure_is_reported_as_failure() -> Result<()> {
        let gate = temporary_gate()?;
        let result = prepare_with(&gate, |program, _, _| {
            if program.ends_with("lxc-wait") {
                bail!("still running");
            }
            Ok(())
        });
        assert!(result.is_err());
        fs::remove_dir_all(gate.directory)?;
        Ok(())
    }
}
