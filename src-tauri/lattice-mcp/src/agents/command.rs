//! Running a program and reading its output without ever waiting on it past
//! a limit: an agent's own `mcp add`, and the login shell asked for its
//! environment.

#[cfg(not(windows))]
use std::path::PathBuf;
use std::{
    io::Read as _,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// How long an agent's own command may run.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);

/// The environment the login shell sets, as `(name, value)` pairs; empty when
/// there is no shell to ask or it does not answer in time.
// Windows has no login shell; `Env::current` reads the registry there.
#[cfg(not(windows))]
pub fn login_env() -> Vec<(String, String)> {
    let Some(shell) = std::env::var_os("SHELL").map(PathBuf::from) else {
        return Vec::new();
    };
    // Interactive too: `PATH` is set in `.zshrc` as often as in `.zprofile`.
    let mut command = Command::new(shell);
    command.args(["-l", "-i", "-c", "env"]);
    match run_command(command, Duration::from_secs(5)) {
        Ok(output) => output
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| (key.to_string(), value.to_string()))
            .collect(),
        Err(_) => Vec::new(),
    }
}

/// Run `command`; its output on success, its error text on failure. Nothing
/// it does, a background process holding its output open included, keeps this
/// past `limit`, plus a second to collect what the finished command wrote.
pub fn run_command(mut command: Command, limit: Duration) -> Result<String, String> {
    // A program started from the windowed app would open a console window.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let (sender, receiver) = std::sync::mpsc::channel::<(bool, Vec<u8>)>();
    for (is_err, stream) in [
        (false, child.stdout.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>)),
        (true, child.stderr.take().map(|s| Box::new(s) as Box<dyn std::io::Read + Send>)),
    ] {
        let Some(mut stream) = stream else { continue };
        let sender = sender.clone();
        std::thread::spawn(move || {
            let mut buffer = [0u8; 4096];
            while let Ok(read @ 1..) = stream.read(&mut buffer) {
                if sender.send((is_err, buffer[..read].to_vec())).is_err() {
                    break;
                }
            }
        });
    }
    drop(sender);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let until = Instant::now() + limit;
    let mut status = None;
    let mut finished_at = None;
    loop {
        match receiver.recv_timeout(Duration::from_millis(30)) {
            Ok((is_err, chunk)) => {
                if is_err { &mut err } else { &mut out }.extend(chunk);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) if status.is_some() => break,
            Err(_) => {}
        }
        if status.is_none() {
            match child.try_wait() {
                Ok(Some(done)) => {
                    status = Some(done);
                    finished_at = Some(Instant::now());
                }
                Ok(None) if Instant::now() >= until => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("The command did not finish in time.".to_string());
                }
                Ok(None) => {}
                Err(error) => return Err(error.to_string()),
            }
        } else if finished_at.is_some_and(|at| at.elapsed() > Duration::from_secs(1)) {
            break;
        }
    }
    let status = status.expect("the loop ends only once the child has");
    let (out, err) =
        (String::from_utf8_lossy(&out).into_owned(), String::from_utf8_lossy(&err).into_owned());
    if status.success() {
        Ok(out)
    } else {
        let message = if err.trim().is_empty() { out } else { err };
        Err(message.trim().to_string())
    }
}
