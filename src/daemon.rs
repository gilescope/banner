//! The long-lived half: a Rune edge overlay that plays queued messages one at a time.
//!
//! The overlay is a non-activating panel on every Space; it never takes focus. Input mode is
//! `Regions` and the whole strip is one region: a click on a link opens it, a click anywhere
//! else dismisses the message at once. Nothing under the strip is clickable while it shows.

use crate::ipc;
use crate::msg::{self, Leg, Level, Msg, Request, Seg};
use rune::color::hex;
use rune::tok::{Family, TextStyle};
use rune::{
    App, AppSpec, Color, Cursor, Cx, El, OverlayHandle, OverlayInput, OverlayOptions, OverlaySpec, ScreenEdge, Tween,
    Tx, el, row, text,
};
use std::collections::VecDeque;
use std::io;
use std::time::Duration;

const HEIGHT: f32 = 34.0;
const FADE: f32 = 28.0;
const END_W: f32 = 76.0;
const TAG_PAD: f32 = 16.0;
/// Tweens start when first drawn, a frame or two after the state changes; ending a leg this
/// much late lets the tween reach its end value instead of being cut short.
const LEG_SLACK: f64 = 0.12;

static FONTS: &[&[u8]] = &[include_bytes!("../assets/AudiowideMono.ttf")];
const FACE: Family = Family::Named("Audiowide, JuliaMono, Menlo");
const BODY: TextStyle = TextStyle::new(15.0, 400.0).family(FACE).tracking(0.8);
const TAG: TextStyle = TextStyle::new(13.0, 400.0).family(FACE).tracking(1.4);

fn rgb(s: &str) -> Color {
    hex(s).expect("palette literals are valid #rrggbb")
}

struct Palette {
    accent: Color,
    ink: Color,
    link: Color,
    bg: Color,
    on_accent: Color,
}

fn palette(level: Level) -> Palette {
    let accent = match level {
        Level::Ok | Level::Run => "#1a7fc1",
        Level::Warn => "#ffb000",
        Level::Err => "#b2185f",
    };
    let on_accent = if level == Level::Warn { "#140d00" } else { "#f4faff" };
    Palette {
        accent: rgb(accent),
        ink: rgb("#d9ecfa"),
        link: rgb("#ffcf5c"),
        bg: rgb("#05080d").alpha(0.9),
        on_accent: rgb(on_accent),
    }
}

fn width(s: &str, style: TextStyle) -> f32 {
    rune::text::measure(s, &[], style, None).0
}

struct Playing {
    msg: Msg,
    /// Each segment with its measured width.
    segs: Vec<(Seg, f32)>,
    gap: f32,
    text_w: f32,
    legs: Vec<Leg>,
    leg: usize,
    x: Tween<[f32; 2]>,
    leg_ends: f64,
    key: u64,
}

impl Playing {
    fn new(msg: Msg, track_w: f32, key: u64, tx: &mut Tx) -> Playing {
        let gap = width(" ", BODY).max(4.0);
        let segs: Vec<(Seg, f32)> = msg::segments(&msg.text)
            .into_iter()
            .map(|s| {
                let w = match &s {
                    Seg::Text(t) => width(t, BODY),
                    Seg::Link { label, .. } => width(label, BODY),
                };
                (s, w)
            })
            .collect();
        let gaps = gap * segs.len().saturating_sub(1) as f32;
        let text_w = segs.iter().map(|(_, w)| w).sum::<f32>() + gaps;
        let legs = msg::plan(text_w, track_w);
        let x = Tween::linear([track_w, 0.0], [track_w, 0.0], Duration::ZERO);
        let mut p = Playing {
            msg,
            segs,
            gap,
            text_w,
            legs,
            leg: 0,
            x,
            leg_ends: 0.0,
            key,
        };
        p.start_leg(tx);
        p
    }

    fn start_leg(&mut self, tx: &mut Tx) {
        let Leg { from, to, time } = self.legs[self.leg];
        self.x = Tween::linear([from, 0.0], [to, 0.0], time);
        self.leg_ends = tx.clock() + time.as_secs_f64() + LEG_SLACK;
        tx.wake_after(time + Duration::from_secs_f64(LEG_SLACK));
    }
}

pub struct State {
    screen_w: f32,
    queue: VecDeque<Msg>,
    now: Option<Playing>,
    seq: u64,
    overlay: Option<OverlayHandle<State>>,
}

impl State {
    fn new(screen_w: f32) -> State {
        State {
            screen_w,
            queue: VecDeque::new(),
            now: None,
            seq: 0,
            overlay: None,
        }
    }

    fn tag_w(msg: &Msg) -> f32 {
        width(&tag_label(msg), TAG) + 2.0 * TAG_PAD
    }

    fn push(&mut self, msg: Msg, tx: &mut Tx) {
        self.queue.push_back(msg);
        self.step(tx);
    }

    /// Advances the playhead: next leg, next message, or fade the strip out when dry.
    /// True when the view must rebuild.
    fn step(&mut self, tx: &mut Tx) -> bool {
        let mut changed = false;
        loop {
            match &mut self.now {
                Some(p) if tx.clock() < p.leg_ends => return changed,
                Some(p) if p.leg + 1 < p.legs.len() => {
                    p.leg += 1;
                    p.start_leg(tx);
                    return true;
                }
                Some(_) => {
                    self.now = None;
                    changed = true;
                }
                None => {
                    let Some(msg) = self.queue.pop_front() else {
                        if let (true, Some(overlay)) = (changed, &self.overlay) {
                            overlay.fade_out(Duration::from_millis(350));
                        }
                        return changed;
                    };
                    self.seq += 1;
                    let track_w = self.screen_w - Self::tag_w(&msg) - END_W;
                    self.now = Some(Playing::new(msg, track_w, self.seq, tx));
                    return true;
                }
            }
        }
    }

    fn dismiss(&mut self, tx: &mut Tx) {
        self.now = None;
        if self.queue.is_empty()
            && let Some(overlay) = &self.overlay
        {
            overlay.hide();
        }
        self.step(tx);
    }
}

fn tag_label(msg: &Msg) -> String {
    if msg.source.is_empty() {
        msg.level.tag().to_owned()
    } else {
        format!("{} // {}", msg.level.tag(), msg.source)
    }
}

fn segment(seg: &Seg, w: f32, p: &Palette) -> El {
    match seg {
        Seg::Text(t) => text(t.clone()).font(BODY).color(p.ink).single_line().w(w),
        Seg::Link { label, url } => {
            let url = url.clone();
            let underline = el()
                .pin(Some(0.0), None, Some(0.0), Some(7.0))
                .h(1.0)
                .fill(p.link.alpha(0.7));
            el().key(format!("link-{url}"))
                .w(w)
                .h_full()
                .hit()
                .cursor(Cursor::Pointer)
                .on_press_tx(move |_: &mut State, tx: &mut Tx| {
                    if let Err(e) = tx.open_url(&url) {
                        eprintln!("banner: refused to open {url}: {e:?}");
                    }
                })
                .child(
                    row()
                        .h_full()
                        .items_center()
                        .child(text(label.clone()).font(BODY).color(p.link).single_line()),
                )
                .child(underline)
        }
    }
}

fn hairline(top: bool, c: Color) -> El {
    let (t, b) = if top { (Some(0.0), None) } else { (None, Some(0.0)) };
    el().pin(Some(0.0), t, Some(0.0), b).h(1.5).fill(c).shadow(0.0, 7.0, c)
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let Some(playing) = &s.now else { return el() };
    let p = palette(playing.msg.level);

    let tag = row()
        .key("tag")
        .w(State::tag_w(&playing.msg))
        .h_full()
        .center()
        .fill(p.accent)
        .child(text(tag_label(&playing.msg)).font(TAG).color(p.on_accent).single_line());

    let line = row()
        .key(format!("msg-{}-{}", playing.key, playing.leg))
        .absolute(0.0, 0.0)
        .w(playing.text_w)
        .h(HEIGHT)
        .items_center()
        .gap(playing.gap)
        .live_offset(&playing.x)
        .children(playing.segs.iter().map(|(seg, w)| segment(seg, *w, &p)));
    let track = el()
        .key("track")
        .grow(1.0)
        .h_full()
        .clip_fade(FADE, 0.0, FADE, 0.0)
        .child(line);

    let waiting = s.queue.len();
    let end_label = if waiting == 0 {
        "▸▸▸".to_owned()
    } else {
        format!("+{waiting} ▸▸")
    };
    let end = row()
        .w(END_W)
        .h_full()
        .center()
        .child(text(end_label).font(TAG).color(p.accent).single_line());

    el().w_full()
        .h(HEIGHT)
        .hit()
        .cursor(Cursor::Pointer)
        .on_press_tx(|s: &mut State, tx: &mut Tx| s.dismiss(tx))
        .child(row().w_full().h_full().fill(p.bg).child(tag).child(track).child(end))
        .child(hairline(true, p.accent))
        .child(hairline(false, p.accent))
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    s.step(tx)
}

fn demo(level: Level, text: &str) -> Msg {
    Msg {
        level,
        source: "demo".into(),
        text: text.into(),
    }
}

fn spec() -> AppSpec<State> {
    AppSpec {
        fonts: FONTS,
        poll: Some(poll),
        // Headless only (`banner preview --snap x.png --scene warn --at 2`): a real run plays
        // these through `poll`, so the snapshot shows the strip at rest.
        scenes: &[
            ("ok", |s| {
                s.queue
                    .push_back(demo(Level::Ok, "build green - PR ready: https://github.com/o/r/pull/7"))
            }),
            ("warn", |s| {
                s.queue.push_back(demo(Level::Warn, "CI red on fmt, pushing a fix"))
            }),
            ("err", |s| {
                s.queue.push_back(demo(Level::Err, "blocked: need your sign-off"))
            }),
            ("run", |s| {
                s.queue.push_back(demo(Level::Run, "syncing mainnet, 40 min left"))
            }),
        ],
        ..AppSpec::new("banner", (1512.0, HEIGHT), || State::new(1512.0), view)
    }
}

/// Primary display: (width, height of the menu bar and notch above the usable area), in points.
#[cfg(target_os = "macos")]
fn screen() -> Option<(f32, f32)> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSScreen;

    let screen = NSScreen::screens(MainThreadMarker::new()?).firstObject()?;
    let (full, usable) = (screen.frame(), screen.visibleFrame());
    // Cocoa's origin is bottom-left, so the top inset is the difference of the two top edges.
    let top = (full.origin.y + full.size.height) - (usable.origin.y + usable.size.height);
    Some((full.size.width as f32, top as f32)) // lossy on purpose: screen points fit f32
}

#[cfg(not(target_os = "macos"))]
fn screen() -> Option<(f32, f32)> {
    None
}

/// Opens the strip in an ordinary window, or renders it headless with Rune's tooling flags.
pub fn preview(args: Vec<String>) {
    App::new(spec()).args(args).run();
}

/// Runs until `banner quit`. Returns at once if another daemon already owns the socket.
pub fn run() -> io::Result<()> {
    let Some(listener) = ipc::listen()? else { return Ok(()) };
    let (screen_w, top) = screen().unwrap_or_else(|| {
        eprintln!("banner: could not read the primary display; assuming 1512 pt wide, 0 pt menu bar");
        (1512.0, 0.0)
    });

    let mut app = App::new(spec()).args(Vec::new()).windowless().accessory();
    let strip = OverlaySpec {
        edge: ScreenEdge::Top,
        margin: top,
        ..OverlaySpec::new("banner", (screen_w, HEIGHT), view)
    };
    let options = OverlayOptions {
        input: OverlayInput::Regions,
        prewarm: true,
        ..Default::default()
    };
    let overlay = app.overlay(strip.options(options).poll(poll), State::new(screen_w));
    let quit = app.handle();

    std::thread::spawn(move || {
        ipc::serve(listener, move |req| match req {
            Request::Quit => quit.quit(),
            Request::Show(msg) => {
                let (msg, handle) = (msg.sanitised(), overlay.clone());
                overlay.show();
                overlay.update(move |s, tx| {
                    s.overlay = Some(handle);
                    s.push(msg, tx);
                });
            }
        });
    });
    app.run();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    /// A runtime that has played `text` until it pauses at the left of the strip.
    fn resting(text: &str) -> Runtime<State> {
        let mut state = State::new(1512.0);
        state.queue.push_back(demo(Level::Ok, text));
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(state, view, (1512.0, HEIGHT), env);
        rt.poll = Some(poll);
        // Leg 1 is the pause at the left: hit boxes are where the eye is.
        for _ in 0..600 {
            rt.frame(1.0 / 60.0);
            if rt.state.now.as_ref().is_some_and(|p| p.leg == 1) {
                return rt;
            }
        }
        panic!("the message never came to rest");
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("no element keyed {key:?} on the strip"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn clicking_a_link_asks_the_system_to_open_exactly_that_url() {
        let mut rt = resting("PR up: https://github.com/o/r/pull/7.");
        click(&mut rt, "link-https://github.com/o/r/pull/7");
        let opened = rt.take_url_requests();
        assert_eq!(opened, ["https://github.com/o/r/pull/7"]);
        assert!(rt.state.now.is_some(), "opening a link is not a dismissal");
    }

    #[test]
    fn clicking_the_tag_dismisses_the_message_and_plays_the_next() {
        let mut rt = resting("first");
        rt.state.queue.push_back(demo(Level::Warn, "second"));
        click(&mut rt, "tag");
        let now = rt.state.now.as_ref().expect("the queued message starts at once");
        assert_eq!((now.msg.text.as_str(), rt.state.queue.len()), ("second", 0));
    }

    #[test]
    fn clicking_anywhere_on_the_strip_dismisses_the_message() {
        let mut rt = resting("first");
        click(&mut rt, "track");
        assert!(
            rt.state.now.is_none(),
            "a click off the tag and off any link still dismisses"
        );
    }

    #[test]
    fn the_strip_empties_once_a_message_has_played_out() {
        let mut rt = resting("short");
        for _ in 0..60 * 6 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.state.now.is_none(), "pause + linger + zoom-off is well under 6 s");
    }
}
