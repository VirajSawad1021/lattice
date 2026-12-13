//! Windows terminal sessions backed by ConPTY (Windows 10 1809 and later).
use crate::host::{Sink, StreamBody};
use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

pub(crate) fn login_shell() -> PathBuf {
    let powershell = crate::commands::resolve("pwsh.exe");
    if powershell.is_file() {
        return powershell;
    }
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

/// The arguments PowerShell starts with in a terminal tab.
pub(crate) fn powershell_args() -> Vec<String> {
    vec!["-NoLogo".to_string(), "-NoExit".to_string()]
}

fn windows_powershell() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe")
}

fn cmd_exe() -> PathBuf {
    std::env::var_os("ComSpec")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"))
}

/// Git for Windows' `bash.exe`, from its install folder (the one `git` is in).
fn git_bash() -> Option<PathBuf> {
    let git = crate::commands::resolve("git.exe");
    let root = git.parent()?.parent()?;
    ["bin\\bash.exe", "usr\\bin\\bash.exe"]
        .iter()
        .map(|relative| root.join(relative))
        .find(|path| path.is_file())
}

/// The shells Settings › Terminal offers on Windows, where installed.
pub(crate) fn shell_choices() -> Vec<super::launch::ShellChoice> {
    let choice = |label: &str, program: &str| super::launch::ShellChoice {
        label: label.to_string(),
        program: program.to_string(),
    };
    let mut choices = Vec::new();
    if crate::commands::resolve("pwsh.exe").is_file() {
        choices.push(choice("PowerShell 7", "pwsh"));
    }
    choices.push(choice("Windows PowerShell", "powershell"));
    choices.push(choice("cmd", "cmd"));
    if git_bash().is_some() {
        choices.push(choice("Git Bash", "git-bash"));
    }
    choices
}

/// The program and arguments for a stored Windows shell choice, or `None`
/// for the default or one that is no longer installed.
pub(crate) fn chosen_shell(choice: Option<&str>) -> Option<(PathBuf, Vec<String>)> {
    match choice? {
        "pwsh" => {
            let path = crate::commands::resolve("pwsh.exe");
            path.is_file().then(|| (path, powershell_args()))
        }
        "powershell" => Some((windows_powershell(), powershell_args())),
        "cmd" => Some((cmd_exe(), Vec::new())),
        "git-bash" => git_bash().map(|path| (path, vec!["-i".to_string()])),
        _ => None,
    }
}

pub struct Session {
    window: String,
    root: PathBuf,
    name: String,
    program: PathBuf,
    pub(super) pid: Option<u32>,
    job: Arc<crate::platform_windows::ProcessJob>,
    master: Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>,
    input: mpsc::Sender<Vec<u8>>,
    killer: Arc<Mutex<Box<dyn ChildKiller + Send + Sync>>>,
    stop: Arc<AtomicBool>,
    unread: Arc<AtomicUsize>,
    exit: Arc<(Mutex<bool>, Condvar)>,
}

pub(crate) struct Hangup {
    killer: Arc<Mutex<Box<dyn ChildKiller + Send + Sync>>>,
    exit: Arc<(Mutex<bool>, Condvar)>,
    job: Arc<crate::platform_windows::ProcessJob>,
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { cols: cols.clamp(2, 1000), rows: rows.clamp(1, 500), pixel_width: 0, pixel_height: 0 }
}

impl Session {
    pub fn spawn(
        window: String, root: PathBuf, cols: u16, rows: u16, output: Arc<dyn Sink<StreamBody>>,
    ) -> Result<Self, String> {
        let launch = super::shell_launch();
        let cwd = super::shell_cwd(&root);
        Self::spawn_with(&launch, window, root, &cwd, cols, rows, output)
    }

    /// Start the shell Settings › Terminal chose (`launch`) in `cwd`.
    pub fn spawn_with(
        launch: &super::ShellLaunch, window: String, root: PathBuf, cwd: &Path, cols: u16,
        rows: u16, output: Arc<dyn Sink<StreamBody>>,
    ) -> Result<Self, String> {
        let pair =
            native_pty_system().openpty(size(cols, rows)).map_err(|error| error.to_string())?;
        let shell = launch.program.clone();
        let name = launch.name();
        let mut command = CommandBuilder::new(&shell);
        let powershell = {
            let lower = name.to_ascii_lowercase();
            lower.starts_with("powershell") || lower.starts_with("pwsh")
        };
        command.args(&launch.args);
        if powershell {
            // Windows PowerShell 5.1 treats `[`/`]` in its inherited working
            // directory as wildcards and falls back to its own folder, so an
            // Overleaf project named "[EMNLP] …" would open in System32. Start
            // in the folder, then move there literally.
            command.args(["-Command", &super::set_location_script(cwd)]);
        }
        command.cwd(cwd);
        command.env("PATH", super::with_path_prefix(crate::commands::child_path()));
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env("TERM_PROGRAM", "Lattice");
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(|error| format!("Could not start a shell: {error}"))?;
        drop(pair.slave);
        let pid = child.process_id();
        let job =
            match pid.and_then(|pid| crate::platform_windows::ProcessJob::for_process(pid).ok()) {
                Some(job) => Arc::new(job),
                None => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("Could not supervise the Windows terminal process tree.".into());
                }
            };
        let killer = Arc::new(Mutex::new(child.clone_killer()));
        let mut reader = pair.master.try_clone_reader().map_err(|error| error.to_string())?;
        let mut writer = pair.master.take_writer().map_err(|error| error.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let unread = Arc::new(AtomicUsize::new(0));
        let exit = Arc::new((Mutex::new(false), Condvar::new()));
        let (input, keys) = mpsc::channel::<Vec<u8>>();
        std::thread::spawn(move || {
            while let Ok(bytes) = keys.recv() {
                if writer.write_all(&bytes).and_then(|_| writer.flush()).is_err() {
                    break;
                }
            }
        });
        let (reader_stop, reader_unread) = (Arc::clone(&stop), Arc::clone(&unread));
        let reader_output = output.clone();
        let read_thread = std::thread::spawn(move || {
            let mut bytes = vec![0; 64 * 1024];
            let mut page_alive = true;
            loop {
                while page_alive
                    && reader_unread.load(Ordering::Acquire) > 2 * 1024 * 1024
                    && !reader_stop.load(Ordering::Acquire)
                {
                    std::thread::sleep(Duration::from_millis(5));
                }
                match reader.read(&mut bytes) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        if page_alive {
                            reader_unread.fetch_add(count, Ordering::AcqRel);
                            page_alive = reader_output
                                .send(StreamBody::Raw(bytes[..count].to_vec()))
                                .is_ok();
                        }
                    }
                }
            }
        });
        let master = Arc::new(Mutex::new(Some(pair.master)));
        let child_master = Arc::clone(&master);
        let child_job = Arc::clone(&job);
        let (child_exit, child_stop) = (Arc::clone(&exit), Arc::clone(&stop));
        std::thread::spawn(move || {
            let status = child.wait().ok().map(|status| status.exit_code());
            *child_exit.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
            child_exit.1.notify_all();
            child_stop.store(true, Ordering::Release);
            child_job.terminate();
            drop(child_master.lock().unwrap_or_else(PoisonError::into_inner).take());
            let _ = read_thread.join();
            let _ = output.send(StreamBody::Json(serde_json::json!({"exit": status}).to_string()));
        });
        Ok(Self {
            window,
            root,
            name,
            program: shell,
            pid,
            job,
            master,
            input,
            killer,
            stop,
            unread,
            exit,
        })
    }

    pub(crate) fn window(&self) -> &str {
        &self.window
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The shell's program, which decides how a typed command is quoted.
    pub fn program(&self) -> &Path {
        &self.program
    }
    pub fn write(&self, bytes: Vec<u8>) -> Result<(), String> {
        self.input.send(bytes).map_err(|_| "This terminal has closed.".into())
    }
    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        self.master
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .ok_or_else(|| "This terminal has closed.".to_string())?
            .resize(size(cols, rows))
            .map_err(|error| error.to_string())
    }
    pub fn acknowledge(&self, bytes: usize) {
        let _ = self.unread.try_update(Ordering::AcqRel, Ordering::Acquire, |count| {
            Some(count.saturating_sub(bytes))
        });
    }
    pub fn running_command(&self) -> Option<String> {
        if *self.exit.0.lock().unwrap_or_else(PoisonError::into_inner) {
            return None;
        }
        self.pid.and_then(crate::platform_windows::child_process_name)
    }
    pub(crate) fn hang_up(self) -> Hangup {
        self.stop.store(true, Ordering::Release);
        let hangup = Hangup { killer: self.killer, exit: self.exit, job: self.job };
        hangup.kill();
        hangup
    }
    pub(crate) fn end(self, grace: Duration) {
        let hangup = self.hang_up();
        std::thread::spawn(move || hangup.finish(grace));
    }
}

impl Hangup {
    fn kill(&self) {
        self.job.terminate();
        if !*self.exit.0.lock().unwrap_or_else(PoisonError::into_inner) {
            let _ = self.killer.lock().unwrap_or_else(PoisonError::into_inner).kill();
        }
    }
    pub(crate) fn finish(self, grace: Duration) {
        let exited = self.exit.0.lock().unwrap_or_else(PoisonError::into_inner);
        let (exited, _) = self
            .exit
            .1
            .wait_timeout_while(exited, grace, |exited| !*exited)
            .unwrap_or_else(PoisonError::into_inner);
        let done = *exited;
        drop(exited);
        if !done {
            self.kill();
        }
    }
}
