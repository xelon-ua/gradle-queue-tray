//! The settings of the queue, in the `config.json` of its home: what the window for them reads and writes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// The settings the window shows: the name in the file, and what it is called.
pub const FIELDS: [(&str, &str); 5] = [
    ("start_percent", "Start a build at or below"),
    ("pause_percent", "Pause the newest build above"),
    ("budget_min", "Builds side by side, at least"),
    ("budget_max", "Builds side by side, at most"),
    ("workers_max", "Gradle workers of one build"),
];

pub fn path() -> PathBuf {
    let home = std::env::var_os("GRADLEQ_HOME").filter(|home| !home.is_empty()).map(PathBuf::from);
    home.unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".gradle-queue")).join("config.json")
}

/// What the queue takes for a setting the file does not name: the same sums as its `config.py`.
pub fn defaults(cores: u32, memory_gb: u64) -> [u32; 5] {
    let budget_max = (memory_gb / 10).min(u64::from(cores / 3)).max(1) as u32;
    // Python rounds a half to the even number.
    let workers = (f64::from(cores) * 0.6).round_ties_even().max(1.0) as u32;
    [70, 90, 1, budget_max, workers]
}

/// The file; one that is not there has no settings.
pub fn read(path: &Path) -> Result<Map<String, Value>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(format!("config.json could not be read: {e}")),
    };
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(Value::Object(file)) => Ok(file),
        Ok(_) => Err("config.json must hold a JSON object.".to_string()),
        Err(e) => Err(format!("config.json is not valid JSON: {e}")),
    }
}

/// What the queue works with, as the boxes show it: what the file sets, and the default where it sets nothing.
pub fn shown(file: &Map<String, Value>, defaults: &[u32; 5]) -> [String; 5] {
    let mut i = 0;
    FIELDS.map(|(key, _)| {
        i += 1;
        file.get(key).map_or_else(|| defaults[i - 1].to_string(), Value::to_string)
    })
}

/// Put what was typed into the settings, unless the queue would refuse the file then.
pub fn change(file: &mut Map<String, Value>, typed: &[&str; 5], defaults: &[u32; 5]) -> Result<(), String> {
    let mut set = [None; 5];
    for (i, text) in typed.iter().enumerate() {
        let text = text.trim();
        if !text.is_empty() {
            let number = text.parse::<u32>().ok().filter(|number| *number >= 1);
            set[i] = Some(number.ok_or_else(|| format!("{}: a whole number of at least 1, not “{text}”.", FIELDS[i].1))?);
        }
    }
    let now: Vec<u32> = (0..5).map(|i| set[i].unwrap_or(defaults[i])).collect();
    let (start, pause, least, most) = (now[0], now[1], now[2], now[3]);
    if pause > 100 {
        return Err(format!("Builds pause above 100% at most, not {pause}%."));
    }
    if start >= pause {
        return Err(format!("Builds pause above {pause}%, so they have to start below it, not at {start}%."));
    }
    if least > most {
        return Err(format!("At least {least} builds side by side does not go with at most {most}."));
    }
    if let Some(first) = file.get("budget_initial").and_then(Value::as_u64) {
        if first < u64::from(least) || first > u64::from(most) {
            return Err(format!(
                "The file sets budget_initial to {first}, which is outside {least} to {most}. Change it in the file first."
            ));
        }
    }
    // A default is not written: the queue goes on working it out, also when the computer changes.
    for (i, (key, _)) in FIELDS.iter().enumerate() {
        match set[i].filter(|number| *number != defaults[i]) {
            Some(number) => file.insert(key.to_string(), Value::from(number)),
            None => file.remove(*key),
        };
    }
    Ok(())
}

/// The queue reads the file while it works: it must never find half of one.
pub fn write(path: &Path, file: &Map<String, Value>) -> io::Result<()> {
    if let Some(home) = path.parent() {
        fs::create_dir_all(home)?;
    }
    let new = path.with_extension("json.new");
    fs::write(&new, serde_json::to_string_pretty(file)? + "\n")?;
    fs::rename(&new, path)
}
