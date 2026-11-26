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
  to read (180 pt of text a second, 1 s minimum) plus a 2 s linger - then zooms off. One too
  wide to show whole also crawls at 170 pt/s until its end is on screen, and lingers there.
- `http(s)://` URLs are clickable. No other scheme ever becomes a link.
- Click anywhere on the strip to dismiss it at once; a click on a link opens it instead.
- Messages queue; the right end shows how many wait (`+2 ▸▸`).
- The strip sits under the menu bar on the primary display, on every Space, above
  full-screen apps, and never takes keyboard focus.

## Install

```sh
cargo install --path . --locked
```

After reinstalling, `banner quit` so the next message starts the new daemon.

## How it works

`banner TEXT` writes one JSON line to a Unix socket and exits; the first call starts
`banner daemon` detached. The socket and `daemon.log` live in `$XDG_RUNTIME_DIR/banner`,
else `~/.local/state/banner` (mode `0700`), so only you can post to your screen.

The daemon is a [Rune](https://github.com/anomalyco/rune) edge overlay: a non-activating
panel whose input mode is `Regions`, so only elements marked `.hit()` take the pointer.
Motion is a `Tween` bound with `live_offset` - no per-frame app code.

Message text is untrusted: control characters are stripped and length is capped at 400.

## Develop

```sh
cargo test
banner preview                                        # the strip in a normal window
banner preview --snap ok.png --scene ok --at 2        # headless render; scenes: ok warn err run
```

Tests drive the real view headlessly (click a link, click the strip) through `rune::Runtime`.

## Assembly port

`asm/` is the same program hand-written in AArch64 assembly for Apple Silicon: no Rust, no
Rune, no crates. AppKit, CoreText and Metal are called directly through `objc_msgSend`.

```sh
make -C asm            # asm/build/banner
make -C asm test       # the pure logic, driven from C through the C ABI
make -C asm install    # replaces ~/.cargo/bin/banner
asm/build/banner snap out.png -l warn "CI red"    # headless render, same pipeline as the screen
```

Needs Xcode's Metal toolchain (`xcrun metal`) and macOS 14.

| File          | What                                                                |
| ------------- | ------------------------------------------------------------------- |
| `msg.s`       | sanitise, split links, plan the scroll - pure, no calls out         |
| `cli.s`       | `main`, options, the client, starting the daemon                    |
| `daemon.s`    | panel, a view class built at run time, socket thread, the playhead  |
| `gpu.s`       | CoreText rasterises three labels into one bitmap; Metal draws       |
| `strip.metal` | the still strip as one fragment shader over one quad                |
| `objc.s`      | selector and class slots, resolved once at start                    |
| `state.s`     | every global and layout constant                                    |

The GPU half is Metal Shading Language, compiled at build time and embedded: Apple publishes
no instruction set for its GPUs, so Metal is the lowest door there is. It is shaped for a
tile-based deferred renderer - one opaque full-target quad, a don't-care load, no blending
state - and it runs once per message, not once per frame.

Motion belongs to the window server. The message is a layer; each leg of its path is one
`CABasicAnimation` plus one timer for its end, so the daemon is asleep while text scrolls
or rests. A click asks the layer where it is on screen at that instant, so links are
clickable where the eye sees them.

Differences from the Rust build:

- Its own socket, `banner-asm.sock`, and a simpler wire format (`<level> source 0x1F text`),
  so the two daemons can run side by side and never read each other's requests.
- `banner snap OUT.png ...` replaces `banner preview`.
- A message with no visible text is dropped, not shown as an empty strip.
- The strip fades out over 0.35 s with the tag still showing.
- `banner quit` returns only once the daemon has gone.

### Third way: the assembly inside Rust

`asm-rs/` is the same assembly embedded in a `#![no_std]`, `#![no_main]`, `panic = "abort"`
crate with `global_asm!`. No Rust code runs: `main` is still the assembly's. No `unsafe`.

```sh
cargo build --release --manifest-path asm-rs/Cargo.toml    # asm-rs/target/release/banner
```

What Rust adds, all at build time:

- The queued-message record is a `#[repr(C)]` struct, and the offsets the assembly indexes
  it with come from `offset_of!` - the compiler keeps the layout, not a person.
- rustc assembles the code, so a typo fails `cargo build`; `cargo` replaces the Makefile.
- The linker dead-strips, which is the whole size difference.

What it does not: `global_asm!` is opaque. Nothing checks register use, the calling
convention, the stack or a single memory access. Those checks belong to `asm!` and naked
functions with typed signatures, which need `unsafe` at every call.

### Fourth way: Rust with the assembly inline

`hybrid/` moves into Rust everything Rust can say, with behaviour unchanged: its `snap`
PNG is byte-identical to the assembly's. Same socket and wire format as `asm/`, so the
two are interchangeable.

```sh
cargo build --release --manifest-path hybrid/Cargo.toml    # hybrid/target/release/banner
cargo test --manifest-path hybrid/Cargo.toml --lib
```

| Part                 | What it is now                                                            |
| -------------------- | ------------------------------------------------------------------------- |
| `src/lib.rs`         | the logic, in safe Rust that forbids `unsafe`, has tests and cannot panic |
| `src/sys.rs`         | every system and framework call, as a typed `extern` declaration          |
| `src/objc.rs`        | Objective-C sends: inline `asm!`, one `bl _objc_msgSend` each             |
| `cli` `daemon` `gpu` | the same routines as `asm/`, in the same order, as `unsafe fn`            |

The sends stay assembly because `objc_msgSend` has no one C prototype. Each `msg!` names
the registers its operands travel in, so rustc places the arguments, keeps its own values
clear of everything the call clobbers, and reads the result from x0 or d0-d3 - the
register bookkeeping that was done by eye in `asm/`. No std, no allocator, no unwinding,
no formatting code: `opt-level = "s"` lands within 12% of the hand-written machine code.

### Measurements

M3 Max, one run each, a short message:

| Metric                                      | Rust    | asm     | asm in Rust | Rust + inline asm |
| ------------------------------------------- | ------- | ------- | ----------- | ----------------- |
| Binary                                      | 26.1 MB | 151 kB  | 143 kB      | 139 kB            |
| Machine code (`__text`)                     | -       | 15.0 kB | 15.0 kB     | 16.8 kB           |
| Daemon cold start to strip on screen        | 444 ms  | 88 ms   | 93 ms       | 93 ms             |
| Client, daemon warm (median of 3)           | 8.3 ms  | 6.0 ms  | 6.6 ms      | 7.9 ms            |
| Daemon physical footprint, after 4 messages | 32 MB   | 17 MB   | 17 MB       | 16 MB             |
| CPU per message (slope over 3)              | 0.32 s  | 0.01 s  | 0.01 s      | 0.01 s            |
| CPU fixed, per daemon start                 | 0.15 s  | 0.06 s  | 0.05 s      | 0.06 s            |

- The assembly-backed builds do the same work; their differences are noise.
- CPU per message was 0.15 s while the daemon drew every frame itself (tag `asm-baseline`).
  `ps` resolves 0.01 s, so 0.01 s means "at the floor".
- Footprint is what only this process costs. Resident size (43 MB asm, 60 MB Rust) also
  counts framework pages shared with every other app.

## Limits

- macOS only so far. Rune's overlay also runs on X11, Windows and wlroots Wayland, but
  the screen-size probe here is AppKit; elsewhere it assumes 1512 pt.
- Primary display only; its size is read once at daemon start.
- Hover has no effect: a non-key macOS panel receives no mouse-moved events.

## Licence

MIT. The bundled Audiowide Mono font is under the SIL Open Font License (`assets/OFL.txt`).
