//! `banner` - scroll a notification strip across the top of the screen.
//!
//! `banner "text"` posts to a daemon over a Unix socket, starting it on first use.
//! `banner quit` stops it. `banner preview [rune flags]` shows the strip in a window or,
//! with `--snap out.png --scene ok --at 2`, renders it headless.

mod daemon;
mod ipc;
mod msg;

use clap::Parser;
use msg::{Level, Msg, Request};
use std::process::ExitCode;

/// Scroll a message across the top of the screen. URLs in it are clickable.
#[derive(Parser)]
#[command(
    version,
    after_help = "Other forms: `banner quit` stops the daemon; `banner preview` opens the strip in a window."
)]
struct Say {
    /// Colour and glyph: ok ◈ blue, warn ⚠ amber, err ✗ crimson, run ⟳ blue.
    #[arg(short, long, value_enum, default_value_t = Level::Ok)]
    level: Level,
    /// Who is speaking, shown in the tag (default: $BANNER_FROM, else the directory name).
    #[arg(short, long)]
    from: Option<String>,
    /// The message; several words are joined with spaces.
    #[arg(required = true)]
    text: Vec<String>,
}

fn default_source() -> String {
    std::env::var("BANNER_FROM")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let cwd = std::env::current_dir().ok();
            cwd.and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned()))
                .unwrap_or_default()
        })
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let result = match args.next().as_deref() {
        Some("daemon") => daemon::run(),
        Some("preview") => {
            daemon::preview(args.collect());
            Ok(())
        }
        Some("quit") => ipc::send(&Request::Quit),
        _ => {
            let say = Say::parse();
            let source = say.from.unwrap_or_else(default_source);
            ipc::send(&Request::Show(Msg {
                level: say.level,
                source,
                text: say.text.join(" "),
            }))
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("banner: {e}");
            ExitCode::FAILURE
        }
    }
}
