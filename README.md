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

## Limits

- macOS only so far. Rune's overlay also runs on X11, Windows and wlroots Wayland, but
  the screen-size probe here is AppKit; elsewhere it assumes 1512 pt.
- Primary display only; its size is read once at daemon start.
- Hover has no effect: a non-key macOS panel receives no mouse-moved events.

## Licence

MIT. The bundled Audiowide Mono font is under the SIL Open Font License (`assets/OFL.txt`).
