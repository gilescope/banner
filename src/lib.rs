//! The logic of `banner`, moved out of the original assembly (`asm/msg.s` in git history) into Rust with behaviour unchanged.
//!
//! Everything here is pure: bytes in, bytes out, no allocation, no calls out, no `unsafe`
//! (the crate forbids it). It is written so that it cannot panic - every index is a
//! checked `get` - which keeps the formatting machinery out of the binary and the machine
//! code close to what was written by hand.
//!
//! Text is handled as bytes, as the assembly handles it: malformed UTF-8 is copied
//! through, never read past its end.
//!
//! ```
//! let mut out = [0u8; 16];
//! let n = banner_core::clean(b"  two\twords ", &mut out, 400);
//! assert_eq!(&out[..n], b"two words");
//! ```

#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(test)]
mod safety;

/// Points per second: scrolling in, crawling a long message, resting text read, leaving.
const SCROLL_SPEED: f64 = 420.0;
const READ_SPEED: f64 = 170.0;
const STILL_READ_SPEED: f64 = 180.0;
const ZOOM_SPEED: f64 = 2600.0;
/// Where the text's left edge rests, in points from the track's left.
pub const REST_X: f64 = 18.0;
/// Held on top of the reading time before the exit: the eye has to find the strip first.
const LINGER: f64 = 2.0;
const ELLIPSIS: [u8; 3] = *b"\xe2\x80\xa6";
const ARROW: [u8; 4] = *b" \xe2\x86\x97";

/// A bounded cursor over an output buffer. A write past the end is dropped, not a panic.
struct Out<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl Out<'_> {
    fn push(&mut self, byte: u8) {
        if let Some(slot) = self.buf.get_mut(self.len) {
            *slot = byte;
            self.len += 1;
        }
    }

    fn extend(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.push(b);
        }
    }
}

/// Length in bytes and code point of the sequence at the start of `s`.
/// A truncated or stray byte counts as one character, so the scan always advances.
fn decode(s: &[u8]) -> (usize, u32) {
    match *s {
        [b, b1, ..] if (0xC0..0xE0).contains(&b) => (2, (u32::from(b) & 0x1f) << 6 | u32::from(b1) & 0x3f),
        [b, b1, b2, ..] if (0xE0..0xF0).contains(&b) => {
            let cp = (u32::from(b) & 0x0f) << 12 | (u32::from(b1) & 0x3f) << 6 | u32::from(b2) & 0x3f;
            (3, cp)
        }
        [b, ..] if b >= 0xF0 => (if s.len() < 4 { s.len() } else { 4 }, 0x10000), // astral: never a separator
        [b, ..] => (1, u32::from(b)),
        [] => (0, 0),
    }
}

/// Whitespace and control characters: what a run of collapses to one space.
fn is_separator(cp: u32) -> bool {
    matches!(
        cp,
        0..=0x20 | 0x7f..=0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000
    )
}

/// Collapses every run of whitespace and control characters to one space, trims both
/// ends, and caps the result at `max_chars` characters, the last an ellipsis when cut.
/// Returns the bytes written. `out` needs `input.len() + 3` bytes; a shorter one loses
/// the tail. A zero `max_chars` returns zero without writing to `out`.
pub fn clean(input: &[u8], out: &mut [u8], max_chars: usize) -> usize {
    if max_chars == 0 {
        return 0;
    }
    let mut out = Out { buf: out, len: 0 };
    let last = max_chars.saturating_sub(1);
    let (mut count, mut cut, mut pending) = (0usize, 0usize, false);
    let mut rest = input;
    while !rest.is_empty() {
        let (n, cp) = decode(rest);
        let (seq, tail) = rest.split_at_checked(n).unwrap_or((rest, &[]));
        rest = tail;
        if is_separator(cp) {
            pending |= count > 0; // nothing leads the output
            continue;
        }
        if pending {
            out.push(b' ');
            count += 1;
            if count == last {
                cut = out.len;
            }
            pending = false;
        }
        out.extend(seq);
        count += 1;
        if count == last {
            cut = out.len;
        }
    }
    if count > max_chars {
        out.len = cut;
        out.extend(&ELLIPSIS);
    }
    out.len
}

/// One run of a message: plain text, or a link. Offsets index the buffer given to
/// [`segments`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seg {
    /// A link: `label` is drawn, `url` is what a click opens.
    pub link: bool,
    /// Offset of the drawn text.
    pub off: usize,
    /// Its length in bytes.
    pub len: usize,
    /// Offset of the URL; zero for plain text.
    pub url_off: usize,
    /// Its length; zero for plain text.
    pub url_len: usize,
}

fn is_trailing_punctuation(b: u8) -> bool {
    matches!(
        b,
        b'.' | b',' | b';' | b':' | b'!' | b'?' | b')' | b']' | b'>' | b'"' | b'\''
    )
}

/// Splits text into plain runs and `http(s)://` links, written to `segs` with their bytes
/// in `buf`. Returns the number of segments.
///
/// Trailing sentence punctuation stays outside the link, so "see https://x.io/a." opens
/// `https://x.io/a`. A word that would not fit in `buf` or `segs` ends the split: the
/// tail is dropped.
pub fn segments(text: &[u8], segs: &mut [Seg], buf: &mut [u8]) -> usize {
    let (cap, max_segs) = (buf.len(), segs.len());
    let mut out = Out { buf, len: 0 };
    let (mut nseg, mut plain) = (0usize, 0usize); // `plain`: where the open plain run began
    let mut emit = |nseg: &mut usize, seg: Seg| {
        if let Some(slot) = segs.get_mut(*nseg) {
            *slot = seg;
            *nseg += 1;
        }
    };
    for word in text.split(|&b| b == b' ').filter(|w| !w.is_empty()) {
        // A word costs at most twice its length and 8 bytes, and two segments.
        if out.len + 2 * word.len() + 8 > cap || nseg + 2 > max_segs {
            break;
        }
        let trimmed = word.len() - word.iter().rev().take_while(|&&b| is_trailing_punctuation(b)).count();
        let (url, punctuation) = word.split_at_checked(trimmed).unwrap_or((word, &[]));
        let rest = [&b"https://"[..], b"http://"]
            .iter()
            .find_map(|scheme| url.strip_prefix(*scheme).filter(|rest| !rest.is_empty()));
        let Some(rest) = rest else {
            if out.len != plain {
                out.push(b' ');
            }
            out.extend(word);
            continue;
        };
        if out.len != plain {
            let text = Seg {
                off: plain,
                len: out.len - plain,
                ..Seg::default()
            };
            emit(&mut nseg, text);
        }
        let url_off = out.len;
        out.extend(url);
        let off = out.len;
        let slashes = rest.iter().rev().take_while(|&&b| b == b'/').count();
        out.extend(rest.get(..rest.len() - slashes).unwrap_or(rest));
        out.extend(&ARROW);
        let link = Seg {
            link: true,
            off,
            len: out.len - off,
            url_off,
            url_len: url.len(),
        };
        emit(&mut nseg, link);
        plain = out.len; // the trimmed punctuation opens the next plain run
        out.extend(punctuation);
    }
    if out.len != plain {
        let text = Seg {
            off: plain,
            len: out.len - plain,
            ..Seg::default()
        };
        emit(&mut nseg, text);
    }
    nseg
}

/// One straight move of the text's left edge, in points from the track's left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leg {
    /// Where it starts.
    pub from: f64,
    /// Where it ends; equal to `from` for a rest.
    pub to: f64,
    /// How long it takes.
    pub secs: f64,
}

fn go(from: f64, to: f64, speed: f64) -> Leg {
    Leg {
        from,
        to,
        secs: ((from - to).abs() / speed).max(0.05),
    }
}

fn rest(at: f64, secs: f64) -> Leg {
    Leg { from: at, to: at, secs }
}

/// How a message of `text_w` crosses a track of `track_w`. Returns the number of legs.
///
/// It scrolls in until its start reaches the left, rests long enough to be read (a second
/// at least) plus a two-second linger, then zooms off left. One too wide to show whole
/// rests a second, crawls at reading speed until its end is on screen, and lingers there
/// instead, so the tail is never zoomed away unread.
pub fn plan(text_w: f64, track_w: f64, legs: &mut [Leg; 5]) -> usize {
    let tail_x = track_w - REST_X - text_w; // where the text sits with its end on screen
    let scroll_in = go(track_w, REST_X, SCROLL_SPEED);
    if tail_x < REST_X {
        *legs = [
            scroll_in,
            rest(REST_X, 1.0),
            go(REST_X, tail_x, READ_SPEED), // the crawl is the reading time
            rest(tail_x, 1.0 + LINGER),
            go(tail_x, -text_w, ZOOM_SPEED),
        ];
        5
    } else {
        let read = (text_w / STILL_READ_SPEED).max(1.0) + LINGER;
        let [a, b, c, ..] = legs;
        (*a, *b, *c) = (scroll_in, rest(REST_X, read), go(REST_X, -text_w, ZOOM_SPEED));
        3
    }
}

/// The counter at the strip's right end: "▸▸▸" when nothing waits, else "+N ▸▸".
/// Returns the bytes written; `buf` needs 28.
pub fn end_label(buf: &mut [u8], waiting: u64) -> usize {
    let mut out = Out { buf, len: 0 };
    if waiting == 0 {
        out.extend("▸▸▸".as_bytes());
        return out.len;
    }
    out.push(b'+');
    let mut power = 1u64; // the largest power of ten not above `waiting`
    while power.checked_mul(10).is_some_and(|next| next <= waiting) {
        power *= 10;
    }
    let mut n = waiting;
    while power > 0 {
        let digit = n / power;
        n -= digit * power;
        out.push(b'0' + u8::try_from(digit).unwrap_or(0));
        power /= 10;
    }
    out.extend(" ▸▸".as_bytes());
    out.len
}

/// Colour and glyph of a message.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    /// Done.
    #[default]
    Ok,
    /// Needs attention soon.
    Warn,
    /// Blocked or failed.
    Err,
    /// Still going.
    Run,
}

impl Level {
    /// The level named on the command line.
    pub fn parse(name: &[u8]) -> Option<Level> {
        match name {
            b"ok" => Some(Level::Ok),
            b"warn" => Some(Level::Warn),
            b"err" => Some(Level::Err),
            b"run" => Some(Level::Run),
            _ => None,
        }
    }

    /// The byte that opens a request line.
    pub fn wire(self) -> u8 {
        match self {
            Level::Ok => b'o',
            Level::Warn => b'w',
            Level::Err => b'e',
            Level::Run => b'r',
        }
    }

    /// The level a request line opens with.
    pub fn from_wire(byte: u8) -> Option<Level> {
        match byte {
            b'o' => Some(Level::Ok),
            b'w' => Some(Level::Warn),
            b'e' => Some(Level::Err),
            b'r' => Some(Level::Run),
            _ => None,
        }
    }

    /// 0 to 3, for tables indexed by level.
    pub fn index(self) -> usize {
        match self {
            Level::Ok => 0,
            Level::Warn => 1,
            Level::Err => 2,
            Level::Run => 3,
        }
    }

    /// Glyph and label always travel with the colour: never colour alone.
    pub fn tag(self) -> &'static str {
        match self {
            Level::Ok => "◈ OK",
            Level::Warn => "⚠\u{fe0e} WARN", // the text glyph, never the emoji
            Level::Err => "✗ ERR",
            Level::Run => "⟳ RUN",
        }
    }
}

/// Why a command line was not a message to send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliError<'a> {
    /// `-h` / `--help`.
    Help,
    /// `-V` / `--version`.
    Version,
    /// An option nobody knows.
    Unexpected(&'a [u8]),
    /// An option that takes a value was the last argument.
    NoValue(&'a [u8]),
    /// `--level` with something other than ok, warn, err, run.
    BadLevel(&'a [u8]),
    /// No words at all.
    NoMessage,
}

/// A parsed command line. The message itself is in the buffer given to [`parse_say`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Say<'a> {
    /// `-l` / `--level`, else ok.
    pub level: Level,
    /// `-f` / `--from`, if given.
    pub from: Option<&'a [u8]>,
    /// Bytes of message written.
    pub len: usize,
}

/// The longest message taken from the command line, in bytes; the rest is dropped.
const RAW_CAP: usize = 65000;

/// Reads options and joins the remaining words with spaces into `raw`.
///
/// Everything after `--` is text, and so is a lone `-`.
pub fn parse_say<'a>(args: impl IntoIterator<Item = &'a [u8]>, raw: &mut [u8]) -> Result<Say<'a>, CliError<'a>> {
    let cap = if raw.len() < RAW_CAP { raw.len() } else { RAW_CAP };
    let mut out = Out {
        buf: raw.get_mut(..cap).unwrap_or(&mut []),
        len: 0,
    };
    let (mut level, mut from, mut text_only) = (Level::Ok, None, false);
    let mut args = args.into_iter();
    let parse_level = |name| Level::parse(name).ok_or(CliError::BadLevel(name));
    while let Some(arg) = args.next() {
        if text_only || arg.len() < 2 || !arg.starts_with(b"-") {
            if out.len > 0 {
                out.push(b' ');
            }
            out.extend(arg);
            continue;
        }
        match arg {
            b"--" => text_only = true,
            b"-h" | b"--help" => return Err(CliError::Help),
            b"-V" | b"--version" => return Err(CliError::Version),
            b"-l" | b"--level" => level = parse_level(args.next().ok_or(CliError::NoValue(arg))?)?,
            b"-f" | b"--from" => from = Some(args.next().ok_or(CliError::NoValue(arg))?),
            _ => {
                if let Some(name) = arg.strip_prefix(b"--level=") {
                    level = parse_level(name)?;
                } else if let Some(name) = arg.strip_prefix(b"--from=") {
                    from = Some(name);
                } else {
                    return Err(CliError::Unexpected(arg));
                }
            }
        }
    }
    if out.len == 0 {
        return Err(CliError::NoMessage);
    }
    Ok(Say {
        level,
        from,
        len: out.len,
    })
}

/// Characters of source kept: who is speaking.
pub const MAX_SOURCE_CHARS: usize = 32;
/// Longest message shown, in characters; the rest is cut with an ellipsis.
pub const MAX_CHARS: usize = 400;
/// Splits source from text on the wire: a control character, so sanitised text never holds it.
const UNIT_SEPARATOR: u8 = 0x1f;

/// Writes one request line - `<level> source 0x1F text \n`, both parts sanitised - and
/// returns its length. `line` needs `source.len() + raw.len() + 9` bytes.
pub fn build_line(level: Level, source: &[u8], raw: &[u8], line: &mut [u8]) -> usize {
    let Some((first, rest)) = line.split_first_mut() else {
        return 0;
    };
    *first = level.wire();
    let n = clean(source.get(..4096).unwrap_or(source), rest, MAX_SOURCE_CHARS);
    let Some((separator, rest)) = rest.get_mut(n..).and_then(<[u8]>::split_first_mut) else {
        return 0;
    };
    *separator = UNIT_SEPARATOR;
    let m = clean(raw, rest, MAX_CHARS);
    let Some(end) = rest.get_mut(m) else { return 0 };
    *end = b'\n';
    n + m + 3
}

/// One line off the socket, split but not yet sanitised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request<'a> {
    /// `Q`: stop the daemon.
    Quit,
    /// `<o|w|e|r> source 0x1F text`.
    Show {
        /// Colour and glyph.
        level: Level,
        /// Who is speaking.
        source: &'a [u8],
        /// The message.
        text: &'a [u8],
    },
    /// Anything else.
    Malformed,
}

/// Splits a request line (without its newline).
pub fn parse_request(line: &[u8]) -> Request<'_> {
    match line {
        b"Q" => Request::Quit,
        [first, rest @ ..] => {
            let split = rest.iter().position(|&b| b == UNIT_SEPARATOR);
            match (Level::from_wire(*first), split) {
                (Some(level), Some(at)) => {
                    let (source, text) = rest.split_at_checked(at).unwrap_or((rest, &[]));
                    Request::Show {
                        level,
                        source,
                        text: text.get(1..).unwrap_or(&[]),
                    }
                }
                _ => Request::Malformed,
            }
        }
        [] => Request::Malformed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaned(input: &[u8], max: usize) -> Vec<u8> {
        let mut out = vec![0; input.len() + 3];
        let n = clean(input, &mut out, max);
        out.truncate(n);
        out
    }

    /// Each segment as (is a link, drawn text, url).
    fn split(text: &str, max_segs: usize, cap: usize) -> Vec<(bool, String, String)> {
        let (mut segs, mut buf) = (vec![Seg::default(); max_segs], vec![0x55; cap + 48]);
        let n = segments(text.as_bytes(), &mut segs, &mut buf[..cap]);
        assert!(
            buf[cap..].iter().all(|&b| b == 0x55),
            "a byte past the {cap}-byte cap was written"
        );
        let text = |off: usize, len: usize| String::from_utf8(buf[off..off + len].to_vec()).unwrap();
        segs[..n]
            .iter()
            .map(|s| (s.link, text(s.off, s.len), text(s.url_off, s.url_len)))
            .collect()
    }

    fn plain(text: &str) -> (bool, String, String) {
        (false, text.into(), String::new())
    }

    fn link(label: &str, url: &str) -> (bool, String, String) {
        (true, label.into(), url.into())
    }

    fn planned(text_w: f64, track_w: f64) -> Vec<Leg> {
        let mut legs = [Leg::default(); 5];
        let n = plan(text_w, track_w, &mut legs);
        legs[..n].to_vec()
    }

    fn near(leg: Leg, from: f64, to: f64, secs: f64) -> bool {
        (leg.from - from).abs() < 1e-9 && (leg.to - to).abs() < 1e-9 && (leg.secs - secs).abs() < 1e-9
    }

    fn say<'a>(args: &[&'a str], raw: &mut [u8]) -> Result<Say<'a>, CliError<'a>> {
        parse_say(args.iter().map(|a| a.as_bytes()), raw)
    }

    #[test]
    fn options_are_read_and_words_are_joined() {
        let mut raw = [0u8; 64];
        let got = say(&["-l", "warn", "--from=me", "CI", "red"], &mut raw).unwrap();
        assert_eq!(
            (got.level, got.from, &raw[..got.len]),
            (Level::Warn, Some(&b"me"[..]), &b"CI red"[..])
        );
        let got = say(&["--level=err", "-f", "x", "--", "-l", "-"], &mut raw).unwrap();
        assert_eq!(
            (got.level, got.from, &raw[..got.len]),
            (Level::Err, Some(&b"x"[..]), &b"-l -"[..])
        );
        let got = say(&["-", "alone"], &mut raw).unwrap();
        assert_eq!(&raw[..got.len], b"- alone");
    }

    #[test]
    fn bad_command_lines_say_what_is_wrong() {
        let mut raw = [0u8; 64];
        assert_eq!(say(&[], &mut raw), Err(CliError::NoMessage));
        assert_eq!(say(&["-l", "ok"], &mut raw), Err(CliError::NoMessage));
        assert_eq!(say(&["hi", "-l"], &mut raw), Err(CliError::NoValue(b"-l")));
        assert_eq!(say(&["-l", "nope", "hi"], &mut raw), Err(CliError::BadLevel(b"nope")));
        assert_eq!(say(&["--bogus", "hi"], &mut raw), Err(CliError::Unexpected(b"--bogus")));
        assert_eq!(say(&["hi", "--help", "--bogus"], &mut raw), Err(CliError::Help));
        assert_eq!(say(&["-V"], &mut raw), Err(CliError::Version));
    }

    #[test]
    fn a_request_line_round_trips_sanitised() {
        let mut line = [0u8; 128];
        let n = build_line(Level::Warn, b" fix\tsync ", b"CI  red\n", &mut line);
        assert_eq!(&line[..n], b"wfix sync\x1fCI red\n");
        let want = Request::Show {
            level: Level::Warn,
            source: b"fix sync",
            text: b"CI red",
        };
        assert_eq!(parse_request(&line[..n - 1]), want);
    }

    #[test]
    fn only_well_formed_request_lines_are_taken() {
        assert_eq!(parse_request(b"Q"), Request::Quit);
        assert_eq!(
            parse_request(b"o\x1f"),
            Request::Show {
                level: Level::Ok,
                source: b"",
                text: b""
            }
        );
        for bad in [&b""[..], b"QQ", b"x a\x1fb", b"o no separator", b"{\"Show\":1}"] {
            assert_eq!(parse_request(bad), Request::Malformed, "{bad:?}");
        }
    }

    #[test]
    fn levels_round_trip_over_the_wire_and_the_command_line() {
        for (i, (level, name)) in [
            (Level::Ok, "ok"),
            (Level::Warn, "warn"),
            (Level::Err, "err"),
            (Level::Run, "run"),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(Level::parse(name.as_bytes()), Some(level));
            assert_eq!(Level::from_wire(level.wire()), Some(level));
            assert_eq!(level.index(), i);
        }
    }

    #[test]
    fn plain_text_is_one_segment() {
        assert_eq!(split("build green", 64, 4096), [plain("build green")]);
    }

    #[test]
    fn link_is_split_out_and_trailing_punctuation_stays_plain() {
        let got = split("PR up: https://github.com/o/r/pull/7. Review?", 64, 4096);
        let want = [
            plain("PR up:"),
            link("github.com/o/r/pull/7 ↗", "https://github.com/o/r/pull/7"),
            plain(". Review?"),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn runs_of_spaces_collapse_and_a_trailing_slash_leaves_the_label_only() {
        let got = split("a   b http://x.io/ c", 64, 4096);
        assert_eq!(got, [plain("a b"), link("x.io ↗", "http://x.io/"), plain("c")]);
    }

    #[test]
    fn only_http_schemes_become_links() {
        for s in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "myapp://x",
            "https://",
            "ssh://h",
            "http://",
            "https://)",
        ] {
            assert_eq!(split(s, 64, 4096), [plain(s)], "{s} must stay plain");
        }
    }

    #[test]
    fn a_full_buffer_drops_the_tail_and_writes_nothing_past_its_end() {
        assert_eq!(split("aa bb cc", 64, 16), [plain("aa bb")]);
        assert_eq!(split("a http://x.io/a b http://y.io/b", 2, 4096).len(), 2);
    }

    #[test]
    fn sanitise_strips_controls_and_caps_length() {
        assert_eq!(cleaned(b"x", 0), b"");
        let mut out = [0xAA; 4];
        assert_eq!(clean(b"x", &mut out, 0), 0);
        assert_eq!(out, [0xAA; 4]);
        assert_eq!(cleaned(b"a\x1b[31mb", 32), b"a [31mb");
        assert_eq!(cleaned(b"x\n\ty", 400), b"x y");
        assert_eq!(cleaned(b"  lead and  trail \r\n", 400), b"lead and trail");
        assert_eq!(
            cleaned("nb\u{a0}sp\u{2028}line\u{85}nel".as_bytes(), 400),
            b"nb sp line nel"
        );
        assert_eq!(cleaned(b"", 400), b"");
        assert_eq!(cleaned(b"abcdef", 4), "abc…".as_bytes());
        assert_eq!(cleaned(b"abcd", 4), b"abcd");
        let long = cleaned("é".repeat(450).as_bytes(), 400);
        assert_eq!(long, format!("{}…", "é".repeat(399)).as_bytes());
    }

    /// Expected bytes are what the original assembly produced for the same input.
    #[test]
    fn malformed_utf8_is_never_read_past_its_end_and_matches_the_assembly() {
        assert_eq!(cleaned(b"\xf0\x9f", 400), b"\xf0\x9f");
        assert_eq!(cleaned(b"\xc3", 400), b"\xc3");
        assert_eq!(cleaned(b"\xa9x", 400), b"\xa9x");
        // A stray continuation byte in 0x80..=0xA0 reads as a C1 control: a separator.
        assert_eq!(cleaned(b"a\xe2\x80", 400), b"a\xe2");
    }

    #[test]
    fn a_message_that_fits_scrolls_in_rests_then_zooms_off() {
        let legs = planned(300.0, 1200.0);
        assert_eq!(legs.len(), 3);
        assert!(near(legs[0], 1200.0, REST_X, (1200.0 - REST_X) / 420.0));
        assert!(near(legs[1], REST_X, REST_X, 300.0 / 180.0 + 2.0));
        assert!(near(legs[2], REST_X, -300.0, (REST_X + 300.0) / 2600.0));
        assert!(legs[2].secs < 0.2, "the exit is a zoom, not a scroll");
    }

    #[test]
    fn the_rest_is_the_reading_time_or_a_second_at_least_plus_the_linger() {
        assert!(near(planned(900.0, 1200.0)[1], REST_X, REST_X, 900.0 / 180.0 + 2.0));
        assert!(near(planned(40.0, 1200.0)[1], REST_X, REST_X, 3.0));
    }

    #[test]
    fn a_message_too_wide_also_crawls_to_its_end_and_lingers_there() {
        let (legs, tail) = (planned(2000.0, 1200.0), 1200.0 - REST_X - 2000.0);
        assert_eq!(legs.len(), 5);
        assert!(near(legs[0], 1200.0, REST_X, (1200.0 - REST_X) / 420.0));
        assert!(near(legs[1], REST_X, REST_X, 1.0));
        assert!(near(legs[2], REST_X, tail, (REST_X - tail) / 170.0));
        assert!(near(legs[3], tail, tail, 3.0));
        assert!(near(legs[4], tail, -2000.0, (tail + 2000.0) / 2600.0));
    }

    #[test]
    fn no_leg_is_instantaneous() {
        assert!(near(planned(0.0, REST_X)[0], REST_X, REST_X, 0.05));
    }

    #[test]
    fn the_counter_shows_how_many_wait() {
        let label = |n| {
            let mut buf = [0u8; 28];
            let len = end_label(&mut buf, n);
            String::from_utf8(buf[..len].to_vec()).unwrap()
        };
        assert_eq!(label(0), "▸▸▸");
        assert_eq!(label(7), "+7 ▸▸");
        assert_eq!(label(10), "+10 ▸▸");
        assert_eq!(label(u64::MAX), "+18446744073709551615 ▸▸");
    }
}
