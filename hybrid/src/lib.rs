//! The logic of `banner`, moved out of `../asm/msg.s` into Rust with behaviour unchanged.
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
/// the tail.
pub fn clean(input: &[u8], out: &mut [u8], max_chars: usize) -> usize {
    let mut out = Out { buf: out, len: 0 };
    let last = max_chars.wrapping_sub(1);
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

    /// Expected bytes are what `../asm/msg.s` produces for the same input.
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
