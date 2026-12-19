use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use zbus::blocking::{Connection, Proxy};

const INTERFACE: &str = "org.kde.kdialog.ProgressDialog";

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn label(message: &str, lines: &VecDeque<String>) -> String {
    let mut logs = lines.iter().map(|line| escape(line)).collect::<Vec<_>>();
    while logs.len() < 5 {
        logs.push(String::new());
    }
    format!(
        "<b>{}</b><br/><pre>{}</pre>",
        escape(message),
        logs.join("\n")
    )
}

pub struct Dialog {
    bus: Connection,
    service: String,
    path: String,
    logs: VecDeque<String>,
    receiver: Receiver<String>,
    journal: Option<Child>,
}

impl Dialog {
    pub fn open(bus: &Connection, title: &str, icon: &str) -> Result<Self> {
        let initial = label(&format!("Starting {title}…"), &VecDeque::new());
        let output = Command::new("/usr/bin/kdialog")
            .args([
                "--title",
                title,
                "--icon",
                icon,
                "--geometry",
                "520x220",
                "--progressbar",
                &initial,
                "0",
            ])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()?;
        anyhow::ensure!(output.status.success(), "Could not open startup window");
        let reference = String::from_utf8_lossy(&output.stdout);
        let mut parts = reference.split_whitespace();
        let service = parts.next().context("Missing dialog service")?.to_owned();
        let path = parts.next().context("Missing dialog path")?.to_owned();
        let (sender, receiver) = mpsc::sync_channel(12);
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)?
            .as_secs()
            .saturating_sub(1);
        let mut journal = Command::new("/usr/bin/journalctl")
            .args([
                "--user",
                "--identifier=waydroid-on-demand",
                "--follow",
                "--no-pager",
                "--output=cat",
                "--since",
                &format!("@{since}"),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok();
        if let Some(child) = journal.as_mut()
            && let Some(mut output) = child.stdout.take()
        {
            thread::spawn(move || {
                let mut buffer = [0; 4096];
                loop {
                    match output.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(size) => {
                            for line in String::from_utf8_lossy(&buffer[..size]).lines() {
                                if !line.trim().is_empty() {
                                    let _ = sender.try_send(line.chars().take(90).collect());
                                }
                            }
                        }
                    }
                }
            });
        }
        Ok(Self {
            bus: bus.clone(),
            service,
            path,
            logs: VecDeque::new(),
            receiver,
            journal,
        })
    }

    pub fn update(&mut self, message: &str) -> bool {
        while let Ok(line) = self.receiver.try_recv() {
            self.logs.push_back(line);
            while self.logs.len() > 5 {
                self.logs.pop_front();
            }
        }
        let Ok(proxy) = Proxy::new(
            &self.bus,
            self.service.as_str(),
            self.path.as_str(),
            INTERFACE,
        ) else {
            return false;
        };
        let result: zbus::Result<()> = proxy.call("setLabelText", &(label(message, &self.logs),));
        result.is_ok()
    }

    pub fn fail(&mut self, title: &str, message: &str) {
        self.close();
        let details = format!(
            "{message}\n\n{}",
            self.logs.iter().cloned().collect::<Vec<_>>().join("\n")
        );
        let _ = Command::new("/usr/bin/kdialog")
            .args([
                "--title",
                title,
                "--detailederror",
                "The app could not be opened.",
                &details,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    fn close(&self) {
        if let Ok(proxy) = Proxy::new(
            &self.bus,
            self.service.as_str(),
            self.path.as_str(),
            INTERFACE,
        ) {
            let _: zbus::Result<()> = proxy.call("close", &());
        }
    }
}

impl Drop for Dialog {
    fn drop(&mut self) {
        self.close();
        if let Some(mut journal) = self.journal.take() {
            let _ = journal.kill();
            let _ = journal.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_kde_dialog_opens_updates_and_closes() -> Result<()> {
        if std::env::var_os("WAYDROID_TEST_DIALOG").is_none() {
            return Ok(());
        }
        let bus = Connection::session()?;
        let mut dialog = Dialog::open(&bus, "Startup window test", "system-run")?;
        dialog
            .logs
            .push_back("Live startup logs appear here.".into());
        assert!(dialog.update("Checking the startup window…"));
        thread::sleep(std::time::Duration::from_millis(700));
        drop(dialog);
        Ok(())
    }
    #[test]
    fn log_output_is_text_not_markup() {
        let logs = VecDeque::from(["<script> & log".to_owned()]);
        let html = label("Starting <app>", &logs);
        assert!(html.contains("Starting &lt;app&gt;"));
        assert!(html.contains("&lt;script&gt; &amp; log"));
        assert!(!html.contains("<script>"));
    }
}
