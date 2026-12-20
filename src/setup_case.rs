//! Development-only replay of the recorded temporary-directory setup cases.
use crate::setup::Config;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::path::Path;

fn snapshot(cfg: &Config) -> Value {
    let mut result = serde_json::Map::new();
    for (section, entries) in cfg.0.get_map_ref() {
        if section == "DEFAULT" {
            continue;
        }
        let mut values = serde_json::Map::new();
        if let Some(defaults) = cfg.0.get_map_ref().get("DEFAULT") {
            for key in defaults.keys() {
                values.insert(key.clone(), json!(cfg.0.get(section, key)));
            }
        }
        for key in entries.keys() {
            values.insert(key.clone(), json!(cfg.0.get(section, key)));
        }
        result.insert(section.clone(), Value::Object(values));
    }
    Value::Object(result)
}

pub fn run(case: &Value) -> Result<Value> {
    let mut cfg = Config::parse(case["config"].as_str().context("config")?)?;
    cfg.initialized()?;
    let mut backup = case
        .get("backup")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut rule = false;
    let mut snapshots = Vec::new();
    for step in case["steps"].as_array().context("steps")? {
        match step[0].as_str().context("action")? {
            "install" => {
                let multi = match step[1].as_str().unwrap_or("single-window") {
                    "single-window" => false,
                    "multi-window" => true,
                    _ => anyhow::bail!("invalid mode"),
                };
                let dimensions = step
                    .get(2)
                    .map(|width| -> Result<_> {
                        Ok((
                            width.as_str().context("width")?.parse()?,
                            step[3].as_str().context("height")?.parse()?,
                        ))
                    })
                    .transpose()?;
                let old = backup.get_or_insert_with(|| cfg.writes());
                cfg.install(&Config::parse(old)?, multi, dimensions)?;
                rule = true;
            }
            "remove" => {
                if let Some(old) = backup.take() {
                    cfg.restore_lifecycle(&Config::parse(&old)?);
                }
                rule = false;
            }
            "graphics" => {
                if step[1] == "intel" {
                    backup.get_or_insert_with(|| cfg.writes());
                    cfg.intel(Path::new("/dev/dri/renderD129"))?;
                } else {
                    cfg.restore_graphics(&Config::parse(
                        backup.as_ref().context("missing backup")?,
                    )?);
                }
            }
            _ => anyhow::bail!("unknown step"),
        }
        // A disk write/read is part of each original operation.
        cfg = Config::parse(&cfg.writes())?;
        snapshots.push(json!({"config":snapshot(&cfg),"backup":backup.is_some(),"rule":rule}));
    }
    Ok(json!({"snapshots":snapshots}))
}
