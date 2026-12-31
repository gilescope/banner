//! The short-lived half: parse the command line, post one line to the daemon's Unix
//! socket, starting the daemon first if nothing is listening.
//!
//! The socket sits in a 0700 directory, so only this user can post to the screen.

use crate::state::g;
use crate::sys::{self, SockAddrUn};
use crate::{daemon, gpu};
use banner_core::{CliError, Say, build_line, parse_say};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{NonNull, null};

const SOCKET_NAME: &[u8] = b"banner-asm.sock";
const USAGE: &[u8] = b"Scroll a message across the top of the screen. URLs in it are clickable.

Usage: banner [OPTIONS] <TEXT>...

Arguments:
  <TEXT>...  The message; several words are joined with spaces

Options:
  -l, --level <LEVEL>  Colour and glyph: ok, warn, err, run [default: ok]
  -f, --from <FROM>    Who is speaking, shown in the tag (default: $BANNER_FROM,
                       else the directory name)
  -h, --help           Print help
  -V, --version        Print version

Other forms: `banner quit` stops the daemon; `banner snap OUT.png [OPTIONS] <TEXT>...`
renders the strip at rest to a PNG without showing it.
";

/// The command line, as byte strings.
#[derive(Clone, Copy)]
pub struct Args {
    next: *const *const c_char,
    left: usize,
}

impl Args {
    pub fn new(argc: c_int, argv: *const *const c_char) -> Args {
        Args {
            next: argv,
            left: usize::try_from(argc).unwrap_or(0),
        }
    }
}

impl Iterator for Args {
    type Item = &'static [u8];

    fn next(&mut self) -> Option<&'static [u8]> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        // SAFETY: argv holds `left + 1` more valid C strings, which live as long as the process.
        unsafe {
            let arg = CStr::from_ptr(*self.next).to_bytes();
            self.next = self.next.add(1);
            Some(arg)
        }
    }
}

fn put(fd: c_int, s: &[u8]) {
    // SAFETY: the pointer and length are one live slice.
    unsafe { sys::write(fd, s.as_ptr().cast(), s.len()) };
}

/// "banner: " a b c "\n" to stderr.
pub fn log3(a: &[u8], b: &[u8], c: &[u8]) {
    for part in [b"banner: ", a, b, c, b"\n"] {
        put(2, part);
    }
}

/// `log3`, then exit with `code`.
pub fn die3(a: &[u8], b: &[u8], c: &[u8], code: c_int) -> ! {
    log3(a, b, c);
    // SAFETY: exit does not return.
    unsafe { sys::exit(code) }
}

/// "banner: " what detail ": " strerror(errno), exit 1.
pub fn die_errno(what: &[u8], detail: &[u8]) -> ! {
    // SAFETY: __error returns this thread's errno; strerror returns a C string.
    let reason = unsafe { CStr::from_ptr(sys::strerror(*sys::__error())) }.to_bytes();
    for part in [b"banner: ", what, detail, b": ", reason, b"\n"] {
        put(2, part);
    }
    // SAFETY: exit does not return.
    unsafe { sys::exit(1) }
}

/// `calloc`, or exit with a message if it returns null.
///
/// # Safety
/// Same as `calloc`: the returned pointer must be freed with `free` (via `.as_ptr()`), and
/// the caller must ensure the allocation size does not overflow.
pub unsafe fn calloc_or_die(count: usize, size: usize, what: &[u8]) -> NonNull<c_void> {
    match NonNull::new(sys::calloc(count, size)) {
        Some(ptr) => ptr,
        None => die3(b"out of memory allocating ", what, b"", 1),
    }
}

fn env(name: &CStr) -> Option<&'static [u8]> {
    // SAFETY: getenv returns null or a C string that outlives this single-threaded client.
    unsafe {
        let value = sys::getenv(name.as_ptr());
        (!value.is_null()).then(|| CStr::from_ptr(value).to_bytes())
    }
}

/// The text of a NUL-terminated path buffer.
pub fn path_bytes(buf: &[u8; 1024]) -> &[u8] {
    CStr::from_bytes_until_nul(buf).map_or(&[], CStr::to_bytes)
}

/// Appends to a NUL-terminated path in a fixed buffer; what does not fit is dropped.
fn append(buf: &mut [u8; 1024], s: &[u8]) {
    let mut len = path_bytes(buf).len();
    for &b in s {
        if let [slot, end, ..] = buf.get_mut(len..).unwrap_or(&mut []) {
            (*slot, *end) = (b, 0);
            len += 1;
        }
    }
}

/// "$XDG_RUNTIME_DIR/banner/name", else under ~/.local/state. Creates the directory, and
/// any missing parent, 0700.
pub unsafe fn state_path(buf: &mut [u8; 1024], name: &[u8]) {
    buf[0] = 0;
    match (env(c"XDG_RUNTIME_DIR"), env(c"HOME")) {
        (Some(dir), _) => append(buf, dir),
        (None, Some(home)) => {
            append(buf, home);
            append(buf, b"/.local/state");
        }
        (None, None) => die3(
            b"neither XDG_RUNTIME_DIR nor HOME is set, so there is nowhere to put the socket",
            b"",
            b"",
            1,
        ),
    }
    append(buf, b"/banner");
    let path = buf.as_ptr().cast();
    for i in 1..path_bytes(buf).len() {
        if buf[i] == b'/' {
            buf[i] = 0; // mkdir each prefix that ends at a slash, then the whole
            sys::mkdir(path, 0o700);
            buf[i] = b'/';
        }
    }
    const EEXIST: c_int = 17;
    if sys::mkdir(path, 0o700) != 0 && *sys::__error() != EEXIST {
        die_errno(b"cannot create the state directory ", path_bytes(buf));
    }
    append(buf, b"/");
    append(buf, name);
}

/// Sets `g.sockpath` to the socket's path.
pub unsafe fn socket_path() {
    state_path(&mut g!().sockpath, SOCKET_NAME);
}

/// The address of `g.sockpath`.
pub unsafe fn make_addr() -> SockAddrUn {
    let mut addr = SockAddrUn {
        len: 106,
        family: 1,
        path: [0; 104],
    };
    let path = path_bytes(&g!().sockpath);
    match addr.path.get_mut(..path.len()) {
        Some(dst) if path.len() < 104 => dst.copy_from_slice(path),
        _ => die3(
            b"socket path is too long for a Unix socket (104 bytes at most): ",
            path,
            b"",
            1,
        ),
    }
    addr
}

/// A descriptor connected to `g.sockpath`, or -1.
pub unsafe fn sock_connect() -> c_int {
    let addr = make_addr();
    let fd = sys::socket(1, 1, 0);
    if fd < 0 {
        return -1;
    }
    if sys::connect(fd, &addr, 106) != 0 {
        sys::close(fd);
        return -1;
    }
    fd
}

/// Who is speaking: --from, else $BANNER_FROM, else the directory name.
pub unsafe fn default_source(from: Option<&'static [u8]>) -> &'static [u8] {
    if let Some(from) = from.or(env(c"BANNER_FROM").filter(|s| !s.is_empty())) {
        return from;
    }
    let cwd = &mut g!().cwd;
    if sys::getcwd(cwd.as_mut_ptr().cast(), cwd.len()).is_null() {
        return b"";
    }
    path_bytes(&g!().cwd).rsplit(|&b| b == b'/').next().unwrap_or(b"")
}

/// Options and words into `g.raw`; exits with a message for anything else.
pub unsafe fn parse(args: Args) -> Say<'static> {
    let unknown = |a, b, c| die3(a, b, c, 2);
    match parse_say(args, &mut g!().raw) {
        Ok(say) => say,
        Err(CliError::Help) => {
            put(1, USAGE);
            sys::exit(0)
        }
        Err(CliError::Version) => {
            put(1, b"banner 0.1.0 (arm64 rust+asm)\n");
            sys::exit(0)
        }
        Err(CliError::Unexpected(arg)) => unknown(b"unexpected argument '", arg, b"'; try --help"),
        Err(CliError::NoValue(arg)) => unknown(b"a value is required after '", arg, b"'; try --help"),
        Err(CliError::BadLevel(name)) => unknown(b"invalid level '", name, b"': expected ok, warn, err or run"),
        Err(CliError::NoMessage) => unknown(b"a message is required; try --help", b"", b""),
    }
}

/// Starts the daemon detached: its own process group (no SIGHUP when the calling terminal
/// closes), stdin and stdout on /dev/null, stderr appended to daemon.log (0600).
unsafe fn spawn_daemon() {
    const O_WRONLY_APPEND_CREAT: c_int = 0x209;
    const POSIX_SPAWN_SETPGROUP: i16 = 2;
    state_path(&mut g!().logpath, b"daemon.log");
    let (mut actions, mut attr) = (core::ptr::null_mut(), core::ptr::null_mut());
    sys::posix_spawn_file_actions_init(&mut actions);
    sys::posix_spawn_file_actions_addopen(&mut actions, 0, c"/dev/null".as_ptr(), 0, 0);
    sys::posix_spawn_file_actions_addopen(&mut actions, 1, c"/dev/null".as_ptr(), 1, 0);
    sys::posix_spawn_file_actions_addopen(
        &mut actions,
        2,
        g!().logpath.as_ptr().cast(),
        O_WRONLY_APPEND_CREAT,
        0o600,
    );
    sys::posix_spawnattr_init(&mut attr);
    sys::posix_spawnattr_setflags(&mut attr, POSIX_SPAWN_SETPGROUP);
    sys::posix_spawnattr_setpgroup(&mut attr, 0);
    let exe = g!().exe.as_mut_ptr().cast();
    let mut size = 1024u32;
    if sys::_NSGetExecutablePath(exe, &mut size) != 0 {
        die3(
            b"cannot find this executable's own path to start the daemon",
            b"",
            b"",
            1,
        );
    }
    let argv = [exe.cast_const(), c"daemon".as_ptr(), null()];
    let mut pid = 0;
    let rc = sys::posix_spawn(&mut pid, exe, &actions, &attr, argv.as_ptr(), *sys::_NSGetEnviron());
    if rc != 0 {
        // posix_spawn returns the error, it does not set errno
        die3(
            b"cannot start the daemon: ",
            CStr::from_ptr(sys::strerror(rc)).to_bytes(),
            b"",
            1,
        );
    }
}

unsafe fn write_all(fd: c_int, mut bytes: &[u8]) {
    while !bytes.is_empty() {
        let n = sys::write(fd, bytes.as_ptr().cast(), bytes.len());
        let Some(rest) = usize::try_from(n).ok().filter(|&n| n > 0).and_then(|n| bytes.get(n..)) else {
            die_errno(b"cannot send to the daemon on ", path_bytes(&g!().sockpath));
        };
        bytes = rest;
    }
}

/// `banner quit`: returns once the daemon has closed the socket, so a message sent
/// straight after starts a fresh one instead of vanishing into the old one's last moments.
unsafe fn quit() -> ! {
    socket_path();
    let fd = sock_connect();
    if fd >= 0 {
        write_all(fd, b"Q\n");
        let mut byte = 0u8;
        sys::read(fd, (&raw mut byte).cast(), 1);
    }
    sys::exit(0)
}

unsafe fn say(args: Args) -> ! {
    let say = parse(args);
    let source = default_source(say.from);
    let raw = g!().raw.get(..say.len).unwrap_or(&[]);
    let len = build_line(say.level, source, raw, &mut g!().line);
    socket_path();
    let mut fd = sock_connect();
    if fd < 0 {
        spawn_daemon();
        for _ in 0..200 {
            sys::usleep(50_000);
            fd = sock_connect();
            if fd >= 0 {
                break;
            }
        }
        if fd < 0 {
            for part in [
                b"banner: banner daemon did not start listening on ",
                path_bytes(&g!().sockpath),
                b" within 10 s; see ",
                path_bytes(&g!().logpath),
                b"\n",
            ] {
                put(2, part);
            }
            sys::exit(1);
        }
    }
    write_all(fd, g!().line.get(..len).unwrap_or(&[]));
    sys::exit(0)
}

pub unsafe fn main(mut args: Args) -> ! {
    args.next(); // the program's own name
    let mut rest = args;
    match rest.next() {
        Some(b"daemon") => daemon::run(),
        Some(b"snap") => gpu::snap(rest),
        Some(b"quit") => quit(),
        _ => say(args),
    }
}
