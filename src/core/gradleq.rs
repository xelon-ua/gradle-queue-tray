//! Where `gradleq` is, and how it is started.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gradleq {
    pub path: PathBuf,
}

impl Gradleq {
    /// The one the user chose, when it is there, else the first of `places` that is.
    pub fn find(chosen: Option<&str>) -> Option<Gradleq> {
        chosen.map(PathBuf::from).into_iter().chain(places()).find(|path| path.is_file()).map(|path| Gradleq { path })
    }

    /// Without a window: the app has none to show it in.
    pub fn command(&self, args: &[&str]) -> Command {
        let script = self.path.extension().is_none() && cfg!(windows);
        let mut command = if script {
            // The launcher of a checkout is a Python script.
            let mut command = Command::new(if on_path("py.exe").is_some() { "py" } else { "python" });
            command.arg(&self.path);
            command
        } else {
            Command::new(&self.path)
        };
        command.args(args).stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        command
    }

    /// Cancel a job. The error is what `gradleq` said.
    pub fn cancel(&self, job: u32) -> Result<(), String> {
        let output = self.command(&["cancel", &job.to_string()]).output().map_err(|e| e.to_string())?;
        if output.status.success() {
            return Ok(());
        }
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.trim().trim_start_matches("gradleq: ");
        Err(if said.is_empty() { format!("gradleq cancel ended with {}", output.status) } else { said.to_string() })
    }
}

/// Where `gradleq setup` puts the command, then `PATH`, then where the README says to clone to.
pub fn places() -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["gradleq.cmd", "gradleq.exe", "gradleq.bat"] } else { &["gradleq"] };
    let mut places = Vec::new();
    if let Some(home) = home() {
        places.extend(names.iter().map(|name| home.join(".local").join("bin").join(name)));
    }
    places.extend(names.iter().filter_map(|name| on_path(name)));
    if cfg!(windows) {
        if let Some(data) = env::var_os("LOCALAPPDATA") {
            places.push(Path::new(&data).join("gradle-queue").join("bin").join("gradleq"));
        }
    } else if let Some(home) = home() {
        places.push(home.join(".local/share/gradle-queue/bin/gradleq"));
    }
    places
}

pub fn home() -> Option<PathBuf> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

fn on_path(name: &str) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?).map(|dir| dir.join(name)).find(|path| path.is_file())
}
