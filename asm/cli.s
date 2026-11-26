// Entry point and the short-lived half: parse the command line, post one line to the
// daemon's Unix socket, starting the daemon first if nothing is listening.
//
// Wire format, one request per line:
//   Q                                  stop the daemon
//   <o|w|e|r> source 0x1F text         show a message at level ok / warn / err / run
// The socket sits in a 0700 directory, so only this user can post to the screen.

.include "macros.inc"

.section __TEXT,__cstring,cstring_literals
L_daemon:     .asciz "daemon"
L_quit:       .asciz "quit"
L_snap:       .asciz "snap"
L_banner:     .asciz "banner: "
L_nl:         .asciz "\n"
L_colon:      .asciz ": "
L_empty:      .asciz ""
L_xdg:        .asciz "XDG_RUNTIME_DIR"
L_home:       .asciz "HOME"
L_from_env:   .asciz "BANNER_FROM"
L_localstate: .asciz "/.local/state"
L_slashbanner: .asciz "/banner"
L_slash:      .asciz "/"
L_sockname:   .asciz "banner-asm.sock"
L_logname:    .asciz "daemon.log"
L_devnull:    .asciz "/dev/null"
L_levels:     .asciz "ower"
L_ok:         .asciz "ok"
L_warn:       .asciz "warn"
L_err:        .asciz "err"
L_run:        .asciz "run"
L_dd:         .asciz "--"
L_h:          .asciz "-h"
L_help:       .asciz "--help"
L_V:          .asciz "-V"
L_version:    .asciz "--version"
L_l:          .asciz "-l"
L_level:      .asciz "--level"
L_level_eq:   .asciz "--level="
L_f:          .asciz "-f"
L_from:       .asciz "--from"
L_from_eq:    .asciz "--from="
L_e_nohome:   .asciz "neither XDG_RUNTIME_DIR nor HOME is set, so there is nowhere to put the socket"
L_e_mkdir:    .asciz "cannot create the state directory "
L_e_long:     .asciz "socket path is too long for a Unix socket (104 bytes at most): "
L_e_unexp:    .asciz "unexpected argument '"
L_e_tryhelp:  .asciz "'; try --help"
L_e_value:    .asciz "a value is required after '"
L_e_level:    .asciz "invalid level '"
L_e_level2:   .asciz "': expected ok, warn, err or run"
L_e_nomsg:    .asciz "a message is required; try --help"
L_e_exe:      .asciz "cannot find this executable's own path to start the daemon"
L_e_spawn:    .asciz "cannot start the daemon: "
L_e_send:     .asciz "cannot send to the daemon on "
L_e_listen:   .asciz "banner daemon did not start listening on "
L_e_listen2:  .asciz " within 10 s; see "
L_e_sock:     .asciz "cannot create a socket"
L_ver:        .asciz "banner 0.1.0 (arm64 asm)\n"
L_usage:
    .ascii "Scroll a message across the top of the screen. URLs in it are clickable.\n\n"
    .ascii "Usage: banner [OPTIONS] <TEXT>...\n\n"
    .ascii "Arguments:\n"
    .ascii "  <TEXT>...  The message; several words are joined with spaces\n\n"
    .ascii "Options:\n"
    .ascii "  -l, --level <LEVEL>  Colour and glyph: ok, warn, err, run [default: ok]\n"
    .ascii "  -f, --from <FROM>    Who is speaking, shown in the tag (default: $BANNER_FROM,\n"
    .ascii "                       else the directory name)\n"
    .ascii "  -h, --help           Print help\n"
    .ascii "  -V, --version        Print version\n\n"
    .ascii "Other forms: `banner quit` stops the daemon; `banner snap OUT.png [OPTIONS] <TEXT>...`\n"
    .asciz "renders the strip at rest to a PNG without showing it.\n"

.text

// write a C string to stderr
.globl _eput
.p2align 2
_eput:
    stp x29, x30, [sp, #-32]!
    mov x29, sp
    str x19, [sp, #16]
    mov x19, x0
    bl _strlen
    mov x2, x0
    mov x1, x19
    mov w0, #2
    bl _write
    ldr x19, [sp, #16]
    ldp x29, x30, [sp], #32
    ret

// "banner: " x0 x1 x2 "\n" to stderr
.globl _log3
.p2align 2
_log3:
    ENTER
    mov x19, x0
    mov x20, x1
    mov x21, x2
    LA x0, L_banner
    bl _eput
    mov x0, x19
    bl _eput
    mov x0, x20
    bl _eput
    mov x0, x21
    bl _eput
    LA x0, L_nl
    bl _eput
    LEAVE

// log3, then exit with status w3
.globl _die3
.p2align 2
_die3:
    mov w19, w3
    bl _log3
    mov w0, w19
    bl _exit

// "banner: " x0 x1 ": " strerror(errno) "\n", exit 1
.globl _die_errno
.p2align 2
_die_errno:
    mov x19, x0
    mov x20, x1
    bl ___error
    ldr w0, [x0]
    bl _strerror
    mov x21, x0
    LA x0, L_banner
    bl _eput
    mov x0, x19
    bl _eput
    mov x0, x20
    bl _eput
    LA x0, L_colon
    bl _eput
    mov x0, x21
    bl _eput
    LA x0, L_nl
    bl _eput
    mov w0, #1
    bl _exit

// state_path(out[1024], name): "$XDG_RUNTIME_DIR/banner/name", else under ~/.local/state.
// Creates the directory, and any missing parent, 0700.
.globl _state_path
.p2align 2
_state_path:
    ENTER
    mov x19, x0
    mov x20, x1
    LA x0, L_xdg
    bl _getenv
    cbz x0, 1f
    mov x1, x0
    mov x0, x19
    mov x2, #1024
    bl _strlcpy
    b 2f
1:  LA x0, L_home
    bl _getenv
    cbnz x0, 3f
    LA x0, L_e_nohome
    LA x1, L_empty
    LA x2, L_empty
    mov w3, #1
    bl _die3
3:  mov x1, x0
    mov x0, x19
    mov x2, #1024
    bl _strlcpy
    mov x0, x19
    LA x1, L_localstate
    mov x2, #1024
    bl _strlcat
2:  mov x0, x19
    LA x1, L_slashbanner
    mov x2, #1024
    bl _strlcat
    add x21, x19, #1                // mkdir each prefix that ends at a slash, then the whole
4:  ldrb w8, [x21]
    cbz w8, 6f
    cmp w8, #47
    b.ne 5f
    strb wzr, [x21]
    mov x0, x19
    mov w1, #0x1c0
    bl _mkdir
    mov w8, #47
    strb w8, [x21]
5:  add x21, x21, #1
    b 4b
6:  mov x0, x19
    mov w1, #0x1c0
    bl _mkdir
    cbz w0, 7f
    bl ___error
    ldr w8, [x0]
    cmp w8, #17                     // EEXIST
    b.eq 7f
    LA x0, L_e_mkdir
    mov x1, x19
    bl _die_errno
7:  mov x0, x19
    LA x1, L_slash
    mov x2, #1024
    bl _strlcat
    mov x0, x19
    mov x1, x20
    mov x2, #1024
    bl _strlcat
    LEAVE

// make_addr(sockaddr_un *out /* 112 bytes */): the address of g_sockpath
.globl _make_addr
.p2align 2
_make_addr:
    ENTER
    mov x19, x0
    mov x1, #112
    bl _bzero
    mov w8, #106
    strb w8, [x19]                  // sun_len
    mov w8, #1
    strb w8, [x19, #1]              // AF_UNIX
    add x0, x19, #2
    LA x1, g_sockpath
    mov x2, #104
    bl _strlcpy
    cmp x0, #104
    b.lo 1f
    LA x0, L_e_long
    LA x1, g_sockpath
    LA x2, L_empty
    mov w3, #1
    bl _die3
1:  LEAVE

// sock_connect() -> fd connected to g_sockpath, or -1
.globl _sock_connect
.p2align 2
_sock_connect:
    ENTER
    sub sp, sp, #112
    mov x0, sp
    bl _make_addr
    mov w0, #1
    mov w1, #1
    mov w2, #0
    bl _socket
    mov w19, w0
    tbnz w19, #31, 2f
    mov w0, w19
    mov x1, sp
    mov w2, #106
    bl _connect
    cbz w0, 1f
    mov w0, w19
    bl _close
2:  mov w19, #-1
1:  mov w0, w19
    LEAVE

// set_level(name): g_level = 0..3, or exit 2
.p2align 2
_set_level:
    ENTER
    mov x19, x0
    mov x20, #0
    LA x1, L_ok
    bl _strcmp
    cbz w0, 1f
    mov x20, #1
    mov x0, x19
    LA x1, L_warn
    bl _strcmp
    cbz w0, 1f
    mov x20, #2
    mov x0, x19
    LA x1, L_err
    bl _strcmp
    cbz w0, 1f
    mov x20, #3
    mov x0, x19
    LA x1, L_run
    bl _strcmp
    cbz w0, 1f
    LA x0, L_e_level
    mov x1, x19
    LA x2, L_e_level2
    mov w3, #2
    bl _die3
1:  SG x20, g_level, x9
    LEAVE

// parse_say(count, argv): options into g_level / g_from, the words into g_raw / g_rawlen.
.globl _parse_say
.p2align 2
_parse_say:
    ENTER
    mov x19, x0                     // arguments left
    mov x20, x1                     // cursor
    mov x21, #0                     // seen "--": everything after is text
    LA x22, g_raw
    mov x23, #0                     // bytes of text
Lp_loop:
    cbz x19, Lp_done
    ldr x24, [x20], #8
    sub x19, x19, #1
    cbnz x21, Lp_text
    ldrb w8, [x24]
    cmp w8, #45
    b.ne Lp_text
    ldrb w8, [x24, #1]
    cbz w8, Lp_text                 // a lone "-" is a word
    mov x0, x24
    LA x1, L_dd
    bl _strcmp
    cbnz w0, 1f
    mov x21, #1
    b Lp_loop
1:  mov x0, x24
    LA x1, L_h
    bl _strcmp
    cbz w0, Lp_usage
    mov x0, x24
    LA x1, L_help
    bl _strcmp
    cbz w0, Lp_usage
    mov x0, x24
    LA x1, L_V
    bl _strcmp
    cbz w0, Lp_ver
    mov x0, x24
    LA x1, L_version
    bl _strcmp
    cbz w0, Lp_ver
    mov x0, x24
    LA x1, L_l
    bl _strcmp
    cbz w0, Lp_level_next
    mov x0, x24
    LA x1, L_level
    bl _strcmp
    cbz w0, Lp_level_next
    mov x0, x24
    LA x1, L_level_eq
    mov x2, #8
    bl _strncmp
    cbnz w0, 2f
    add x0, x24, #8
    bl _set_level
    b Lp_loop
2:  mov x0, x24
    LA x1, L_f
    bl _strcmp
    cbz w0, Lp_from_next
    mov x0, x24
    LA x1, L_from
    bl _strcmp
    cbz w0, Lp_from_next
    mov x0, x24
    LA x1, L_from_eq
    mov x2, #7
    bl _strncmp
    cbnz w0, 3f
    add x8, x24, #7
    SG x8, g_from, x9
    b Lp_loop
3:  LA x0, L_e_unexp
    mov x1, x24
    LA x2, L_e_tryhelp
    mov w3, #2
    bl _die3
Lp_level_next:
    cbz x19, Lp_novalue
    ldr x0, [x20], #8
    sub x19, x19, #1
    bl _set_level
    b Lp_loop
Lp_from_next:
    cbz x19, Lp_novalue
    ldr x8, [x20], #8
    sub x19, x19, #1
    SG x8, g_from, x9
    b Lp_loop
Lp_novalue:
    LA x0, L_e_value
    mov x1, x24
    LA x2, L_e_tryhelp
    mov w3, #2
    bl _die3
Lp_text:
    mov x9, #65000
    cbz x23, 4f
    cmp x23, x9
    b.hs Lp_loop
    mov w8, #0x20
    strb w8, [x22, x23]
    add x23, x23, #1
4:  ldrb w8, [x24], #1
    cbz w8, Lp_loop
    cmp x23, x9
    b.hs Lp_loop
    strb w8, [x22, x23]
    add x23, x23, #1
    b 4b
Lp_done:
    SG x23, g_rawlen, x9
    cbnz x23, 5f
    LA x0, L_e_nomsg
    LA x1, L_empty
    LA x2, L_empty
    mov w3, #2
    bl _die3
5:  LEAVE
Lp_usage:
    LA x19, L_usage
    b 6f
Lp_ver:
    LA x19, L_ver
6:  mov x0, x19
    bl _strlen
    mov x2, x0
    mov x1, x19
    mov w0, #1
    bl _write
    mov w0, #0
    bl _exit

// default_source() -> who is speaking: --from, else $BANNER_FROM, else the directory name
.globl _default_source
.p2align 2
_default_source:
    ENTER
    LG x0, g_from
    cbnz x0, 1f
    LA x0, L_from_env
    bl _getenv
    cbz x0, 2f
    ldrb w8, [x0]
    cbnz w8, 1f
2:  LA x0, g_cwd
    mov x1, #1024
    bl _getcwd
    cbnz x0, 3f
    LA x0, L_empty
    b 1f
3:  mov x19, x0
    mov w1, #47
    bl _strrchr
    cmp x0, #0
    csinc x0, x19, x0, eq
1:  LEAVE

// build_line() -> length of the request now in g_line
.p2align 2
_build_line:
    ENTER
    bl _default_source
    mov x19, x0
    bl _strlen
    mov x1, #4096
    cmp x0, x1
    csel x1, x0, x1, lo
    LA x20, g_line
    LG x8, g_level
    LA x9, L_levels
    ldrb w8, [x9, x8]
    strb w8, [x20]
    mov x0, x19
    add x2, x20, #1
    mov x3, #32
    bl _banner_clean
    add x21, x0, #1                 // offset of the separator
    mov w8, #0x1f
    strb w8, [x20, x21]
    add x21, x21, #1
    LA x0, g_raw
    LG x1, g_rawlen
    add x2, x20, x21
    mov x3, #400
    bl _banner_clean
    add x21, x21, x0
    mov w8, #10
    strb w8, [x20, x21]
    add x0, x21, #1
    LEAVE

// Starts the daemon detached: its own process group (no SIGHUP when the calling terminal
// closes), stdin and stdout on /dev/null, stderr appended to daemon.log (0600).
.p2align 2
_spawn_daemon:
    ENTER
    sub sp, sp, #64                 // 0 file actions, 8 attributes, 16 pid, 20 size, 32 argv[3]
    LA x0, g_logpath
    LA x1, L_logname
    bl _state_path
    mov x0, sp
    bl _posix_spawn_file_actions_init
    mov x0, sp
    mov w1, #0
    LA x2, L_devnull
    mov w3, #0                      // O_RDONLY
    mov w4, #0
    bl _posix_spawn_file_actions_addopen
    mov x0, sp
    mov w1, #1
    LA x2, L_devnull
    mov w3, #1                      // O_WRONLY
    mov w4, #0
    bl _posix_spawn_file_actions_addopen
    mov x0, sp
    mov w1, #2
    LA x2, g_logpath
    mov w3, #0x209                  // O_WRONLY | O_APPEND | O_CREAT
    mov w4, #0x180                  // 0600
    bl _posix_spawn_file_actions_addopen
    add x0, sp, #8
    bl _posix_spawnattr_init
    add x0, sp, #8
    mov w1, #2                      // POSIX_SPAWN_SETPGROUP
    bl _posix_spawnattr_setflags
    add x0, sp, #8
    mov w1, #0
    bl _posix_spawnattr_setpgroup
    mov w8, #1024
    str w8, [sp, #20]
    LA x0, g_exe
    add x1, sp, #20
    bl __NSGetExecutablePath
    cbz w0, 1f
    LA x0, L_e_exe
    LA x1, L_empty
    LA x2, L_empty
    mov w3, #1
    bl _die3
1:  LA x8, g_exe
    str x8, [sp, #32]
    LA x8, L_daemon
    str x8, [sp, #40]
    str xzr, [sp, #48]
    bl __NSGetEnviron
    ldr x5, [x0]
    add x0, sp, #16
    LA x1, g_exe
    mov x2, sp
    add x3, sp, #8
    add x4, sp, #32
    bl _posix_spawn
    cbz w0, 2f
    bl _strerror                    // posix_spawn returns the error, it does not set errno
    mov x1, x0
    LA x0, L_e_spawn
    LA x2, L_empty
    mov w3, #1
    bl _die3
2:  LEAVE

.globl _main
.p2align 2
_main:
    ENTER
    mov x19, x0
    mov x20, x1
    cmp x19, #2
    b.lo Lm_say
    ldr x21, [x20, #8]
    mov x0, x21
    LA x1, L_daemon
    bl _strcmp
    cbnz w0, 1f
    bl _daemon_run
1:  mov x0, x21
    LA x1, L_snap
    bl _strcmp
    cbnz w0, 2f
    sub x0, x19, #2
    add x1, x20, #16
    bl _snap_main
2:  mov x0, x21
    LA x1, L_quit
    bl _strcmp
    cbnz w0, Lm_say
    LA x0, g_sockpath
    LA x1, L_sockname
    bl _state_path
    bl _sock_connect
    mov w22, w0
    tbnz w22, #31, Lm_ok            // nothing running: already quit
    mov w8, #0x0a51                 // "Q\n"
    strh w8, [sp, #160]
    mov x23, #2
    add x24, sp, #160
    mov x26, #1                     // then wait for it to go
    b Lm_write
Lm_say:
    mov x26, #0
    sub x0, x19, #1
    add x1, x20, #8
    bl _parse_say
    bl _build_line
    mov x23, x0                     // bytes to send
    LA x24, g_line
    LA x0, g_sockpath
    LA x1, L_sockname
    bl _state_path
    bl _sock_connect
    mov w22, w0
    tbz w22, #31, Lm_write
    bl _spawn_daemon
    mov w25, #200                   // 200 x 50 ms
3:  mov w0, #50000
    bl _usleep
    bl _sock_connect
    mov w22, w0
    tbz w22, #31, Lm_write
    subs w25, w25, #1
    b.ne 3b
    LA x0, L_banner
    bl _eput
    LA x0, L_e_listen
    bl _eput
    LA x0, g_sockpath
    bl _eput
    LA x0, L_e_listen2
    bl _eput
    LA x0, g_logpath
    bl _eput
    LA x0, L_nl
    bl _eput
    mov w0, #1
    bl _exit
Lm_write:
    cbz x23, Lm_ok
    mov w0, w22
    mov x1, x24
    mov x2, x23
    bl _write
    cmp x0, #0
    b.gt 4f
    LA x0, L_e_send
    LA x1, g_sockpath
    bl _die_errno
4:  add x24, x24, x0
    sub x23, x23, x0
    b Lm_write
Lm_ok:
    cbz x26, 5f
    tbnz w22, #31, 5f
    mov w0, w22                     // quit returns once the daemon has closed the socket, so a
    add x1, sp, #160                // message sent straight after starts a fresh one instead of
    mov x2, #1                      // vanishing into the old one's last moments
    bl _read
5:  mov w0, #0
    bl _exit
