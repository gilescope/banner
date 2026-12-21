# banner

Scrolls a cyberpunk notification strip across the top of the screen. Built so a coding
agent can announce "done" or "blocked" without stealing focus.

```sh
banner "build green"
banner -l warn --from fix-sync-stall "CI red on fmt, pushing a fix"
banner -l err "blocked: need your sign-off on https://github.com/o/r/pull/7"
banner quit
```

| Level  | Tag      | Colour            |
| ------ | -------- | ----------------- |
| `ok`   | `◈ OK`   | blue `#1a7fc1`    |
| `warn` | `⚠︎ WARN` | amber `#ffb000`   |
| `err`  | `✗ ERR`  | crimson `#b2185f` |
| `run`  | `⟳ RUN`  | blue `#1a7fc1`    |

## Behaviour

- A message scrolls in at 420 pt/s, pauses once its start reaches the left - long enough
  to read (180 pt of text a second, 1 s minimum) plus a 2 s linger - then the strip fades
  out over 0.35 s. One too wide to show whole also crawls at 170 pt/s until its end is on
  screen, and lingers there.
- `http(s)://` URLs are clickable. No other scheme ever becomes a link.
- Click anywhere on the strip to dismiss it at once; a click on a link opens it instead.
- Messages queue; the right end shows how many wait (`+2 ▸▸`).
- The strip sits under the menu bar on the primary display, on every Space, above
  full-screen apps, and never takes keyboard focus.

## Install

Apple Silicon, macOS 14+, Xcode's Metal toolchain (`xcrun metal`).

```sh
banner quit                         # stop a running daemon first
cargo install --path . --locked
```

## How it works

`banner TEXT` writes one line to a Unix socket and exits; the first call starts
`banner daemon` detached. The socket lives in `$XDG_RUNTIME_DIR/banner`, else
`~/.local/state/banner` (mode `0700`), so only you can post to your screen. Message text is
untrusted: control characters are stripped and length is capped at 400.

It is Rust with no crates, no std, no allocator and no unwinding: a 139 kB binary.

| Part            | What it is                                                                 |
| --------------- | -------------------------------------------------------------------------- |
| `src/lib.rs`    | the logic, in safe Rust that forbids `unsafe`, has tests and cannot panic  |
| `src/sys.rs`    | every system and framework call, as a typed `extern` declaration           |
| `src/objc.rs`   | Objective-C sends: inline `asm!`, one `bl _objc_msgSend` each              |
| `src/cli.rs`    | `main`, options, the client, starting the daemon                           |
| `src/daemon.rs` | panel, a view class built at run time, socket thread, the playhead         |
| `src/gpu.rs`    | CoreText rasterises the labels into one bitmap; Metal draws the strip      |

The sends stay assembly because `objc_msgSend` has no one C prototype. Each `msg!` names
the registers its operands travel in, so rustc places the arguments and keeps its own values
clear of everything the call clobbers.

The strip is one Metal fragment shader over one quad (`assets/strip.metal`), drawn once per
message. Motion belongs to the window server: each leg of the text's path is one
`CABasicAnimation`, so the daemon sleeps while text scrolls. A click asks the layer where it
is on screen at that instant, so links are clickable where the eye sees them.

The program began as hand-written AArch64 assembly and as a Rust build on a UI framework;
both are in git history.

## Develop

```sh
cargo test --lib
target/release/banner snap out.png -l warn "CI red"    # headless render
```

## Limits

- macOS on Apple Silicon only.
- Primary display only; its size is read once at daemon start.
- Hover has no effect: a non-key macOS panel receives no mouse-moved events.

## Licence

MIT. The bundled Audiowide Mono font is under the SIL Open Font License (`assets/OFL.txt`).
