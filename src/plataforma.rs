//! Cross-platform OS abstraction layer (Linux, macOS, Windows).
//!
//! All POSIX-only syscalls (`libc`, `flock`, `setsid`, `killpg`, `waitpid`,
//! `UnixStream`, `UnixDatagram`, signals, `exec` hot-reload, XDG/systemd/Hyprland)
//! are isolated behind `#[cfg(unix)]` / `#[cfg(target_os = "linux")]` with clean,
//! compilable `#[cfg(windows)]` equivalents.

use std::ffi::OsStr;
use std::fs::{File, Metadata, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------- directories

pub fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

pub fn home() -> PathBuf {
    #[cfg(unix)]
    {
        env_path("HOME").unwrap_or_else(|| PathBuf::from("/"))
    }
    #[cfg(windows)]
    {
        if let Some(profile) = env_path("USERPROFILE") {
            return profile;
        }
        if let (Some(drive), Some(path)) = (env_path("HOMEDRIVE"), env_path("HOMEPATH")) {
            return PathBuf::from(format!("{}{}", drive.display(), path.display()));
        }
        env_path("HOME").unwrap_or_else(|| PathBuf::from("C:\\"))
    }
}

pub fn state_dir() -> PathBuf {
    if let Some(dir) = env_path("FOCO_STATE_DIR") {
        return dir;
    }
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Application Support/foco")
    }
    #[cfg(windows)]
    {
        env_path("APPDATA")
            .unwrap_or_else(|| home().join("AppData").join("Roaming"))
            .join("foco")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env_path("XDG_STATE_HOME")
            .unwrap_or_else(|| home().join(".local/state"))
            .join("foco")
    }
}

pub fn config_dir() -> PathBuf {
    if let Some(dir) = env_path("FOCO_CONFIG_DIR") {
        return dir;
    }
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Application Support/foco")
    }
    #[cfg(windows)]
    {
        env_path("APPDATA")
            .unwrap_or_else(|| home().join("AppData").join("Roaming"))
            .join("foco")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env_path("XDG_CONFIG_HOME")
            .unwrap_or_else(|| home().join(".config"))
            .join("foco")
    }
}

pub fn cache_dir() -> PathBuf {
    if let Some(dir) = env_path("FOCO_CACHE_DIR") {
        return dir;
    }
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Caches/foco")
    }
    #[cfg(windows)]
    {
        env_path("LOCALAPPDATA")
            .unwrap_or_else(|| home().join("AppData").join("Local"))
            .join("foco")
            .join("cache")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env_path("XDG_CACHE_HOME")
            .unwrap_or_else(|| home().join(".cache"))
            .join("foco")
    }
}

pub fn share_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        home().join("Library/Application Support/foco")
    }
    #[cfg(windows)]
    {
        env_path("LOCALAPPDATA")
            .unwrap_or_else(|| home().join("AppData").join("Local"))
            .join("foco")
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        env_path("XDG_DATA_HOME")
            .unwrap_or_else(|| home().join(".local/share"))
            .join("foco")
    }
}

pub fn runtime_dir() -> Option<PathBuf> {
    #[cfg(test)]
    {
        let dir = std::env::temp_dir().join(format!("foco-teste-runtime-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        Some(dir)
    }
    #[cfg(all(not(test), unix))]
    {
        env_path("XDG_RUNTIME_DIR")
    }
    #[cfg(all(not(test), windows))]
    {
        None
    }
}

// ---------------------------------------------------------------- executables & metadata

pub fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        std::fs::metadata(path)
            .map(|m| m.is_file())
            .unwrap_or(false)
    }
}

pub fn which(name: &str) -> Option<PathBuf> {
    if name.contains('/') || name.contains('\\') {
        let path = PathBuf::from(name);
        return is_executable(&path).then_some(path);
    }
    let paths = std::env::var_os("PATH")?;
    #[cfg(unix)]
    {
        std::env::split_paths(&paths)
            .map(|dir| dir.join(name))
            .find(|c| is_executable(c))
    }
    #[cfg(windows)]
    {
        let exts: Vec<String> = std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_string())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_lowercase())
            .collect();
        for dir in std::env::split_paths(&paths) {
            let direct = dir.join(name);
            if is_executable(&direct) {
                return Some(direct);
            }
            for ext in &exts {
                let candidate = dir.join(format!("{name}{ext}"));
                if is_executable(&candidate) {
                    return Some(candidate);
                }
            }
        }
        None
    }
}

pub fn file_stamp(meta: &Metadata) -> (i64, i64, u64) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        (meta.mtime(), meta.mtime_nsec(), meta.ino())
    }
    #[cfg(windows)]
    {
        let dur = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .unwrap_or_default();
        (dur.as_secs() as i64, dur.subsec_nanos() as i64, meta.len())
    }
}

pub fn mtime_secs(meta: &Metadata) -> f64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        meta.mtime() as f64 + meta.mtime_nsec() as f64 / 1e9
    }
    #[cfg(windows)]
    {
        meta.modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0)
    }
}

pub fn open_private(path: &Path, create: bool) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(create);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

pub fn create_new_private(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

pub fn set_executable_mode(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
    }
    #[cfg(windows)]
    {
        let _ = path;
        Ok(())
    }
}

pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = File::open("/dev/urandom") {
            if f.read_exact(&mut out).is_ok() {
                return out;
            }
        }
    }
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let mut state = nanos
        ^ ((std::process::id() as u64) << 32)
        ^ COUNTER.fetch_add(0x9e37_79b9_7f4a_7c15, Ordering::Relaxed);
    for b in &mut out {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        *b = (state >> 56) as u8;
    }
    out
}

// ---------------------------------------------------------------- file locks

/// Cross-platform advisory file lock. Held until dropped.
pub struct FileLock {
    #[cfg(unix)]
    pub file: File,
    #[cfg(windows)]
    path: PathBuf,
    #[cfg(windows)]
    _file: Option<File>,
}

impl FileLock {
    #[cfg(unix)]
    pub fn fd(&self) -> i32 {
        use std::os::fd::AsRawFd;
        self.file.as_raw_fd()
    }

    #[cfg(windows)]
    pub fn fd(&self) -> i32 {
        -1
    }

    #[cfg(unix)]
    pub unsafe fn from_raw_fd(fd: i32) -> Self {
        use std::os::fd::FromRawFd;
        FileLock {
            file: File::from_raw_fd(fd),
        }
    }
}

#[cfg(windows)]
impl Drop for FileLock {
    fn drop(&mut self) {
        // Close the open file handle before removing the lock file on Windows.
        self._file.take();
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(windows)]
fn processo_vivo(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    if pid == std::process::id() {
        return true;
    }
    let filtro = format!("PID eq {pid}");
    let Ok(out) = Command::new("tasklist")
        .args(["/FI", &filtro, "/NH", "/FO", "CSV"])
        .stdin(Stdio::null())
        .output()
    else {
        return true;
    };
    if !out.status.success() {
        return true;
    }
    let texto = String::from_utf8_lossy(&out.stdout);
    texto.contains(&format!(",\"{pid}\","))
}

#[cfg(windows)]
fn limpar_lock_orfao(path: &Path) -> bool {
    let Ok(conteudo) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(pid) = conteudo.trim().parse::<u32>() else {
        return false;
    };
    if !processo_vivo(pid) {
        return std::fs::remove_file(path).is_ok();
    }
    false
}

#[cfg(unix)]
pub fn flock_file(file: &File, blocking: bool) -> bool {
    use std::os::fd::AsRawFd;
    let mode = libc::LOCK_EX | if blocking { 0 } else { libc::LOCK_NB };
    loop {
        if unsafe { libc::flock(file.as_raw_fd(), mode) } == 0 {
            return true;
        }
        if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return false;
        }
    }
}

pub fn lock_blocking(path: &Path) -> io::Result<FileLock> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        let file = open_private(path, true)?;
        if !flock_file(&file, true) {
            return Err(io::Error::last_os_error());
        }
        Ok(FileLock { file })
    }
    #[cfg(windows)]
    {
        use std::io::Write;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match OpenOptions::new().write(true).create_new(true).open(path) {
                Ok(mut f) => {
                    let _ = write!(f, "{}", std::process::id());
                    let _ = f.flush();
                    return Ok(FileLock {
                        path: path.to_path_buf(),
                        _file: Some(f),
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    if limpar_lock_orfao(path) {
                        continue;
                    }
                    if Instant::now() >= deadline {
                        let _ = std::fs::remove_file(path);
                        continue;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e),
            }
        }
    }
}

pub fn try_lock(path: &Path) -> Option<FileLock> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    #[cfg(unix)]
    {
        let file = open_private(path, true).ok()?;
        flock_file(&file, false).then_some(FileLock { file })
    }
    #[cfg(windows)]
    {
        use std::io::Write;
        let mut f = match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if !limpar_lock_orfao(path) {
                    return None;
                }
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .ok()?
            }
            Err(_) => return None,
        };
        let _ = write!(f, "{}", std::process::id());
        let _ = f.flush();
        Some(FileLock {
            path: path.to_path_buf(),
            _file: Some(f),
        })
    }
}

/// Returns true if another process holds the lock at `path` (does not create it).
pub fn is_locked(path: &Path) -> bool {
    #[cfg(unix)]
    {
        match open_private(path, false) {
            Ok(file) => !flock_file(&file, false),
            Err(_) => false,
        }
    }
    #[cfg(windows)]
    {
        if !path.exists() {
            return false;
        }
        !limpar_lock_orfao(path)
    }
}

#[cfg(unix)]
pub fn close_raw_fd(fd: i32) {
    if fd >= 0 {
        unsafe {
            libc::close(fd);
        }
    }
}

#[cfg(windows)]
pub fn close_raw_fd(_fd: i32) {}

#[cfg(unix)]
pub fn clear_cloexec(fds: &[i32]) {
    for fd in fds.iter().filter(|fd| **fd >= 0) {
        unsafe {
            let flags = libc::fcntl(*fd, libc::F_GETFD);
            if flags >= 0 {
                libc::fcntl(*fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC);
            }
        }
    }
}

#[cfg(windows)]
pub fn clear_cloexec(_fds: &[i32]) {}

// ---------------------------------------------------------------- process management

pub fn spawn_detached<S: AsRef<OsStr>>(args: &[S], new_session: bool) -> bool {
    let mut cmd = Command::new(&args[0]);
    cmd.args(&args[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if new_session {
            unsafe {
                cmd.pre_exec(|| {
                    libc::setsid();
                    Ok(())
                });
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if new_session {
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
        }
    }
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            true
        }
        Err(_) => false,
    }
}

/// Prepares a child command in its own process group/session, optionally inheriting raw FDs on Unix.
pub fn configure_isolated_child(cmd: &mut Command, inherit_fds: Vec<i32>) {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(move || {
                libc::setsid();
                for fd in &inherit_fds {
                    libc::fcntl(*fd, libc::F_SETFD, 0);
                }
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = inherit_fds;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
}

/// Cross-platform child handle supporting both spawned processes and adopted PIDs (Unix hot-reload).
#[derive(Debug)]
pub struct ChildProcess {
    pub pid: i32,
    code: Option<i32>,
    #[cfg(windows)]
    child: Option<Child>,
}

impl ChildProcess {
    pub fn adopt(pid: i32) -> Self {
        ChildProcess {
            pid,
            code: None,
            #[cfg(windows)]
            child: None,
        }
    }

    pub fn from_child(child: Child) -> Self {
        let pid = child.id() as i32;
        #[cfg(unix)]
        {
            let _ = child;
            ChildProcess { pid, code: None }
        }
        #[cfg(windows)]
        {
            ChildProcess {
                pid,
                code: None,
                child: Some(child),
            }
        }
    }

    /// Returns exit code if terminated; non-blocking.
    pub fn poll(&mut self) -> Option<i32> {
        if self.code.is_some() {
            return self.code;
        }
        #[cfg(unix)]
        {
            let mut status = 0;
            let res = unsafe { libc::waitpid(self.pid, &mut status, libc::WNOHANG) };
            if res == self.pid {
                self.code = Some(if libc::WIFEXITED(status) {
                    libc::WEXITSTATUS(status)
                } else {
                    -libc::WTERMSIG(status)
                });
            } else if res < 0 {
                self.code = Some(-1);
            }
        }
        #[cfg(windows)]
        {
            if let Some(child) = self.child.as_mut() {
                match child.try_wait() {
                    Ok(Some(st)) => self.code = Some(st.code().unwrap_or(0)),
                    Ok(None) => {}
                    Err(_) => self.code = Some(-1),
                }
            } else {
                self.code = Some(-1);
            }
        }
        self.code
    }

    pub fn wait_timeout(&mut self, timeout_secs: f64) -> Option<i32> {
        let deadline = Instant::now() + Duration::from_secs_f64(timeout_secs.max(0.0));
        while self.poll().is_none() {
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        self.code
    }

    pub fn terminate(&mut self) {
        #[cfg(unix)]
        {
            kill_group(self.pid, false);
            if self.wait_timeout(0.4).is_none() {
                kill_group(self.pid, true);
                self.wait_timeout(0.4);
            }
        }
        #[cfg(windows)]
        {
            if let Some(child) = self.child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
            self.code = Some(-1);
        }
    }
}

pub fn kill_group(pid: i32, force: bool) {
    #[cfg(unix)]
    {
        if pid > 1 {
            let sig = if force { libc::SIGKILL } else { libc::SIGTERM };
            unsafe {
                libc::killpg(pid, sig);
            }
        }
    }
    #[cfg(windows)]
    {
        let _ = (pid, force);
    }
}

pub fn terminate_child(child: &mut Child) {
    #[cfg(unix)]
    {
        kill_group(child.id() as i32, false);
        let deadline = Instant::now() + Duration::from_millis(400);
        while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    #[cfg(windows)]
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

// ---------------------------------------------------------------- terminal signals & PTY

static SIGNAL_NUM: AtomicI32 = AtomicI32::new(0);

#[cfg(unix)]
extern "C" fn record_signal(num: libc::c_int) {
    SIGNAL_NUM.store(num, Ordering::SeqCst);
}

pub fn install_signal_handlers() {
    #[cfg(unix)]
    unsafe {
        libc::signal(
            libc::SIGHUP,
            record_signal as *const () as libc::sighandler_t,
        );
        libc::signal(
            libc::SIGTERM,
            record_signal as *const () as libc::sighandler_t,
        );
    }
}

pub fn received_signal() -> i32 {
    SIGNAL_NUM.load(Ordering::SeqCst)
}

pub fn stdin_hangup() -> bool {
    #[cfg(unix)]
    {
        let mut pfd = libc::pollfd {
            fd: libc::STDIN_FILENO,
            events: 0,
            revents: 0,
        };
        unsafe {
            libc::poll(&mut pfd, 1, 0);
        }
        pfd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
    }
    #[cfg(windows)]
    {
        false
    }
}

// ---------------------------------------------------------------- hot-reload exec (Unix)

pub fn exec_replace(env_key: &str, handoff_path: &Path, fds: &[i32], binary: &Path) -> io::Error {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        clear_cloexec(fds);
        Command::new(binary).env(env_key, handoff_path).exec()
    }
    #[cfg(windows)]
    {
        let _ = (env_key, handoff_path, fds, binary);
        io::Error::new(
            io::ErrorKind::Unsupported,
            "hot-reload exec is only supported on Unix",
        )
    }
}

// ---------------------------------------------------------------- mpv IPC (Unix socket / Windows Named Pipe)

/// Non-blocking JSON-line IPC channel to `mpv`.
pub struct MpvIpc {
    #[cfg(unix)]
    stream: std::os::unix::net::UnixStream,
    #[cfg(windows)]
    pipe_path: String,
    #[cfg(windows)]
    pipe: Option<File>,
    #[cfg(windows)]
    rx: Option<std::sync::mpsc::Receiver<io::Result<Vec<u8>>>>,
    #[cfg(windows)]
    pending: Vec<u8>,
}

#[cfg(windows)]
impl Drop for MpvIpc {
    fn drop(&mut self) {
        self.disconnect();
    }
}

/// Preparation handle used before spawning `mpv`.
pub struct MpvIpcSetup {
    pub ipc: MpvIpc,
    pub mpv_arg: String,
    pub inherit_fds: Vec<i32>,
    #[cfg(unix)]
    _child_end: std::os::unix::net::UnixStream,
}

impl MpvIpc {
    pub fn prepare(generation: u64) -> io::Result<MpvIpcSetup> {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let _ = generation;
            let (ours, theirs) = std::os::unix::net::UnixStream::pair()?;
            let _ = ours.set_nonblocking(true);
            let child_fd = theirs.as_raw_fd();
            Ok(MpvIpcSetup {
                ipc: MpvIpc { stream: ours },
                mpv_arg: format!("--input-ipc-client=fd://{child_fd}"),
                inherit_fds: vec![child_fd],
                _child_end: theirs,
            })
        }
        #[cfg(windows)]
        {
            let pipe_path = format!(r"\\.\pipe\foco-mpv-{}-{generation}", std::process::id());
            Ok(MpvIpcSetup {
                mpv_arg: format!("--input-ipc-server={pipe_path}"),
                ipc: MpvIpc {
                    pipe_path,
                    pipe: None,
                    rx: None,
                    pending: Vec::new(),
                },
                inherit_fds: Vec::new(),
            })
        }
    }

    #[cfg(windows)]
    fn disconnect(&mut self) {
        self.pipe.take();
        self.rx.take();
        self.pending.clear();
    }

    #[cfg(windows)]
    fn ensure_connected(&mut self) -> bool {
        if self.pipe.is_some() && self.rx.is_some() {
            return true;
        }
        let Ok(file) = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.pipe_path)
        else {
            return false;
        };
        let Ok(mut reader) = file.try_clone() else {
            return false;
        };
        let (tx, rx) = std::sync::mpsc::channel::<io::Result<Vec<u8>>>();
        let spawned = std::thread::Builder::new()
            .name("foco-mpv-ipc-rx".into())
            .spawn(move || {
                use std::io::Read;
                let mut tmp = [0u8; 8192];
                loop {
                    match reader.read(&mut tmp) {
                        Ok(0) => {
                            let _ = tx.send(Ok(Vec::new()));
                            break;
                        }
                        Ok(n) => {
                            if tx.send(Ok(tmp[..n].to_vec())).is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            let _ = tx.send(Err(err));
                            break;
                        }
                    }
                }
            });
        if spawned.is_err() {
            return false;
        }
        self.pipe = Some(file);
        self.rx = Some(rx);
        true
    }

    #[cfg(unix)]
    pub fn adopt_fd(fd: i32) -> Option<Self> {
        use std::os::fd::FromRawFd;
        if unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0 {
            return None;
        }
        let stream = unsafe { std::os::unix::net::UnixStream::from_raw_fd(fd) };
        let _ = stream.set_nonblocking(true);
        Some(MpvIpc { stream })
    }

    #[cfg(windows)]
    pub fn adopt_fd(_fd: i32) -> Option<Self> {
        None
    }

    #[cfg(unix)]
    pub fn flush_blocking(&mut self, buf: &mut Vec<u8>) -> Option<i32> {
        use std::io::Write;
        use std::os::fd::AsRawFd;
        let _ = self.stream.set_nonblocking(false);
        let _ = self
            .stream
            .set_write_timeout(Some(Duration::from_millis(500)));
        if self.stream.write_all(buf).is_ok() {
            buf.clear();
        }
        let _ = self.stream.set_nonblocking(true);
        Some(self.stream.as_raw_fd())
    }

    #[cfg(windows)]
    pub fn flush_blocking(&mut self, _buf: &mut Vec<u8>) -> Option<i32> {
        None
    }

    pub fn try_write(&mut self, data: &[u8]) -> io::Result<usize> {
        use std::io::Write;
        #[cfg(unix)]
        {
            self.stream.write(data)
        }
        #[cfg(windows)]
        {
            if !self.ensure_connected() {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
            match self.pipe.as_mut() {
                Some(pipe) => match pipe.write_all(data) {
                    Ok(()) => Ok(data.len()),
                    Err(err) => {
                        self.disconnect();
                        Err(err)
                    }
                },
                None => Err(io::Error::from(io::ErrorKind::WouldBlock)),
            }
        }
    }

    pub fn try_read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        #[cfg(unix)]
        {
            use std::io::Read;
            self.stream.read(buf)
        }
        #[cfg(windows)]
        {
            use std::sync::mpsc::TryRecvError;
            if buf.is_empty() {
                return Ok(0);
            }
            if !self.ensure_connected() {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
            if !self.pending.is_empty() {
                let take = self.pending.len().min(buf.len());
                buf[..take].copy_from_slice(&self.pending[..take]);
                self.pending.drain(..take);
                return Ok(take);
            }
            match self.rx.as_ref().map(|rx| rx.try_recv()) {
                Some(Ok(Ok(chunk))) if chunk.is_empty() => {
                    self.disconnect();
                    Ok(0)
                }
                Some(Ok(Ok(chunk))) => {
                    let take = chunk.len().min(buf.len());
                    buf[..take].copy_from_slice(&chunk[..take]);
                    if take < chunk.len() {
                        self.pending.extend_from_slice(&chunk[take..]);
                    }
                    Ok(take)
                }
                Some(Ok(Err(err))) => {
                    self.disconnect();
                    Err(err)
                }
                Some(Err(TryRecvError::Empty)) => Err(io::Error::from(io::ErrorKind::WouldBlock)),
                Some(Err(TryRecvError::Disconnected)) | None => {
                    self.disconnect();
                    Ok(0)
                }
            }
        }
    }
}

// ---------------------------------------------------------------- Media toggle control socket (Unix)

pub struct MediaControl {
    #[cfg(unix)]
    socket: std::os::unix::net::UnixDatagram,
    #[cfg(unix)]
    dir: PathBuf,
}

impl MediaControl {
    pub fn open(tag: u128) -> Option<Self> {
        #[cfg(unix)]
        {
            let runtime = runtime_dir()?;
            let template = runtime.join(format!("foco-media-{tag:020}-XXXXXX"));
            let mut cstr = std::ffi::CString::new(template.to_string_lossy().as_bytes()).ok()?;
            let created = unsafe {
                let ptr = cstr.as_ptr() as *mut libc::c_char;
                !libc::mkdtemp(ptr).is_null()
            };
            if !created {
                return None;
            }
            cstr = std::ffi::CString::new(cstr.to_bytes()).unwrap_or(cstr);
            let dir = PathBuf::from(cstr.to_string_lossy().into_owned());
            match std::os::unix::net::UnixDatagram::bind(dir.join("control")) {
                Ok(socket) => {
                    let _ = socket.set_nonblocking(true);
                    Some(MediaControl { socket, dir })
                }
                Err(_) => {
                    let _ = std::fs::remove_dir_all(&dir);
                    None
                }
            }
        }
        #[cfg(windows)]
        {
            let _ = tag;
            None
        }
    }

    pub fn poll_toggle(&self) -> bool {
        #[cfg(unix)]
        {
            let mut buf = [0u8; 16];
            if let Ok(n) = self.socket.recv(&mut buf) {
                return &buf[..n] == b"toggle";
            }
        }
        false
    }

    pub fn handoff_info(&self) -> (Option<i32>, Option<PathBuf>) {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            (Some(self.socket.as_raw_fd()), Some(self.dir.clone()))
        }
        #[cfg(windows)]
        {
            (None, None)
        }
    }

    pub fn adopt(fd: i32, dir: Option<PathBuf>) -> Option<Self> {
        #[cfg(unix)]
        {
            use std::os::fd::FromRawFd;
            if unsafe { libc::fcntl(fd, libc::F_GETFD) } < 0 {
                return None;
            }
            let socket = unsafe { std::os::unix::net::UnixDatagram::from_raw_fd(fd) };
            let _ = socket.set_nonblocking(true);
            Some(MediaControl {
                socket,
                dir: dir.unwrap_or_default(),
            })
        }
        #[cfg(windows)]
        {
            let _ = (fd, dir);
            None
        }
    }
}

impl Drop for MediaControl {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            if !self.dir.as_os_str().is_empty() {
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }
    }
}

pub fn send_media_toggle() -> bool {
    #[cfg(unix)]
    {
        let Some(runtime) = runtime_dir() else {
            return false;
        };
        let Ok(entries) = std::fs::read_dir(runtime) else {
            return false;
        };
        let mut controls: Vec<PathBuf> = entries
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("foco-media-"))
            .map(|e| e.path().join("control"))
            .collect();
        controls.sort();
        let Ok(sender) = std::os::unix::net::UnixDatagram::unbound() else {
            return false;
        };
        let _ = sender.set_nonblocking(true);
        controls
            .iter()
            .rev()
            .any(|ctrl| sender.send_to(b"toggle", ctrl).is_ok())
    }
    #[cfg(windows)]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directories_resolve_non_empty() {
        assert!(!home().as_os_str().is_empty());
        assert!(!state_dir().as_os_str().is_empty());
        assert!(!config_dir().as_os_str().is_empty());
        assert!(!cache_dir().as_os_str().is_empty());
        assert!(!share_dir().as_os_str().is_empty());
    }

    #[test]
    fn random_bytes_are_generated() {
        let a = random_bytes::<8>();
        let b = random_bytes::<8>();
        assert_ne!(a, b);
    }

    #[test]
    fn file_lock_blocks_second_try_lock_until_drop() {
        let path = std::env::temp_dir().join(format!("foco-plat-lock-{}.lock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let guard = try_lock(&path).expect("first lock");
        assert!(is_locked(&path));
        assert!(try_lock(&path).is_none());
        drop(guard);
        assert!(!is_locked(&path));
        let _ = std::fs::remove_file(&path);
    }
}
