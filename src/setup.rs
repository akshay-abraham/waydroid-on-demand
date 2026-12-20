//! One-time configuration operations shared by the native installer and tests.
use anyhow::{Context, Result, ensure};
use configparser::ini::{Ini, IniDefault};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const DISPLAY_KEYS: [&str; 2] = ["persist.waydroid.width", "persist.waydroid.height"];
pub const GPU_KEYS: [&str; 5] = [
    "ro.hardware.gralloc",
    "ro.hardware.egl",
    "ro.hardware.vulkan",
    "gralloc.gbm.device",
    "debug.hwui.renderer",
];
pub const LIFECYCLE: [(&str, &str); 2] = [
    ("persist.waydroid.multi_windows", "false"),
    ("persist.waydroid.suspend", "false"),
];

pub struct Paths {
    pub config: PathBuf,
    pub backup: PathBuf,
    pub graphics_backup: PathBuf,
    pub rule: PathBuf,
    pub sleep_binary: PathBuf,
    pub sleep_unit: PathBuf,
    pub sleep_dropin: PathBuf,
    pub drm: PathBuf,
    pub dev: PathBuf,
}

impl Default for Paths {
    fn default() -> Self {
        Self {
            config: "/var/lib/waydroid/waydroid.cfg".into(),
            backup: "/var/lib/waydroid/waydroid.cfg.before-on-demand".into(),
            graphics_backup: "/var/lib/waydroid/waydroid.cfg.before-intel-selection".into(),
            rule: "/etc/polkit-1/rules.d/49-waydroid-on-demand.rules".into(),
            sleep_binary: "/usr/local/libexec/waydroid-on-demand-sleep".into(),
            sleep_unit: "/etc/systemd/system/waydroid-on-demand-sleep.service".into(),
            sleep_dropin:
                "/etc/systemd/system/waydroid-container.service.d/50-on-demand-sleep.conf".into(),
            drm: "/sys/class/drm".into(),
            dev: "/dev/dri".into(),
        }
    }
}

pub struct Config(pub Ini);

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        // Reject syntax accepted more liberally by the Rust parser. Never silently
        // merge duplicate options or interpret sectionless data as defaults.
        let mut section: Option<String> = None;
        let mut sections = HashSet::new();
        let mut keys = HashSet::new();
        let mut key_indent = None;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with(['#', ';']) {
                continue;
            }
            let indent = line.len() - line.trim_start().len();
            if key_indent.is_some_and(|previous| indent > previous) {
                continue;
            }
            if let Some(header) = trimmed.strip_prefix('[') {
                let end = header.find(']').context("Malformed INI section")?;
                let name = header[..end].to_owned();
                ensure!(
                    sections.insert(name.clone()),
                    "Duplicate INI section: {name}"
                );
                section = Some(name);
                key_indent = None;
            } else {
                let section = section.as_ref().context("INI option outside a section")?;
                let end = trimmed
                    .find(['=', ':'])
                    .context("INI options require a value delimiter")?;
                let key = trimmed[..end].trim().to_lowercase();
                ensure!(!key.is_empty(), "Empty INI option name");
                ensure!(
                    keys.insert((section.clone(), key.clone())),
                    "Duplicate INI option: {key}"
                );
                key_indent = Some(indent);
            }
        }
        let mut defaults = IniDefault::default();
        defaults.case_sensitive = true;
        defaults.default_section = "DEFAULT".into();
        defaults.enable_inline_comments = false;
        defaults.cascade_defaults = true;
        defaults.multiline = true;
        let mut ini = Ini::new_from_defaults(defaults);
        ini.read(text.to_owned()).map_err(anyhow::Error::msg)?;
        for entries in ini.get_mut_map().values_mut() {
            let normalized = std::mem::take(entries)
                .into_iter()
                .map(|(key, value)| (key.to_lowercase(), value))
                .collect();
            *entries = normalized;
        }
        Ok(Self(ini))
    }

    pub fn load(path: &Path) -> Result<Self> {
        Self::parse(
            &fs::read_to_string(path)
                .with_context(|| format!("Could not read {}", path.display()))?,
        )
    }

    pub fn writes(&self) -> String {
        // configparser emits default values without a header. Python requires
        // [DEFAULT], so retain that header when defaults are present.
        let text = self.0.writes();
        if self
            .0
            .get_map_ref()
            .get("DEFAULT")
            .is_some_and(|entries| !entries.is_empty())
        {
            format!("[DEFAULT]\n{text}")
        } else {
            text
        }
    }

    pub fn initialized(&self) -> Result<()> {
        ensure!(
            self.0.get_map_ref().contains_key("waydroid"),
            "Waydroid must be initialized first."
        );
        Ok(())
    }

    fn restore_key(&mut self, old: &Self, section: &str, key: &str) {
        if let Some(value) = old.0.get(section, key) {
            self.0.setstr(section, key, Some(&value));
        } else {
            self.0.remove_key(section, key);
        }
    }

    pub fn install(
        &mut self,
        old: &Self,
        multi_window: bool,
        dimensions: Option<(u32, u32)>,
    ) -> Result<()> {
        self.0.get_mut_map().entry("properties".into()).or_default();
        if let Some((width, height)) = dimensions {
            ensure!(
                (160..=9999).contains(&width) && (160..=9999).contains(&height),
                "Android display dimensions are outside supported bounds."
            );
        }
        for (key, value) in LIFECYCLE {
            self.0.setstr("properties", key, Some(value));
        }
        self.0.setstr(
            "properties",
            LIFECYCLE[0].0,
            Some(if multi_window { "true" } else { "false" }),
        );
        if let Some((width, height)) = dimensions {
            self.0
                .setstr("properties", DISPLAY_KEYS[0], Some(&width.to_string()));
            self.0
                .setstr("properties", DISPLAY_KEYS[1], Some(&height.to_string()));
        } else {
            for key in DISPLAY_KEYS {
                self.restore_key(old, "properties", key);
            }
        }
        Ok(())
    }

    pub fn restore_lifecycle(&mut self, old: &Self) {
        self.0.get_mut_map().entry("properties".into()).or_default();
        for key in LIFECYCLE
            .into_iter()
            .map(|(key, _)| key)
            .chain(DISPLAY_KEYS)
        {
            self.restore_key(old, "properties", key);
        }
    }

    pub fn intel(&mut self, node: &Path) -> Result<()> {
        self.0.get_mut_map().entry("properties".into()).or_default();
        self.0.setstr(
            "waydroid",
            "drm_device",
            Some(node.to_str().context("Render node is not UTF-8")?),
        );
        for key in GPU_KEYS {
            self.0.remove_key("properties", key);
        }
        Ok(())
    }

    pub fn restore_graphics(&mut self, old: &Self) {
        self.0.get_mut_map().entry("properties".into()).or_default();
        self.restore_key(old, "waydroid", "drm_device");
        for key in GPU_KEYS {
            self.restore_key(old, "properties", key);
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let temporary = path.with_extension("on-demand-new");
        // On open failure, leave an existing file alone. After successful
        // creation, clean up our own temporary file on any later failure.
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = (|| {
            use std::io::Write;
            output.write_all(self.writes().as_bytes())?;
            let status = Command::new("/usr/bin/cp")
                .args([
                    "--attributes-only",
                    "--preserve=mode,timestamps,xattr",
                    "--",
                ])
                .arg(path)
                .arg(&temporary)
                .status()?;
            ensure!(
                status.success(),
                "Could not preserve configuration metadata"
            );
            output.sync_all()?;
            fs::rename(&temporary, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

pub fn copy_preserving(source: &Path, destination: &Path) -> Result<()> {
    let status = Command::new("/usr/bin/cp")
        .args(["--preserve=mode,timestamps,xattr", "--"])
        .arg(source)
        .arg(destination)
        .status()?;
    ensure!(
        status.success(),
        "Could not copy {} to {}",
        source.display(),
        destination.display()
    );
    Ok(())
}

pub fn intel_node(paths: &Paths) -> Result<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(nodes) = fs::read_dir(&paths.drm) {
        for node in nodes.flatten() {
            let name = node.file_name();
            if !name.to_string_lossy().starts_with("renderD") {
                continue;
            }
            let device = node.path().join("device");
            if fs::read_to_string(device.join("vendor")).is_ok_and(|s| s.trim() == "0x8086") {
                let driver = fs::read_link(device.join("driver"))
                    .ok()
                    .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
                if !matches!(driver.as_deref(), Some("i915" | "xe")) {
                    continue;
                }
                let target = paths.dev.join(name);
                if target.exists() {
                    let primary =
                        fs::read_to_string(device.join("boot_vga")).is_ok_and(|s| s.trim() == "1");
                    candidates.push((!primary, target));
                }
            }
        }
    }
    candidates.sort();
    candidates
        .into_iter()
        .next()
        .map(|(_, path)| path)
        .context("No supported Intel DRM render node was found.")
}

pub fn graphics(paths: &Paths, restore: bool) -> Result<()> {
    let mut cfg = Config::load(&paths.config)?;
    cfg.initialized()?;
    if restore {
        ensure!(
            paths.graphics_backup.exists(),
            "No saved graphics configuration exists."
        );
        cfg.restore_graphics(&Config::load(&paths.graphics_backup)?);
        println!("Restored the previous graphics selection.");
    } else {
        let node = intel_node(paths)?;
        if !paths.graphics_backup.exists() {
            copy_preserving(&paths.config, &paths.graphics_backup)?;
        }
        cfg.intel(&node)?;
        println!(
            "Selected Intel GPU {}; removed conflicting graphics overrides.",
            node.display()
        );
    }
    cfg.save(&paths.config)
}

pub fn polkit_rule(username: &str, uid: u32) -> Result<String> {
    ensure!(uid != 0, "A regular desktop user is required.");
    Ok(include_str!("../assets/polkit.rules.in")
        .replace("USERNAME", &serde_json::to_string(username)?)
        .replace(
            "USER_UNIT",
            &serde_json::to_string(&format!("user@{uid}.service"))?,
        )
        .replace("USER_ID", &serde_json::to_string(&uid.to_string())?))
}

pub fn require_root() -> Result<()> {
    ensure!(
        nix::unistd::geteuid().is_root(),
        "This administrative operation requires sudo."
    );
    Ok(())
}

pub fn write_mode(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

pub fn sleep_install(paths: &Paths, binary: &Path) -> Result<()> {
    ensure!(
        binary.is_file(),
        "Build the Rust executable before installing the sleep guard."
    );
    if let Some(parent) = paths.sleep_binary.parent() {
        fs::create_dir_all(parent)?;
    }
    copy_executable(binary, &paths.sleep_binary)?;
    write_mode(
        &paths.sleep_unit,
        include_bytes!("../systemd/waydroid-on-demand-sleep.service"),
        0o644,
    )?;
    write_mode(
        &paths.sleep_dropin,
        include_bytes!("../systemd/50-on-demand-sleep.conf"),
        0o644,
    )?;
    Ok(())
}

pub fn copy_executable(source: &Path, destination: &Path) -> Result<()> {
    if source == destination {
        return Ok(());
    }
    use std::os::unix::fs::PermissionsExt;
    let temporary = destination.with_extension("new");
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    let result = (|| {
        std::io::copy(&mut fs::File::open(source)?, &mut output)?;
        output.set_permissions(fs::Permissions::from_mode(0o755))?;
        output.sync_all()?;
        fs::rename(&temporary, destination)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub fn sleep_remove(paths: &Paths) -> Result<()> {
    for path in [&paths.sleep_unit, &paths.sleep_dropin, &paths.sleep_binary] {
        remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn frozen_python_setup_cases_match_native_transformations() -> Result<()> {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../tests/fixtures/setup.json"))?;
        assert_eq!(cases.len(), 18);
        for (index, case) in cases.iter().enumerate() {
            let actual = crate::setup_case::run(&case["input"]);
            if case["expected"].get("error").is_some() {
                assert!(actual.is_err(), "case {index} should reject input");
            } else {
                assert_eq!(actual?, case["expected"], "case {index}");
            }
        }
        Ok(())
    }

    #[test]
    fn malformed_or_duplicate_ini_is_rejected_before_writes() {
        for text in [
            "a=b",
            "[properties]\na",
            "[properties]\na=1\nA=2",
            "[properties]\na=1\n[properties]\nb=2",
            "[broken",
        ] {
            assert!(Config::parse(text).is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn intel_prefers_primary_node_and_missing_gpu_preserves_config() -> Result<()> {
        let root = tempfile::tempdir()?;
        let paths = Paths {
            config: root.path().join("waydroid.cfg"),
            graphics_backup: root.path().join("backup"),
            drm: root.path().join("drm"),
            dev: root.path().join("dev"),
            ..Paths::default()
        };
        fs::create_dir_all(&paths.dev)?;
        fs::write(&paths.config, "[waydroid]\narch=x86_64\n")?;
        assert!(graphics(&paths, false).is_err());
        assert_eq!(
            fs::read_to_string(&paths.config)?,
            "[waydroid]\narch=x86_64\n"
        );
        assert!(!paths.graphics_backup.exists());
        for (name, vendor, driver, primary) in [
            ("renderD128", "0x10de", "nouveau", false),
            ("renderD129", "0x8086", "i915", false),
            ("renderD130", "0x8086", "xe", true),
        ] {
            let device = paths.drm.join(name).join("device");
            fs::create_dir_all(&device)?;
            fs::write(device.join("vendor"), vendor)?;
            fs::write(device.join("boot_vga"), if primary { "1" } else { "0" })?;
            std::os::unix::fs::symlink(root.path().join(driver), device.join("driver"))?;
            fs::write(paths.dev.join(name), "")?;
        }
        assert_eq!(intel_node(&paths)?, paths.dev.join("renderD130"));
        Ok(())
    }

    #[test]
    fn atomic_config_write_preserves_mode_and_does_not_overwrite_stale_temp() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir()?;
        let path = root.path().join("waydroid.cfg");
        fs::write(&path, "[waydroid]\narch=x86_64\n")?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
        let mut cfg = Config::load(&path)?;
        cfg.0
            .setstr("properties", "custom", Some("100% # ; literal"));
        cfg.save(&path)?;
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o640);
        assert_eq!(
            Config::load(&path)?
                .0
                .get("properties", "custom")
                .as_deref(),
            Some("100% # ; literal")
        );
        let original = fs::read(&path)?;
        fs::write(path.with_extension("on-demand-new"), "unrelated")?;
        assert!(cfg.save(&path).is_err());
        assert_eq!(fs::read(&path)?, original);
        assert_eq!(
            fs::read_to_string(path.with_extension("on-demand-new"))?,
            "unrelated"
        );
        Ok(())
    }

    #[test]
    fn root_sleep_copy_is_independent_repeatable_and_removal_is_scoped() -> Result<()> {
        let root = tempfile::tempdir()?;
        let paths = Paths {
            sleep_binary: root.path().join("libexec/controller"),
            sleep_unit: root.path().join("unit"),
            sleep_dropin: root.path().join("dropin/sleep.conf"),
            ..Paths::default()
        };
        let source = root.path().join("source");
        fs::write(&source, b"build one")?;
        sleep_install(&paths, &source)?;
        fs::write(&source, b"build two")?;
        assert_eq!(fs::read(&paths.sleep_binary)?, b"build one");
        sleep_install(&paths, &source)?;
        assert_eq!(fs::read(&paths.sleep_binary)?, b"build two");
        assert!(fs::read_to_string(&paths.sleep_unit)?.contains("RequiredBy=sleep.target"));
        let unrelated = root.path().join("other");
        fs::write(&unrelated, "keep")?;
        sleep_remove(&paths)?;
        sleep_remove(&paths)?;
        assert!(!paths.sleep_binary.exists());
        assert!(!paths.sleep_unit.exists());
        assert!(!paths.sleep_dropin.exists());
        assert_eq!(fs::read_to_string(unrelated)?, "keep");
        Ok(())
    }

    #[test]
    fn native_polkit_rule_keeps_existing_security_contract() -> Result<()> {
        let root = tempfile::tempdir()?;
        let rule = root.path().join("rule.js");
        fs::write(&rule, polkit_rule("desktop_user", 1234)?)?;
        if Path::new("/usr/bin/node").exists() {
            let test = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/polkit.js");
            assert!(
                Command::new("/usr/bin/node")
                    .arg(test)
                    .arg(rule)
                    .args(["desktop_user", "1234"])
                    .status()?
                    .success()
            );
        }
        assert!(polkit_rule("root", 0).is_err());
        Ok(())
    }
}
