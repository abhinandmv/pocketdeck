//! Running a Key's Action on this computer. Called off the async runtime: these block.

use std::{
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::pages::Action;

/// A shell command that's still running after this counts as started fine (a server, say).
const SHELL_WAIT: Duration = Duration::from_secs(10);

pub fn run(action: &Action) -> Result<(), String> {
    match action {
        Action::OpenUrl { url } => {
            tauri_plugin_opener::open_url(url, None::<&str>).map_err(|e| format!("Couldn't open {url}: {e}"))
        }
        Action::LaunchApp { app } => launch(app),
        Action::Shell { command } => shell(command),
        Action::GoToPage { .. } => Ok(()), // the Deck does this itself
    }
}

fn launch(app: &str) -> Result<(), String> {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.args(["-a", app]);
        c
    } else if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.args(["/C", "start", "", app]);
        c
    } else {
        Command::new(app)
    };
    // `open -a` and `start` return quickly; their exit code says whether the app was found.
    let status = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Couldn't launch {app}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("Couldn't find the app \"{app}\"."))
    }
}

fn shell(command: &str) -> Result<(), String> {
    let mut child = shell_command(command)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn't start the command: {e}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(match status.code() {
                    Some(code) => format!("\"{command}\" exited with code {code}."),
                    None => format!("\"{command}\" was stopped."),
                })
            }
            Ok(None) if started.elapsed() < SHELL_WAIT => thread::sleep(Duration::from_millis(100)),
            Ok(None) => {
                // Still running: leave it be, and reap it whenever it ends.
                thread::spawn(move || child.wait());
                return Ok(());
            }
            Err(e) => return Err(format!("Lost track of the command: {e}")),
        }
    }
}

#[cfg(unix)]
fn shell_command(command: &str) -> Command {
    // A login shell, because an app started from the Dock or at login doesn't get the PATH the
    // user's terminal has (Homebrew tools would be "not found").
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let mut c = Command::new(shell);
    c.args(["-lc", command]);
    c
}

#[cfg(windows)]
fn shell_command(command: &str) -> Command {
    let mut c = Command::new("cmd");
    c.args(["/C", command]);
    c
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn shell_results() {
        assert!(run(&Action::Shell { command: "true".into() }).is_ok());
        let err = run(&Action::Shell { command: "exit 3".into() }).unwrap_err();
        assert!(err.contains("code 3"), "{err}");
    }
}
