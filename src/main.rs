#![forbid(unsafe_code)]
mod installer;
mod monitor_check;
mod policy;
mod progress;
mod setup;
#[cfg(test)]
mod setup_case;
mod sleep;

use anyhow::{Context, Result, bail};
use policy::{Policy, Window};
use serde_json::json;
use std::collections::{HashMap, VecDeque};
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use zbus::blocking::{Connection, Proxy, connection::Builder};
use zbus::message::Header;

const NAME: &str = "local.WaydroidOnDemand";
const SCRIPT: &str = "waydroid-on-demand";
const SERVICE: &str = "waydroid-container.service";
const WAYDROID: &str = "/usr/bin/waydroid";
type Environment = HashMap<String, String>;
type LaunchStates = Arc<Mutex<HashMap<String, (String, String)>>>;

fn phase(states: &LaunchStates, package: &str, state: &str, message: &str) {
    if let Ok(mut states) = states.lock() {
        if states.len() >= 32
            && !states.contains_key(package)
            && let Some(key) = states.keys().next().cloned()
        {
            states.remove(&key);
        }
        states.insert(package.to_owned(), (state.to_owned(), message.to_owned()));
    }
}

fn data_home() -> Result<PathBuf> {
    if let Some(path) = env::var_os("XDG_DATA_HOME") {
        return Ok(path.into());
    }
    Ok(PathBuf::from(env::var_os("HOME").context("HOME is unset")?).join(".local/share"))
}

fn log_path() -> Result<PathBuf> {
    let base = match env::var_os("XDG_STATE_HOME") {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(env::var_os("HOME").context("HOME is unset")?).join(".local/state"),
    };
    let directory = base.join(SCRIPT);
    fs::create_dir_all(&directory)?;
    Ok(directory.join("controller.log"))
}

fn log(message: &str) {
    static LOCK: Mutex<()> = Mutex::new(());
    let Ok(_guard) = LOCK.lock() else { return };
    let Ok(path) = log_path() else { return };
    if fs::metadata(&path).is_ok_and(|meta| meta.len() > 500_000) {
        let _ = fs::rename(&path, path.with_extension("log.1"));
    }
    if let Ok(mut file) = OpenOptions::new().append(true).create(true).open(path) {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(file, "[{seconds}] {message}");
    }
}

fn notify(message: &str) {
    if cfg!(test) {
        return;
    }
    log(message);
    // Reap the short-lived notifier; no detached zombie processes.
    let message = message.to_owned();
    thread::spawn(move || {
        let _ = execute("/usr/bin/notify-send", &["Android apps", &message], 5);
    });
}

fn execute(program: &str, args: &[&str], seconds: u64) -> Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("Could not run {program}"))?;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(status) = child.try_wait()? {
            if !status.success() {
                bail!("{program} {} failed ({status})", args.join(" "));
            }
            return Ok(());
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("{program} timed out");
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn valid_package(package: &str) -> bool {
    package.contains('.')
        && package.split('.').all(|part| {
            !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        })
}

fn desktop_path(package: &str) -> Result<PathBuf> {
    if !valid_package(package) {
        bail!("Invalid Android package name");
    }
    Ok(data_home()?
        .join("applications")
        .join(format!("waydroid.{package}.desktop")))
}

fn desktop_fields(text: &str) -> HashMap<String, String> {
    let mut inside = false;
    let mut fields = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
        } else if inside && let Some((key, value)) = line.split_once('=') {
            fields.insert(key.trim().to_owned(), value.trim().to_owned());
        }
    }
    fields
}

fn desktop_quote(path: &Path) -> String {
    let mut quoted = String::from("\"");
    for character in path.to_string_lossy().chars() {
        match character {
            '%' => quoted.push_str("%%"),
            '\\' => quoted.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                quoted.push('\\');
                quoted.push(character);
            }
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

fn refresh(selected: Option<&str>) -> Result<()> {
    let directory = data_home()?.join("applications");
    let binary = desktop_quote(&env::current_exe()?);
    let mut count = 0;
    for entry in fs::read_dir(&directory)? {
        let path = entry?.path();
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let Some(package) = filename
            .strip_prefix("waydroid.")
            .and_then(|s| s.strip_suffix(".desktop"))
        else {
            continue;
        };
        if !valid_package(package) {
            continue;
        }
        let fields = desktop_fields(&fs::read_to_string(&path)?);
        let title = fields.get("Name").map(String::as_str).unwrap_or(package);
        let wanted = selected.map_or_else(|| package == "com.economist.lamarr", |p| p == package);
        if !wanted {
            continue;
        }
        let icon = fields.get("Icon").map(String::as_str).unwrap_or("waydroid");
        let content = format!(
            "[Desktop Entry]\nType=Application\nName={title} (on demand)\nExec={binary} launch {package}\nIcon={icon}\nTerminal=false\nCategories=Utility;\nStartupWMClass=waydroid.{package}\n"
        );
        fs::write(
            directory.join(format!("on-demand.{package}.desktop")),
            content,
        )?;
        println!("Added {title} (on demand)");
        count += 1;
    }
    if selected.is_some() && count == 0 {
        bail!("No installed launcher found for that package");
    }
    if count == 0 {
        println!("No installed Economist launcher found.");
    }
    Ok(())
}

enum Event {
    Snapshot(Vec<Window>),
    Launch(String, Environment),
    Started(String, Result<Child, String>),
    Stopped(Result<(), String>),
    Quit,
}

struct Api {
    sender: SyncSender<Event>,
    compositor: String,
    stopping: Arc<AtomicBool>,
    busy: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
    launches: LaunchStates,
    sleep_epoch: Option<String>,
}

#[zbus::interface(name = "local.WaydroidOnDemand", spawn = false)]
impl Api {
    fn snapshot(&self, payload: &str, #[zbus(header)] header: Header<'_>) -> zbus::fdo::Result<()> {
        if header.sender().map(|s| s.as_str()) != Some(self.compositor.as_str()) {
            return Err(zbus::fdo::Error::AccessDenied(
                "Window reports must come from KDE".into(),
            ));
        }
        if payload.len() > 1_048_576 {
            return Err(zbus::fdo::Error::InvalidArgs(
                "Window report is too large".into(),
            ));
        }
        let rows: Vec<Window> = serde_json::from_str(payload)
            .map_err(|e| zbus::fdo::Error::InvalidArgs(e.to_string()))?;
        self.sender
            .try_send(Event::Snapshot(rows))
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))
    }

    fn launch(&self, package: &str, environment: Environment) -> zbus::fdo::Result<()> {
        sleep::Gate::default()
            .ensure_awake(&self.sleep_epoch)
            .map_err(|error| zbus::fdo::Error::Failed(error.to_string()))?;
        if self.stopping.load(Ordering::SeqCst) {
            return Err(zbus::fdo::Error::Failed(
                "Android is stopping; retry shortly".into(),
            ));
        }
        if !desktop_path(package).is_ok_and(|path| path.is_file()) {
            return Err(zbus::fdo::Error::InvalidArgs(
                "No installed Waydroid launcher for that package".into(),
            ));
        }
        let filtered = environment
            .into_iter()
            .filter(|(key, value)| {
                ["WAYLAND_DISPLAY", "DISPLAY", "XDG_CURRENT_DESKTOP"].contains(&key.as_str())
                    && value.len() < 4096
            })
            .collect();
        phase(&self.launches, package, "queued", "Waiting for Android…");
        self.sender
            .try_send(Event::Launch(package.to_owned(), filtered))
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))?;
        Ok(())
    }

    fn progress(&self, package: &str) -> zbus::fdo::Result<String> {
        let states = self
            .launches
            .lock()
            .map_err(|_| zbus::fdo::Error::Failed("Startup status unavailable".into()))?;
        let (state, message) = states
            .get(package)
            .cloned()
            .unwrap_or_else(|| ("queued".into(), "Waiting for Android…".into()));
        Ok(json!({"phase":state,"message":message}).to_string())
    }

    fn status(&self) -> zbus::fdo::Result<String> {
        self.status
            .lock()
            .map(|s| s.clone())
            .map_err(|_| zbus::fdo::Error::Failed("Status unavailable".into()))
    }

    fn quit(&self) -> zbus::fdo::Result<()> {
        if self.busy.load(Ordering::SeqCst) || self.stopping.load(Ordering::SeqCst) {
            return Err(zbus::fdo::Error::Failed(
                "An operation is in progress; retry shortly".into(),
            ));
        }
        self.sender
            .try_send(Event::Quit)
            .map_err(|e| zbus::fdo::Error::Failed(e.to_string()))
    }
}

fn proxy<'a>(bus: &'a Connection) -> zbus::Result<Proxy<'a>> {
    Proxy::new(bus, NAME, "/Controller", NAME)
}

fn launch_process(
    package: &str,
    environment: &Environment,
    sleep_epoch: &Option<String>,
) -> Result<Child> {
    let gate = sleep::Gate::default();
    gate.ensure_awake(sleep_epoch)?;
    execute(
        "/usr/bin/systemctl",
        &["--no-ask-password", "start", SERVICE],
        90,
    )?;
    gate.ensure_awake(sleep_epoch)?;
    // Journal-owned streams survive this controller exiting if monitoring fails.
    // systemd-cat execs the command; no log-reader threads are kept alive here.
    let mut child = Command::new("/usr/bin/systemd-cat")
        .args([
            "--identifier=waydroid-on-demand",
            WAYDROID,
            "app",
            "launch",
            package,
        ])
        .envs(environment)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // A launched CLI may either return quickly or own the Android session.
    thread::sleep(Duration::from_millis(300));
    if let Err(error) = gate.ensure_awake(sleep_epoch) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    if child.try_wait()?.is_some_and(|status| !status.success()) {
        bail!("Waydroid app launch failed; check journalctl --user -t waydroid-on-demand");
    }
    Ok(child)
}

struct Runtime {
    policy: Policy,
    queue: VecDeque<(String, Environment)>,
    awaiting: Option<String>,
    children: Vec<Child>,
    busy: Arc<AtomicBool>,
    stopping: Arc<AtomicBool>,
    status: Arc<Mutex<String>>,
    active: bool,
    monitor_warned: bool,
    launches: LaunchStates,
    clock: Instant,
    sleep_epoch: Option<String>,
    sleep_cancelled: bool,
}

impl Runtime {
    fn now(&self) -> u64 {
        self.clock.elapsed().as_secs()
    }

    fn event(&mut self, event: Event) -> bool {
        let now = self.now();
        match event {
            Event::Snapshot(rows) => {
                let requested: Vec<_> = self.policy.pending.keys().cloned().collect();
                self.policy.snapshot(&rows, now);
                for package in requested {
                    if !self.policy.pending.contains_key(&package) {
                        phase(&self.launches, &package, "ready", "App opened");
                    }
                }
                self.monitor_warned = false;
                if self
                    .awaiting
                    .as_ref()
                    .is_some_and(|p| !self.policy.pending.contains_key(p))
                {
                    self.awaiting = None;
                }
            }
            Event::Launch(package, environment) => {
                if self.sleep_cancelled {
                    phase(
                        &self.launches,
                        &package,
                        "failed",
                        "Launch cancelled for system sleep. Open the shortcut again after waking.",
                    );
                    return false;
                }
                // A request can arrive just as shutdown starts. The client retries
                // rejected requests; accepted ones are queued and restart after stop.
                if self.awaiting.as_ref() != Some(&package)
                    && !self.queue.iter().any(|(p, _)| p == &package)
                {
                    if self.queue.len() >= 32 {
                        notify("Too many queued Android app launches; please retry shortly.");
                    } else {
                        self.queue.push_back((package, environment));
                        self.active = true;
                    }
                }
            }
            Event::Started(package, result) => {
                self.busy.store(false, Ordering::SeqCst);
                if self.sleep_cancelled {
                    if let Ok(mut child) = result {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                    return false;
                }
                match result {
                    Ok(child) => self.children.push(child),
                    Err(error) => {
                        self.policy.pending.remove(&package);
                        self.awaiting = None;
                        phase(&self.launches, &package, "failed", &error);
                        notify(&format!("Could not open {package}: {error}"));
                    }
                }
            }
            Event::Stopped(result) => {
                if let Err(error) = result {
                    notify(&format!("Could not fully stop Android: {error}"));
                }
                if self.queue.is_empty() {
                    return true;
                }
                self.stopping.store(false, Ordering::SeqCst);
                // New clicks accepted before the stopping flag are preserved.
                self.awaiting = None;
            }
            Event::Quit => return true,
        }
        false
    }

    fn tick(&mut self, sender: &SyncSender<Event>) -> bool {
        if sleep::Gate::default()
            .ensure_awake(&self.sleep_epoch)
            .is_err()
        {
            self.cancel_for_sleep();
        }
        if self.sleep_cancelled {
            return !self.busy.load(Ordering::SeqCst) && !self.stopping.load(Ordering::SeqCst);
        }
        let now = self.now();
        // Reap returned launch commands without confusing exit with app closure.
        self.children
            .retain_mut(|child| !matches!(child.try_wait(), Ok(Some(_))));
        let working = self.busy.load(Ordering::SeqCst);
        let stopping = self.stopping.load(Ordering::SeqCst);
        let (stop, expired) = self.policy.tick(now, working || !self.queue.is_empty());
        for package in expired {
            if self.awaiting.as_ref() == Some(&package) {
                self.awaiting = None;
            }
            notify(&format!(
                "No window appeared for {package} within three minutes."
            ));
            phase(
                &self.launches,
                &package,
                "failed",
                "The app did not open within three minutes.",
            );
        }
        if !working
            && !stopping
            && self.awaiting.is_none()
            && self.policy.healthy(now)
            && let Some((package, environment)) = self.queue.pop_front()
        {
            self.policy.launch(&package, now);
            phase(
                &self.launches,
                &package,
                "starting",
                "Starting Android and opening the app…",
            );
            self.awaiting = Some(package.clone());
            self.busy.store(true, Ordering::SeqCst);
            let sender = sender.clone();
            let sleep_epoch = self.sleep_epoch.clone();
            thread::spawn(move || {
                let result =
                    launch_process(&package, &environment, &sleep_epoch).map_err(|e| e.to_string());
                let _ = sender.send(Event::Started(package, result));
            });
        } else if self.active && stop && !stopping {
            self.stopping.store(true, Ordering::SeqCst);
            let sender = sender.clone();
            thread::spawn(move || {
                log("Last Android window closed; stopping Android.");
                let result = execute(WAYDROID, &["session", "stop"], 30)
                    .and_then(|()| {
                        execute(
                            "/usr/bin/systemctl",
                            &["--no-ask-password", "stop", SERVICE],
                            60,
                        )
                    })
                    .map_err(|e| e.to_string());
                let _ = sender.send(Event::Stopped(result));
            });
        }
        if let Ok(mut status) = self.status.lock() {
            *status = json!({"windows": self.policy.windows.len(),
                             "pending": self.policy.pending.keys().collect::<Vec<_>>(),
                             "monitor_healthy": self.policy.healthy(now),
                             "busy": self.busy.load(Ordering::SeqCst),
                             "stopping": self.stopping.load(Ordering::SeqCst)})
            .to_string();
        }
        if !working && !stopping && now > 30 && !self.policy.healthy(now) && !self.monitor_warned {
            notify(
                "Waiting for KDE window reports. Android stays running; automatic shutdown is paused until monitoring recovers.",
            );
            self.monitor_warned = true;
        }
        !self.active && now > 30
    }

    fn cancel_for_sleep(&mut self) {
        if self.sleep_cancelled {
            return;
        }
        self.sleep_cancelled = true;
        log(
            "System sleep invalidated this controller session; cancelling queued launches. Android will not restart on wake.",
        );
        for (package, _) in self.queue.drain(..) {
            phase(
                &self.launches,
                &package,
                "failed",
                "Launch cancelled for system sleep. Open the shortcut again after waking.",
            );
        }
        for package in self.policy.pending.keys() {
            phase(
                &self.launches,
                package,
                "failed",
                "Launch cancelled for system sleep. Open the shortcut again after waking.",
            );
        }
        self.policy = Policy::default();
        self.awaiting = None;
        for mut child in self.children.drain(..) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn load_monitor(bus: &Connection) -> Result<()> {
    let scripting = Proxy::new(bus, "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting")?;
    let _: bool = scripting.call("unloadScript", &(SCRIPT,))?;
    let path = env::current_exe()?
        .parent()
        .context("Missing executable directory")?
        .join("windows.js");
    let id: i32 = scripting.call("loadScript", &(path.to_string_lossy().as_ref(), SCRIPT))?;
    if id < 0 {
        bail!("KDE could not load the window monitor");
    }
    let path = format!("/Scripting/Script{id}");
    let script = Proxy::new(bus, "org.kde.KWin", path, "org.kde.kwin.Script")?;
    let _: () = script.call("run", &())?;
    Ok(())
}

fn unload_monitor(bus: &Connection) {
    if let Ok(proxy) = Proxy::new(bus, "org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting") {
        let _: zbus::Result<bool> = proxy.call("unloadScript", &(SCRIPT,));
    }
}

fn daemon() -> Result<()> {
    let sleep_epoch = sleep::Gate::default().epoch()?;
    sleep::Gate::default().ensure_awake(&sleep_epoch)?;
    let initial = Connection::session()?;
    let dbus = zbus::blocking::fdo::DBusProxy::new(&initial)?;
    let compositor = dbus.get_name_owner("org.kde.KWin".try_into()?)?.to_string();
    let (sender, receiver): (SyncSender<Event>, Receiver<Event>) = mpsc::sync_channel(64);
    let busy = Arc::new(AtomicBool::new(false));
    let stopping = Arc::new(AtomicBool::new(false));
    let status = Arc::new(Mutex::new("{\"starting\":true}".into()));
    let launches: LaunchStates = Arc::default();
    let api = Api {
        sender: sender.clone(),
        compositor,
        busy: busy.clone(),
        stopping: stopping.clone(),
        status: status.clone(),
        launches: launches.clone(),
        sleep_epoch: sleep_epoch.clone(),
    };
    let bus = Builder::session()?
        .name(NAME)?
        .serve_at("/Controller", api)?
        .build()?;
    if let Err(error) = load_monitor(&bus) {
        unload_monitor(&bus);
        return Err(error.context("Could not start KDE window monitoring"));
    }
    let mut runtime = Runtime {
        policy: Policy::default(),
        queue: VecDeque::new(),
        awaiting: None,
        children: Vec::new(),
        busy,
        stopping,
        status,
        active: false,
        monitor_warned: false,
        launches,
        clock: Instant::now(),
        sleep_epoch,
        sleep_cancelled: false,
    };
    log("On-demand Rust controller started.");
    loop {
        match receiver.recv_timeout(Duration::from_secs(1)) {
            Ok(event) => {
                if runtime.event(event) {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            _ => (),
        }
        if runtime.tick(&sender) {
            break;
        }
    }
    unload_monitor(&bus);
    log("On-demand controller exited.");
    Ok(())
}

fn client(action: &str, package: Option<&str>) -> Result<()> {
    let bus = Connection::session()?;
    if action != "launch" {
        let owner = zbus::blocking::fdo::DBusProxy::new(&bus)?.name_has_owner(NAME.try_into()?)?;
        if !owner {
            println!("On-demand helper is stopped.");
            return Ok(());
        }
    }
    match action {
        "launch" => {
            let package = package.context("launch requires an Android package name")?;
            let fields = desktop_fields(&fs::read_to_string(desktop_path(package)?)?);
            let title = fields.get("Name").map(String::as_str).unwrap_or(package);
            let icon = fields.get("Icon").map(String::as_str).unwrap_or("waydroid");
            let mut dialog = progress::Dialog::open(&bus, title, icon).ok();
            let environment: Environment = ["WAYLAND_DISPLAY", "DISPLAY", "XDG_CURRENT_DESKTOP"]
                .into_iter()
                .filter_map(|key| env::var(key).ok().map(|value| (key.to_owned(), value)))
                .collect();
            for attempt in 0..100 {
                let result: zbus::Result<()> =
                    proxy(&bus)?.call("Launch", &(package, &environment));
                match result {
                    Ok(()) => {
                        if let Some(dialog) = dialog.as_mut() {
                            let start = Instant::now();
                            loop {
                                let state: String = match proxy(&bus)?.call("Progress", &(package,))
                                {
                                    Ok(value) => value,
                                    Err(error) => {
                                        dialog.fail(title, &error.to_string());
                                        return Err(error.into());
                                    }
                                };
                                let state: serde_json::Value = serde_json::from_str(&state)?;
                                let message =
                                    state["message"].as_str().unwrap_or("Starting the app…");
                                match state["phase"].as_str() {
                                    Some("ready") => return Ok(()),
                                    Some("failed") => {
                                        dialog.fail(title, message);
                                        bail!("{message}");
                                    }
                                    _ => (),
                                }
                                if !dialog.update(message) {
                                    return Ok(());
                                }
                                if start.elapsed() > Duration::from_secs(240) {
                                    dialog.fail(
                                        title,
                                        "Startup took too long. Check the Android logs.",
                                    );
                                    bail!("Startup timed out");
                                }
                                thread::sleep(Duration::from_millis(500));
                            }
                        }
                        return Ok(());
                    }
                    Err(error)
                        if error.to_string().contains("Android is stopping") && attempt < 99 =>
                    {
                        thread::sleep(Duration::from_secs(1))
                    }
                    Err(error) => {
                        if let Some(dialog) = dialog.as_mut() {
                            dialog.fail(title, &error.to_string());
                        }
                        return Err(error.into());
                    }
                }
            }
        }
        "status" => {
            let status: String = proxy(&bus)?.call("Status", &())?;
            println!("{status}");
        }
        "quit" => {
            let _: () = proxy(&bus)?.call("Quit", &())?;
        }
        _ => bail!("Unknown command: {action}"),
    }
    Ok(())
}

fn main() {
    let args: Vec<_> = env::args().collect();
    if args.get(1).is_some_and(|arg| arg == "admin") {
        if let Err(error) = installer::admin(&args[2..]) {
            eprintln!("Setup stopped: {error:#}");
            std::process::exit(1);
        }
        return;
    }
    // Root-owned systemd jobs must never enter the desktop notification code.
    if let Some(action @ ("prepare-sleep" | "finish-sleep")) = args.get(1).map(String::as_str) {
        let result = if action == "prepare-sleep" {
            sleep::prepare()
        } else {
            sleep::Gate::default().finish()
        };
        if let Err(error) = result {
            eprintln!("{error:#}");
            std::process::exit(1);
        }
        return;
    }
    let result = match args.get(1).map(String::as_str) {
        Some("monitor-check") => monitor_check::run(),
        Some(action @ ("install" | "uninstall")) => {
            installer::install(&args[2..], action == "uninstall")
        }
        Some("graphics") => match args.get(2) {
            Some(action) if args.len() == 3 => installer::graphics(action),
            _ => Err(anyhow::anyhow!(
                "Usage: waydroid-on-demand graphics <intel | restore>"
            )),
        },
        Some("daemon") => daemon(),
        Some("refresh") => refresh(args.get(2).map(String::as_str)),
        Some(action @ ("launch" | "status" | "quit")) => {
            client(action, args.get(2).map(String::as_str))
        }
        _ => {
            println!(
                "Usage: waydroid-on-demand <install [--portrait] [--multi-window] | uninstall | graphics intel|restore | launch PACKAGE | refresh [PACKAGE] | status | quit | daemon>"
            );
            Ok(())
        }
    };
    if let Err(error) = result {
        eprintln!("{error:#}");
        notify(&format!("{error:#}"));
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn package_names_cannot_escape_directory() {
        for invalid in [
            "../../etc/shadow",
            "com.app;id",
            "com..app",
            "",
            "com/app.name",
        ] {
            assert!(!valid_package(invalid));
        }
        assert!(valid_package("com.economist.lamarr"));
    }
    #[test]
    fn desktop_actions_do_not_override_app_name() {
        let entry =
            desktop_fields("[Desktop Entry]\nName=Audible\n[Desktop Action test]\nName=Wrong\n");
        assert_eq!(entry.get("Name").map(String::as_str), Some("Audible"));
    }
    #[test]
    fn desktop_exec_escapes_special_characters() {
        assert_eq!(
            desktop_quote(Path::new("/tmp/a b/50%/app")),
            "\"/tmp/a b/50%%/app\""
        );
    }

    fn runtime() -> Runtime {
        Runtime {
            policy: Policy::default(),
            queue: VecDeque::new(),
            awaiting: None,
            children: Vec::new(),
            busy: Arc::new(AtomicBool::new(false)),
            stopping: Arc::new(AtomicBool::new(false)),
            status: Arc::new(Mutex::new(String::new())),
            active: false,
            monitor_warned: false,
            launches: Arc::default(),
            clock: Instant::now(),
            sleep_epoch: sleep::Gate::default().epoch().ok().flatten(),
            sleep_cancelled: false,
        }
    }

    #[test]
    fn duplicate_clicks_do_not_duplicate_startup() {
        let mut r = runtime();
        for _ in 0..10 {
            assert!(!r.event(Event::Launch("com.test.app".into(), Environment::new())));
        }
        assert_eq!(r.queue.len(), 1);
        r.queue.clear();
        r.awaiting = Some("com.test.app".into());
        r.event(Event::Launch("com.test.app".into(), Environment::new()));
        assert!(r.queue.is_empty());
    }

    #[test]
    fn sleep_cancels_pending_and_queued_apps_without_relaunch() -> Result<()> {
        let mut r = runtime();
        r.event(Event::Launch("com.test.queued".into(), Environment::new()));
        r.policy.launch("com.test.starting", 0);
        r.awaiting = Some("com.test.starting".into());
        r.cancel_for_sleep();
        assert!(r.queue.is_empty());
        assert!(r.policy.pending.is_empty());
        assert!(r.awaiting.is_none());
        for package in ["com.test.queued", "com.test.starting"] {
            let states = r
                .launches
                .lock()
                .map_err(|_| anyhow::anyhow!("lock poisoned"))?;
            assert_eq!(
                states.get(package).map(|state| state.0.as_str()),
                Some("failed")
            );
        }
        r.event(Event::Launch("com.test.late".into(), Environment::new()));
        assert!(r.queue.is_empty());
        let (sender, _) = mpsc::sync_channel(4);
        assert!(r.tick(&sender));
        Ok(())
    }

    #[test]
    fn sleep_waits_for_launch_worker_and_reaps_late_child() -> Result<()> {
        let mut r = runtime();
        r.busy.store(true, Ordering::SeqCst);
        r.cancel_for_sleep();
        let (sender, _) = mpsc::sync_channel(4);
        assert!(!r.tick(&sender));
        let child = Command::new("/usr/bin/sleep").arg("30").spawn()?;
        r.event(Event::Started("com.test.app".into(), Ok(child)));
        assert!(r.children.is_empty());
        assert!(!r.busy.load(Ordering::SeqCst));
        assert!(r.tick(&sender));
        Ok(())
    }

    #[test]
    fn first_window_unblocks_the_second_launch() {
        let mut r = runtime();
        r.awaiting = Some("com.test.app".into());
        r.policy.launch("com.test.app", 0);
        r.event(Event::Snapshot(vec![[
            "window1".into(),
            "waydroid.com.test.app".into(),
            String::new(),
            String::new(),
        ]]));
        assert!(r.awaiting.is_none());
        assert_eq!(
            r.launches
                .lock()
                .ok()
                .and_then(|states| states.get("com.test.app").map(|state| state.0.clone())),
            Some("ready".into())
        );
    }

    #[test]
    fn click_accepted_at_shutdown_boundary_is_not_lost() {
        let mut r = runtime();
        r.event(Event::Launch("com.test.app".into(), Environment::new()));
        r.stopping.store(true, Ordering::SeqCst);
        assert!(!r.event(Event::Stopped(Ok(()))));
        assert!(!r.stopping.load(Ordering::SeqCst));
        assert_eq!(r.queue.len(), 1);
    }

    #[test]
    fn failed_startup_releases_launch_slot() {
        let mut r = runtime();
        r.awaiting = Some("com.test.app".into());
        r.policy.launch("com.test.app", 0);
        r.busy.store(true, Ordering::SeqCst);
        r.event(Event::Started(
            "com.test.app".into(),
            Err("test failure".into()),
        ));
        assert!(!r.busy.load(Ordering::SeqCst));
        assert!(r.policy.pending.is_empty());
        assert!(r.awaiting.is_none());
        assert_eq!(
            r.launches
                .lock()
                .ok()
                .and_then(|states| states.get("com.test.app").map(|state| state.0.clone())),
            Some("failed".into())
        );
    }

    #[test]
    fn delayed_monitor_during_cold_start_does_not_exit_controller() {
        let mut r = runtime();
        r.active = true;
        r.clock = Instant::now() - Duration::from_secs(45);
        r.policy.launch("com.test.app", 0);
        let (sender, _receiver) = mpsc::sync_channel(4);
        assert!(!r.tick(&sender));
        assert!(r.monitor_warned);
        assert!(!r.stopping.load(Ordering::SeqCst));
        r.event(Event::Snapshot(vec![[
            "1".into(),
            "waydroid.com.test.app".into(),
            String::new(),
            String::new(),
        ]]));
        assert!(!r.monitor_warned);
        assert!(!r.tick(&sender));
    }

    #[test]
    fn dbus_contract_and_snapshot_sender_are_checked() -> Result<()> {
        if env::var_os("WAYDROID_TEST_DBUS").is_none() {
            return Ok(());
        }
        let client = Connection::session()?;
        let (sender, receiver) = mpsc::sync_channel(4);
        let compositor = client
            .unique_name()
            .context("Missing unique bus name")?
            .to_string();
        let _server = Builder::session()?
            .name(NAME)?
            .serve_at(
                "/Controller",
                Api {
                    sender,
                    compositor,
                    busy: Arc::new(AtomicBool::new(false)),
                    stopping: Arc::new(AtomicBool::new(false)),
                    status: Arc::new(Mutex::new("ok".into())),
                    launches: Arc::default(),
                    sleep_epoch: sleep::Gate::default().epoch()?,
                },
            )?
            .build()?;
        let api = proxy(&client)?;
        let status: String = api.call("Status", &())?;
        assert_eq!(status, "ok");
        let _: () = api.call("Snapshot", &("[]",))?;
        assert!(
            matches!(receiver.recv_timeout(Duration::from_secs(2))?, Event::Snapshot(rows) if rows.is_empty())
        );
        let stranger = Connection::session()?;
        let rejected: zbus::Result<()> = proxy(&stranger)?.call("Snapshot", &("[]",));
        assert!(rejected.is_err());
        let bad_json: zbus::Result<()> = api.call("Snapshot", &("not json",));
        assert!(bad_json.is_err());
        let bad_package: zbus::Result<()> =
            api.call("Launch", &("../../etc/passwd", Environment::new()));
        assert!(bad_package.is_err());
        Ok(())
    }
}
