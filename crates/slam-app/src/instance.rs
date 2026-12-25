//! One game instance per data folder (ADR-0204).
//!
//! The first instance listens on a local channel named after its data folder: a Unix socket on
//! Linux, a named pipe on Windows. A second one started with files hands the paths over and
//! exits. The protocol is one UTF-8 path per line, then the client closes its end; the server
//! bounds everything it reads and treats the paths as untrusted (they still go through
//! [`crate::import::classify`] and the import checks).
//!
//! Shutdown: dropping the [`Listener`] never waits for the thread. It raises a flag, connects to
//! its own channel once so the blocking accept returns, and detaches; a client stuck mid-message
//! is cut off by the read timeout (Linux) or lives on its own short-lived thread (Windows), so
//! neither can hold the game's exit.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
#[cfg(unix)]
use std::time::Duration;

use crate::import::classify;

/// Most paths one message may carry.
pub const MAX_PATHS: usize = 64;
/// Most bytes one message may carry.
pub const MAX_BYTES: usize = 64 * 1024;
/// How long the server waits for a client to finish its message.
#[cfg(unix)]
const READ_TIMEOUT: Duration = Duration::from_secs(2);

/// FNV-1a, 64 bit: fixed by definition, unlike the standard library's randomised hasher, so
/// two processes agree on the name.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The channel name for a data folder: `slam-` and 16 hex digits of the hash of its
/// canonical path (the path as given when it cannot be canonicalised).
pub fn channel_name(data_dir: &Path) -> String {
    let canonical = std::fs::canonicalize(data_dir).unwrap_or_else(|_| data_dir.to_path_buf());
    format!(
        "slam-{:016x}",
        fnv1a(canonical.to_string_lossy().as_bytes())
    )
}

/// The message for `paths`: one per line. Paths that are not UTF-8 or contain a line break
/// cannot be told apart on the other side and are left out.
pub fn encode_paths(paths: &[PathBuf]) -> Vec<u8> {
    let mut out = Vec::new();
    for path in paths {
        if let Some(text) = path.to_str()
            && !text.contains(['\n', '\r'])
        {
            out.extend_from_slice(text.as_bytes());
            out.push(b'\n');
        }
    }
    out
}

/// The import paths of a message. At most [`MAX_PATHS`] and [`MAX_BYTES`]: a longer message is
/// cut at its last whole line within the limit. Empty and non-UTF-8 lines and paths with an
/// extension that is not imported are skipped.
pub fn decode_paths(bytes: &[u8]) -> Vec<PathBuf> {
    let bytes = if bytes.len() > MAX_BYTES {
        let head = &bytes[..MAX_BYTES];
        match head.iter().rposition(|&b| b == b'\n') {
            Some(end) => &head[..end + 1],
            None => &[],
        }
    } else {
        bytes
    };
    let mut paths = Vec::new();
    for line in bytes.split(|&b| b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Ok(text) = std::str::from_utf8(line) else {
            continue;
        };
        let path = Path::new(text);
        if text.is_empty() || classify(path).is_none() {
            continue;
        }
        paths.push(path.to_path_buf());
        if paths.len() == MAX_PATHS {
            break;
        }
    }
    paths
}

/// The folder of the socket file on Linux: `$XDG_RUNTIME_DIR`, else the temporary folder.
/// Unused on Windows, where the channel is a named pipe.
pub fn runtime_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(std::env::temp_dir)
}

/// Hands `paths` to the instance running on `data_dir`. `true` when it took them; `false`
/// when none is running (or it did not answer) and this process should carry on itself.
pub fn try_forward(data_dir: &Path, paths: &[PathBuf]) -> bool {
    try_forward_in(&runtime_dir(), data_dir, paths)
}

/// [`try_forward`] with the socket folder given.
pub fn try_forward_in(runtime_dir: &Path, data_dir: &Path, paths: &[PathBuf]) -> bool {
    // The other process has another working directory.
    let absolute: Vec<PathBuf> = paths
        .iter()
        .filter_map(|p| std::path::absolute(p).ok())
        .collect();
    let message = encode_paths(&absolute);
    if message.is_empty() {
        return false;
    }
    platform::send(runtime_dir, &channel_name(data_dir), &message).is_ok()
}

/// What a launch with `paths` to open does first: hands them to the instance running on
/// `data_dir` and gives `None`, or, when none took them, opens the log with `open_log` and
/// gives what it made. The log only opens after: opening it moves the logs one run older,
/// and a few files opened at once would push the running game's own log out.
pub fn forward_or_open_log<T>(
    runtime_dir: &Path,
    data_dir: Option<&Path>,
    paths: &[PathBuf],
    open_log: impl FnOnce() -> T,
) -> Option<T> {
    if !paths.is_empty()
        && let Some(data_dir) = data_dir
        && try_forward_in(runtime_dir, data_dir, paths)
    {
        return None;
    }
    Some(open_log())
}

/// Whether an instance is running on `data_dir`: it is sent nothing.
pub fn is_running(data_dir: &Path) -> bool {
    platform::send(&runtime_dir(), &channel_name(data_dir), &[]).is_ok()
}

/// The running listener; dropping it closes the channel (see the module notes).
pub struct Listener {
    /// Closes the channel when dropped.
    _handle: platform::Handle,
}

impl Listener {
    /// Starts listening on `data_dir`'s channel. Each received path goes to `sender`, then
    /// `wake` is called once per message. `None` when the channel cannot be opened (another
    /// live instance owns it, or the system refuses); the game runs on without it.
    pub fn start(
        data_dir: &Path,
        sender: Sender<PathBuf>,
        wake: impl Fn() + Send + 'static,
    ) -> Option<Listener> {
        Self::start_in(&runtime_dir(), data_dir, sender, wake)
    }

    /// [`Listener::start`] with the socket folder given.
    pub fn start_in(
        runtime_dir: &Path,
        data_dir: &Path,
        sender: Sender<PathBuf>,
        wake: impl Fn() + Send + 'static,
    ) -> Option<Listener> {
        let name = channel_name(data_dir);
        match platform::listen(runtime_dir, &name, sender, Box::new(wake)) {
            Ok(handle) => Some(Listener { _handle: handle }),
            Err(e) => {
                tracing::warn!("instance: cannot listen on {name}: {e}");
                None
            }
        }
    }
}

/// Delivers a message's paths and wakes the owner of the receiver once.
fn deliver(bytes: &[u8], sender: &Sender<PathBuf>, wake: &dyn Fn()) {
    let mut any = false;
    for path in decode_paths(bytes) {
        any |= sender.send(path).is_ok();
    }
    if any {
        wake();
    }
}

#[cfg(unix)]
mod platform {
    use std::io::{self, Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;

    use super::{MAX_BYTES, READ_TIMEOUT, deliver};

    pub struct Handle {
        path: PathBuf,
        stop: Arc<AtomicBool>,
    }

    fn socket_path(dir: &Path, name: &str) -> PathBuf {
        dir.join(format!("{name}.sock"))
    }

    pub fn send(dir: &Path, name: &str, message: &[u8]) -> io::Result<()> {
        let mut stream = UnixStream::connect(socket_path(dir, name))?;
        stream.set_write_timeout(Some(READ_TIMEOUT))?;
        stream.write_all(message)?;
        stream.shutdown(std::net::Shutdown::Write)
    }

    /// Binds the socket; a file left by a dead instance (nobody accepts) is replaced.
    fn bind(path: &Path) -> io::Result<UnixListener> {
        match UnixListener::bind(path) {
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => match UnixStream::connect(path) {
                // Somebody is listening: not ours to take.
                Ok(_) => Err(e),
                Err(c)
                    if matches!(
                        c.kind(),
                        io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                    ) =>
                {
                    std::fs::remove_file(path)?;
                    UnixListener::bind(path)
                }
                Err(c) => Err(c),
            },
            other => other,
        }
    }

    pub fn listen(
        dir: &Path,
        name: &str,
        sender: Sender<PathBuf>,
        wake: Box<dyn Fn() + Send>,
    ) -> io::Result<Handle> {
        let path = socket_path(dir, name);
        let listener = bind(&path)?;
        let handle = Handle {
            path,
            stop: Arc::new(AtomicBool::new(false)),
        };
        // From here on the file is ours: a failure below removes it through the handle.
        std::fs::set_permissions(&handle.path, std::fs::Permissions::from_mode(0o600))?;
        let stop = Arc::clone(&handle.stop);
        std::thread::Builder::new()
            .name("slam-instance".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    if let Some(message) = read_message(stream) {
                        deliver(&message, &sender, &*wake);
                    }
                }
            })?;
        Ok(handle)
    }

    /// The client's whole message, `None` when it stalls or fails. Reads one byte past the
    /// limit so that an over-long message is seen as such.
    fn read_message(stream: UnixStream) -> Option<Vec<u8>> {
        stream.set_read_timeout(Some(READ_TIMEOUT)).ok()?;
        let mut bytes = Vec::new();
        stream
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(bytes)
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            // Unblocks the accept; the thread then ends on its own.
            let _ = UnixStream::connect(&self.path);
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::fs::OpenOptions;
    use std::io::{self, Read, Write};
    use std::os::windows::io::{FromRawHandle, OwnedHandle, RawHandle};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;

    use windows_sys::Win32::Foundation::{
        ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND,
    };
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        WaitNamedPipeW,
    };

    use super::{MAX_BYTES, deliver};

    pub struct Handle {
        pipe: String,
        stop: Arc<AtomicBool>,
    }

    fn pipe_name(name: &str) -> String {
        format!(r"\\.\pipe\{name}")
    }

    /// How long a client waits for a free pipe instance: between handing one client over
    /// and creating the next instance the listener has none, and Explorer starts one process
    /// per selected file at once.
    const BUSY_WAIT_MS: u32 = 1000;

    pub fn send(_dir: &Path, name: &str, message: &[u8]) -> io::Result<()> {
        let name = pipe_name(name);
        let mut attempts = 3;
        let mut pipe = loop {
            match OpenOptions::new().write(true).open(&name) {
                Ok(pipe) => break pipe,
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && attempts > 1 => {
                    attempts -= 1;
                    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
                    // SAFETY: `wide` is NUL-terminated and outlives the call. A failed wait
                    // (timeout, pipe gone) is seen by the next open.
                    unsafe { WaitNamedPipeW(wide.as_ptr(), BUSY_WAIT_MS) };
                }
                Err(e) => return Err(e),
            }
        };
        // Dropping the file closes the pipe, which is the client's end of the message.
        pipe.write_all(message)
    }

    /// One pipe instance, waiting for a client.
    fn create(pipe: &str, first: bool) -> io::Result<OwnedHandle> {
        let wide: Vec<u16> = pipe.encode_utf16().chain(Some(0)).collect();
        let open_mode = PIPE_ACCESS_INBOUND
            | if first {
                FILE_FLAG_FIRST_PIPE_INSTANCE
            } else {
                0
            };
        // Default security: the current user, the system and administrators.
        // SAFETY: `wide` is NUL-terminated and outlives the call; no security attributes.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                open_mode,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                0,
                MAX_BYTES as u32,
                0,
                std::ptr::null(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a valid handle we own.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle as RawHandle) })
    }

    /// Waits for a client on `pipe`; `true` once one is connected. On `false` the instance
    /// is disconnected and ready to wait again.
    fn connect(pipe: &OwnedHandle) -> bool {
        use std::os::windows::io::AsRawHandle;
        // SAFETY: a valid pipe handle, no overlapped I/O.
        let ok = unsafe { ConnectNamedPipe(pipe.as_raw_handle() as _, std::ptr::null_mut()) };
        if ok != 0 {
            return true;
        }
        // SAFETY: reads the calling thread's last-error value; no preconditions.
        match unsafe { GetLastError() } {
            // A client that connected between creation and this call is not an error, nor
            // is one that has already written and closed: its bytes are still buffered and
            // the read ends at the broken pipe.
            ERROR_PIPE_CONNECTED | ERROR_NO_DATA => true,
            _ => {
                // Otherwise the instance may stay in a state where every later connect fails
                // at once: reset it, and do not spin.
                // SAFETY: a valid pipe handle.
                unsafe { DisconnectNamedPipe(pipe.as_raw_handle() as _) };
                std::thread::sleep(std::time::Duration::from_millis(50));
                false
            }
        }
    }

    pub fn listen(
        _dir: &Path,
        name: &str,
        sender: Sender<PathBuf>,
        wake: Box<dyn Fn() + Send>,
    ) -> io::Result<Handle> {
        let pipe = pipe_name(name);
        // The first instance fails when another process already owns the name.
        let mut next = Some(create(&pipe, true)?);
        let stop = Arc::new(AtomicBool::new(false));
        let handle = Handle {
            pipe: pipe.clone(),
            stop: Arc::clone(&stop),
        };
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::from(wake_sync(wake));
        std::thread::Builder::new()
            .name("slam-instance".into())
            .spawn(move || {
                loop {
                    let Some(current) = next.take() else { break };
                    if !connect(&current) {
                        if stop.load(Ordering::Acquire) {
                            break;
                        }
                        next = Some(current);
                        continue;
                    }
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    next = match create(&pipe, false) {
                        Ok(pipe) => Some(pipe),
                        Err(e) => {
                            tracing::warn!("instance: cannot reopen the pipe: {e}");
                            break;
                        }
                    };
                    // A client that never closes its end ties up this thread only.
                    let (sender, wake) = (sender.clone(), Arc::clone(&wake));
                    let _ = std::thread::Builder::new()
                        .name("slam-instance-client".into())
                        .spawn(move || {
                            let mut file = std::fs::File::from(current);
                            let mut bytes = Vec::new();
                            let read = (&mut file)
                                .take(MAX_BYTES as u64 + 1)
                                .read_to_end(&mut bytes);
                            use std::os::windows::io::AsRawHandle;
                            // SAFETY: the pipe handle is open for as long as `file` is.
                            unsafe { DisconnectNamedPipe(file.as_raw_handle() as _) };
                            if read.is_ok() {
                                deliver(&bytes, &sender, &*wake);
                            }
                        });
                }
            })?;
        Ok(handle)
    }

    /// `Box<dyn Fn + Send>` to the shareable form the client threads need: calls are
    /// serialised through a mutex, as `wake` is only required to be `Send`.
    fn wake_sync(wake: Box<dyn Fn() + Send>) -> Box<dyn Fn() + Send + Sync> {
        let wake = std::sync::Mutex::new(wake);
        Box::new(move || {
            if let Ok(wake) = wake.lock() {
                wake();
            }
        })
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            // Unblocks the pending connect; the thread then ends on its own.
            let _ = OpenOptions::new().write(true).open(&self.pipe);
        }
    }
}

#[cfg(test)]
mod tests;
