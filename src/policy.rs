use std::collections::{BTreeMap, BTreeSet};

pub type Window = [String; 4];

#[derive(Default)]
pub struct Policy {
    pub windows: BTreeSet<String>,
    pub pending: BTreeMap<String, u64>,
    pub last_snapshot: Option<u64>,
    idle_since: Option<u64>,
}

pub fn android_window(row: &Window) -> bool {
    row[1..].iter().any(|v| {
        let value = v.to_ascii_lowercase();
        value == "waydroid" || value.starts_with("waydroid.")
    })
}

impl Policy {
    pub fn launch(&mut self, package: &str, now: u64) {
        self.pending.insert(package.to_owned(), now + 180);
        self.idle_since = None;
    }

    pub fn healthy(&self, now: u64) -> bool {
        self.last_snapshot
            .is_some_and(|last| now.saturating_sub(last) < 12)
    }

    pub fn snapshot(&mut self, rows: &[Window], now: u64) {
        self.last_snapshot = Some(now);
        self.windows = rows
            .iter()
            .filter(|row| android_window(row))
            .map(|row| row[0].clone())
            .collect();
        if !self.windows.is_empty() {
            self.idle_since = None;
        }
        self.pending.retain(|package, _| {
            let expected = format!("waydroid.{package}");
            !rows.iter().any(|row| {
                row[1..]
                    .iter()
                    .any(|value| value.eq_ignore_ascii_case(&expected))
            })
        });
        if self.windows.is_empty() && self.pending.is_empty() && self.idle_since.is_none() {
            self.idle_since = Some(now);
        }
    }

    pub fn tick(&mut self, now: u64, busy: bool) -> (bool, Vec<String>) {
        let expired: Vec<_> = self
            .pending
            .iter()
            .filter(|(_, deadline)| now >= **deadline)
            .map(|(p, _)| p.clone())
            .collect();
        for package in &expired {
            self.pending.remove(package);
        }
        if !self.healthy(now) || busy || !self.windows.is_empty() || !self.pending.is_empty() {
            self.idle_since = None;
            return (false, expired);
        }
        let since = *self.idle_since.get_or_insert(now);
        (now.saturating_sub(since) >= 15, expired)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_python_policy_events_match() -> anyhow::Result<()> {
        let cases: Vec<Vec<serde_json::Value>> =
            serde_json::from_str(include_str!("../tests/fixtures/lifecycle.json"))?;
        for steps in cases {
            let mut policy = Policy::default();
            for step in steps {
                let now = step["now"]
                    .as_u64()
                    .ok_or_else(|| anyhow::anyhow!("missing time"))?;
                match step["action"].as_str() {
                    Some("launch") => policy.launch(
                        step["package"]
                            .as_str()
                            .ok_or_else(|| anyhow::anyhow!("missing package"))?,
                        now,
                    ),
                    Some("snapshot") => {
                        let rows: Vec<Window> = serde_json::from_value(step["rows"].clone())?;
                        policy.snapshot(&rows, now);
                    }
                    Some("tick") => {
                        let (stop, expired) =
                            policy.tick(now, step["busy"].as_bool().unwrap_or(false));
                        assert_eq!(serde_json::json!(stop), step["stop"]);
                        assert_eq!(serde_json::json!(expired), step["expired"]);
                    }
                    other => anyhow::bail!("invalid action: {other:?}"),
                }
                assert_eq!(
                    serde_json::json!(policy.windows.iter().collect::<Vec<_>>()),
                    step["windows"]
                );
                assert_eq!(
                    serde_json::json!(policy.pending.keys().collect::<Vec<_>>()),
                    step["pending"]
                );
            }
        }
        Ok(())
    }

    fn window(id: &str, pkg: &str) -> Window {
        [
            id.into(),
            format!("waydroid.{pkg}"),
            String::new(),
            String::new(),
        ]
    }

    #[test]
    fn closing_one_of_two_apps_keeps_android() {
        let mut p = Policy::default();
        p.launch("economist", 0);
        p.snapshot(&[window("1", "economist"), window("2", "audible")], 2);
        p.snapshot(&[window("2", "audible")], 20);
        assert!(!p.tick(21, false).0);
    }
    #[test]
    fn last_close_waits_fifteen_seconds() {
        let mut p = Policy::default();
        p.snapshot(&[window("1", "economist")], 0);
        p.snapshot(&[], 5);
        p.snapshot(&[], 15);
        assert!(!p.tick(19, false).0);
        assert!(p.tick(20, false).0);
    }
    #[test]
    fn reopen_cancels_shutdown() {
        let mut p = Policy::default();
        p.snapshot(&[], 0);
        p.launch("audible", 14);
        p.snapshot(&[], 20);
        assert!(!p.tick(21, false).0);
    }
    #[test]
    fn minimized_windows_count() {
        let mut p = Policy::default();
        p.snapshot(&[window("1", "audible")], 100);
        assert!(!p.tick(101, false).0);
    }
    #[test]
    fn monitor_failure_never_authorizes_shutdown() {
        let mut p = Policy::default();
        assert!(!p.tick(1000, false).0);
        p.snapshot(&[], 0);
        assert!(!p.tick(20, false).0);
        p.snapshot(&[], 21);
        assert!(!p.tick(22, false).0);
    }
    #[test]
    fn startup_gets_three_minutes_then_grace() {
        let mut p = Policy::default();
        p.launch("economist", 0);
        p.snapshot(&[], 100);
        assert!(!p.tick(101, false).0);
        p.snapshot(&[], 179);
        assert_eq!(p.tick(180, false), (false, vec!["economist".into()]));
        p.snapshot(&[], 193);
        assert!(p.tick(195, false).0);
    }
    #[test]
    fn unrelated_windows_do_not_count() {
        let mut p = Policy::default();
        p.snapshot(
            &[["1".into(), "firefox".into(), String::new(), String::new()]],
            0,
        );
        p.snapshot(&[], 14);
        assert!(p.tick(15, false).0);
    }
    #[test]
    fn multiple_windows_of_same_app() {
        let mut p = Policy::default();
        p.snapshot(&[window("1", "economist"), window("2", "economist")], 0);
        p.snapshot(&[window("2", "economist")], 20);
        assert!(!p.tick(21, false).0);
    }
    #[test]
    fn worker_in_progress_blocks_shutdown() {
        let mut p = Policy::default();
        p.snapshot(&[], 0);
        p.snapshot(&[], 14);
        assert!(!p.tick(15, true).0);
    }
    #[test]
    fn shared_android_window_counts() {
        let mut p = Policy::default();
        p.snapshot(
            &[["1".into(), "Waydroid".into(), String::new(), String::new()]],
            0,
        );
        assert_eq!(p.windows.len(), 1);
        assert!(!p.tick(1, false).0);
    }
}
