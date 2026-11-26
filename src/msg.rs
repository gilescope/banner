//! The wire message and the pure logic around it: sanitising, link splitting, scroll planning.
//!
//! Everything a client sends is untrusted: text is stripped of control characters and capped,
//! and only `http`/`https` tokens ever become clickable.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Longest message shown, in characters; the rest is cut with an ellipsis.
pub const MAX_CHARS: usize = 400;
const MAX_SOURCE_CHARS: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Ok,
    Warn,
    Err,
    Run,
}

impl Level {
    /// Glyph and label always travel with the colour: never colour alone.
    pub fn tag(self) -> &'static str {
        match self {
            Level::Ok => "◈ OK",
            Level::Warn => "⚠\u{fe0e} WARN",
            Level::Err => "✗ ERR",
            Level::Run => "⟳ RUN",
        }
    }
}

/// One line of the socket protocol (JSON, newline-terminated).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    Show(Msg),
    Quit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Msg {
    pub level: Level,
    /// Who is speaking (a session name); shown in the fixed tag.
    pub source: String,
    pub text: String,
}

impl Msg {
    /// Normalises a message from the wire so nothing downstream sees control characters,
    /// or unbounded text.
    pub fn sanitised(self) -> Msg {
        Msg {
            level: self.level,
            source: clean(&self.source, MAX_SOURCE_CHARS),
            text: clean(&self.text, MAX_CHARS),
        }
    }
}

/// Collapses all whitespace/control runs to one space and caps the length.
fn clean(s: &str, max: usize) -> String {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut cut: String = flat.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seg {
    Text(String),
    /// `label` is what is drawn; `url` is what a click opens.
    Link {
        label: String,
        url: String,
    },
}

/// Splits text into plain runs and `http(s)://` links. Trailing sentence punctuation stays
/// outside the link, so "see https://x.io/a." opens `https://x.io/a`.
pub fn segments(text: &str) -> Vec<Seg> {
    let mut out = Vec::new();
    let mut plain = String::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        let url = word.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '>', '"', '\'']);
        let is_link = ["https://", "http://"]
            .iter()
            .any(|p| url.len() > p.len() && url.starts_with(p));
        if !is_link {
            if !plain.is_empty() {
                plain.push(' ');
            }
            plain.push_str(word);
            continue;
        }
        if !plain.is_empty() {
            out.push(Seg::Text(std::mem::take(&mut plain)));
        }
        let label = url
            .split_once("://")
            .map_or(url, |(_, rest)| rest)
            .trim_end_matches('/');
        out.push(Seg::Link {
            label: format!("{label} ↗"),
            url: url.to_owned(),
        });
        plain.push_str(&word[url.len()..]);
    }
    if !plain.is_empty() {
        out.push(Seg::Text(plain));
    }
    out
}

/// One straight move of the text's left edge, in points from the track's left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leg {
    pub from: f32,
    pub to: f32,
    pub time: Duration,
}

/// Points per second: scrolling in, crawling a long message, and leaving.
pub const SCROLL_SPEED: f32 = 420.0;
pub const READ_SPEED: f32 = 170.0;
const ZOOM_SPEED: f32 = 2600.0;
const REST_X: f32 = 18.0;
/// Points of resting text read per second; sets how long a message that fits is held.
pub const STILL_READ_SPEED: f32 = 180.0;
const PAUSE: Duration = Duration::from_secs(1);
/// Held on top of the reading time before the exit: the eye has to find the strip first.
pub const LINGER: Duration = Duration::from_secs(2);

/// How a message of `text_w` crosses a track of `track_w`.
///
/// It scrolls in until its start reaches the left, pauses long enough to be read (a second
/// at least) plus [`LINGER`], then zooms off left. One too wide to show whole also crawls at
/// reading speed until its end is on screen, and lingers there instead, so the tail is never
/// zoomed away unread.
pub fn plan(text_w: f32, track_w: f32) -> Vec<Leg> {
    let go = |from: f32, to: f32, speed: f32| Leg {
        from,
        to,
        time: Duration::from_secs_f32(((from - to).abs() / speed).max(0.05)),
    };
    let pause = |at: f32, time: Duration| Leg { from: at, to: at, time };
    let mut legs = vec![go(track_w, REST_X, SCROLL_SPEED)];
    let tail_x = track_w - REST_X - text_w; // where the text sits with its end on screen
    if tail_x < REST_X {
        // The crawl is the reading time; the pauses only mark its two ends.
        legs.extend([
            pause(REST_X, PAUSE),
            go(REST_X, tail_x, READ_SPEED),
            pause(tail_x, PAUSE + LINGER),
        ]);
    } else {
        legs.push(pause(
            REST_X,
            Duration::from_secs_f32(text_w / STILL_READ_SPEED).max(PAUSE) + LINGER,
        ));
    }
    let last = legs[legs.len() - 1].to;
    legs.push(go(last, -text_w, ZOOM_SPEED));
    legs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(label: &str, url: &str) -> Seg {
        Seg::Link {
            label: label.into(),
            url: url.into(),
        }
    }

    #[test]
    fn plain_text_is_one_segment() {
        assert_eq!(segments("build green"), [Seg::Text("build green".into())]);
    }

    #[test]
    fn link_is_split_out_and_trailing_punctuation_stays_plain() {
        let got = segments("PR up: https://github.com/o/r/pull/7. Review?");
        let want = [
            Seg::Text("PR up:".into()),
            link("github.com/o/r/pull/7 ↗", "https://github.com/o/r/pull/7"),
            Seg::Text(". Review?".into()),
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn only_http_schemes_become_links() {
        for s in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "myapp://x",
            "https://",
            "ssh://h",
        ] {
            assert_eq!(segments(s), [Seg::Text(s.into())], "{s} must stay plain");
        }
    }

    #[test]
    fn sanitise_strips_controls_and_caps_length() {
        let raw = Msg {
            level: Level::Ok,
            source: "a\x1b[31mb".into(),
            text: "x\n\ty".into(),
        };
        let m = raw.sanitised();
        assert_eq!((m.source.as_str(), m.text.as_str()), ("a [31mb", "x y"));

        let long = Msg {
            text: "é".repeat(MAX_CHARS + 50),
            ..m
        }
        .sanitised();
        assert_eq!(long.text.chars().count(), MAX_CHARS);
        assert!(long.text.ends_with('…'));
    }

    fn secs(leg: Leg) -> f32 {
        leg.time.as_secs_f32()
    }

    #[test]
    fn a_message_that_fits_scrolls_in_pauses_a_second_then_zooms_off() {
        let legs = plan(300.0, 1200.0);
        let ends: Vec<(f32, f32)> = legs.iter().map(|l| (l.from, l.to)).collect();
        assert_eq!(ends, [(1200.0, REST_X), (REST_X, REST_X), (REST_X, -300.0)]);
        assert!((secs(legs[0]) - (1200.0 - REST_X) / SCROLL_SPEED).abs() < 0.01);
        assert_eq!(legs[1].time, Duration::from_secs_f32(300.0 / STILL_READ_SPEED) + LINGER);
        assert!(secs(legs[2]) < 0.2, "the exit is a zoom, not a scroll");
    }

    #[test]
    fn the_pause_is_the_reading_time_or_a_second_at_least_plus_the_linger() {
        assert_eq!(
            plan(900.0, 1200.0)[1].time,
            Duration::from_secs_f32(900.0 / STILL_READ_SPEED) + LINGER
        );
        assert_eq!(plan(40.0, 1200.0)[1].time, Duration::from_secs(1) + LINGER);
    }

    #[test]
    fn a_message_too_wide_also_crawls_to_its_end_and_pauses_there() {
        let legs = plan(2000.0, 1200.0);
        let tail_x = 1200.0 - REST_X - 2000.0;
        let ends: Vec<(f32, f32)> = legs.iter().map(|l| (l.from, l.to)).collect();
        let want = [
            (1200.0, REST_X),
            (REST_X, REST_X),
            (REST_X, tail_x),
            (tail_x, tail_x),
            (tail_x, -2000.0),
        ];
        assert_eq!(ends, want);
        assert!((secs(legs[2]) - (REST_X - tail_x) / READ_SPEED).abs() < 0.01);
        assert_eq!(
            legs[1].time,
            Duration::from_secs(1),
            "the linger is at the end, not before the crawl"
        );
        assert_eq!(legs[3].time, Duration::from_secs(1) + LINGER);
    }

    #[test]
    fn requests_round_trip_as_one_json_line() {
        let req = Request::Show(Msg {
            level: Level::Warn,
            source: "s".into(),
            text: "t\"".into(),
        });
        let line = serde_json::to_string(&req).unwrap();
        assert!(!line.contains('\n'));
        assert_eq!(serde_json::from_str::<Request>(&line).unwrap(), req);
    }
}
