//! Unix-socket plumbing between the `banner` client and its daemon.
//!
//! The socket lives in a `0700` directory, so only this user can post to the screen.

use crate::msg::Request;
use std::fs::{self, DirBuilder, File};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// `$XDG_RUNTIME_DIR/banner`, else `~/.local/state/banner`; created `0700`.
pub fn state_dir() -> io::Result<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")));
    let dir = base
        .ok_or_else(|| io::Error::other("neither XDG_RUNTIME_DIR nor HOME is set"))?
        .join("banner");
    DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
    Ok(dir)
}

fn socket_path() -> io::Result<PathBuf> {
    Ok(state_dir()?.join("banner.sock"))
}

/// Sends one request, starting the daemon first if nothing is listening.
pub fn send(req: &Request) -> io::Result<()> {
    let path = socket_path()?;
    let mut stream = match UnixStream::connect(&path) {
        Ok(s) => s,
        Err(_) => {
            if matches!(req, Request::Quit) {
                return Ok(()); // nothing running: already quit
            }
            spawn_daemon()?;
            connect_with_retry(&path, Duration::from_secs(10))?
        }
    };
    let mut line = serde_json::to_string(req).map_err(io::Error::other)?;
    line.push('\n');
    stream.write_all(line.as_bytes())
}

fn connect_with_retry(path: &PathBuf, limit: Duration) -> io::Result<UnixStream> {
    let start = Instant::now();
    loop {
        match UnixStream::connect(path) {
            Ok(s) => return Ok(s),
            Err(e) if start.elapsed() > limit => {
                let log = state_dir()?.join("daemon.log");
                let hint = format!(
                    "banner daemon did not start listening on {} within {limit:?} ({e}); see {}",
                    path.display(),
                    log.display()
                );
                return Err(io::Error::new(e.kind(), hint));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

/// Detached: own process group (no SIGHUP when the calling terminal closes), stderr to a log.
fn spawn_daemon() -> io::Result<()> {
    let log = File::options()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(state_dir()?.join("daemon.log"))?;
    Command::new(std::env::current_exe()?)
        .arg("daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log)
        .process_group(0)
        .spawn()
        .map(drop)
}

/// Binds the daemon's socket. `Ok(None)` when another daemon already answers on it.
pub fn listen() -> io::Result<Option<UnixListener>> {
    let path = socket_path()?;
    if UnixStream::connect(&path).is_ok() {
        return Ok(None);
    }
    // Nobody answered, so any file here is a dead daemon's leftover.
    match fs::remove_file(&path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    UnixListener::bind(&path).map(Some)
}

/// Feeds every well-formed request line to `on_request`; malformed lines are logged and skipped.
pub fn serve(listener: UnixListener, mut on_request: impl FnMut(Request)) {
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(s) => s,
            Err(e) => {
                eprintln!("banner: accept failed: {e}");
                continue;
            }
        };
        // A stuck client must not wedge the queue for everyone else.
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { break };
            match serde_json::from_str::<Request>(&line) {
                Ok(req) => on_request(req),
                Err(e) => eprintln!("banner: ignored malformed request ({e}): {line:.120}"),
            }
        }
    }
}
