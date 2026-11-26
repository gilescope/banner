// Drives the pure routines in msg.s through the C ABI. Mirrors the Rust tests in src/msg.rs.
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

struct seg { uint32_t kind, off, len, url_off, url_len; };
size_t banner_clean(const char *in, size_t len, char *out, size_t max_chars);
size_t banner_segments(const char *text, size_t len, struct seg *segs, size_t max_segs, char *buf, size_t cap);
size_t banner_plan(double text_w, double track_w, double *legs);

static int failed;
#define CHECK(cond, ...) do { if (!(cond)) { failed++; printf("FAIL %s:%d: ", __FILE__, __LINE__); printf(__VA_ARGS__); printf("\n"); } } while (0)

static void expect_clean(const char *in, size_t max, const char *want) {
    char out[8192];
    size_t n = banner_clean(in, strlen(in), out, max);
    CHECK(n == strlen(want) && memcmp(out, want, n) == 0, "clean(%s, %zu): expected \"%s\", found \"%.*s\"", in, max, want, (int)n, out);
}

static struct seg segs[64];
static char buf[4096];
static size_t nseg;

static void split(const char *text) { nseg = banner_segments(text, strlen(text), segs, 64, buf, sizeof buf); }

static void expect_seg(size_t i, uint32_t kind, const char *label, const char *url) {
    CHECK(i < nseg, "segment %zu missing (found %zu)", i, nseg);
    if (i >= nseg) return;
    struct seg s = segs[i];
    CHECK(s.kind == kind, "segment %zu: expected kind %u, found %u", i, kind, s.kind);
    CHECK(s.len == strlen(label) && memcmp(buf + s.off, label, s.len) == 0, "segment %zu: expected label \"%s\", found \"%.*s\"", i, label, (int)s.len, buf + s.off);
    CHECK(s.url_len == strlen(url) && memcmp(buf + s.url_off, url, s.url_len) == 0, "segment %zu: expected url \"%s\", found \"%.*s\"", i, url, (int)s.url_len, buf + s.url_off);
}

static int near(double a, double b) { return fabs(a - b) < 1e-4; }

static void expect_leg(const double *legs, size_t i, double from, double to, double secs) {
    const double *l = legs + 3 * i;
    CHECK(near(l[0], from) && near(l[1], to) && near(l[2], secs), "leg %zu: expected (%g -> %g, %g s), found (%g -> %g, %g s)", i, from, to, secs, l[0], l[1], l[2]);
}

int main(void) {
    const double REST = 18, SCROLL = 420, READ = 170, ZOOM = 2600, STILL = 180;
    double legs[15];

    // plain_text_is_one_segment
    split("build green");
    CHECK(nseg == 1, "expected 1 segment, found %zu", nseg);
    expect_seg(0, 0, "build green", "");

    // link_is_split_out_and_trailing_punctuation_stays_plain
    split("PR up: https://github.com/o/r/pull/7. Review?");
    CHECK(nseg == 3, "expected 3 segments, found %zu", nseg);
    expect_seg(0, 0, "PR up:", "");
    expect_seg(1, 1, "github.com/o/r/pull/7 ↗", "https://github.com/o/r/pull/7");
    expect_seg(2, 0, ". Review?", "");

    // runs of spaces collapse; a trailing slash leaves the label but stays in the url
    split("a   b http://x.io/ c");
    CHECK(nseg == 3, "expected 3 segments, found %zu", nseg);
    expect_seg(0, 0, "a b", "");
    expect_seg(1, 1, "x.io ↗", "http://x.io/");
    expect_seg(2, 0, "c", "");

    // only_http_schemes_become_links
    const char *plain[] = {"file:///etc/passwd", "javascript:alert(1)", "myapp://x", "https://", "ssh://h", "http://", "https://)"};
    for (size_t i = 0; i < sizeof plain / sizeof *plain; i++) {
        split(plain[i]);
        CHECK(nseg == 1, "%s must stay plain: found %zu segments", plain[i], nseg);
        expect_seg(0, 0, plain[i], "");
    }

    // a full output never overruns: the tail is dropped, nothing lands past `cap`
    memset(buf, 0x55, sizeof buf);
    nseg = banner_segments("aa bb cc", 8, segs, 64, buf, 16);
    CHECK(nseg == 1, "small buffer: expected 1 segment, found %zu", nseg);
    expect_seg(0, 0, "aa bb", "");
    for (size_t i = 16; i < 64; i++) CHECK(buf[i] == 0x55, "byte %zu past the 16-byte cap was written", i);
    nseg = banner_segments("a http://x.io/a b http://y.io/b", 31, segs, 2, buf, sizeof buf);
    CHECK(nseg == 2, "two-segment cap: expected 2 segments, found %zu", nseg);

    // sanitise_strips_controls_and_caps_length
    expect_clean("a\x1b[31mb", 32, "a [31mb");
    expect_clean("x\n\ty", 400, "x y");
    expect_clean("  lead and  trail \r\n", 400, "lead and trail");
    expect_clean("nb\xc2\xa0sp\xe2\x80\xa8line\xc2\x85nel", 400, "nb sp line nel");
    expect_clean("", 400, "");
    expect_clean("abcdef", 4, "abc…");
    expect_clean("abcd", 4, "abcd");
    {
        char in[2 * 450 + 1], out[2 * 450 + 8], want[2 * 399 + 4];
        for (int i = 0; i < 450; i++) memcpy(in + 2 * i, "é", 2);
        in[900] = 0;
        for (int i = 0; i < 399; i++) memcpy(want + 2 * i, "é", 2);
        memcpy(want + 798, "…", 4);
        size_t n = banner_clean(in, 900, out, 400);
        CHECK(n == 801 && memcmp(out, want, 801) == 0, "450 x é capped at 400: expected 399 x é + ellipsis (801 bytes), found %zu bytes", n);
    }

    // a_message_that_fits_scrolls_in_pauses_then_zooms_off
    CHECK(banner_plan(300, 1200, legs) == 3, "a message that fits has 3 legs");
    expect_leg(legs, 0, 1200, REST, (1200 - REST) / SCROLL);
    expect_leg(legs, 1, REST, REST, 300 / STILL + 2);
    expect_leg(legs, 2, REST, -300, (REST + 300) / ZOOM);
    CHECK(legs[8] < 0.2, "the exit is a zoom, not a scroll");

    // the_pause_is_the_reading_time_or_a_second_at_least_plus_the_linger
    banner_plan(900, 1200, legs);
    expect_leg(legs, 1, REST, REST, 900 / STILL + 2);
    banner_plan(40, 1200, legs);
    expect_leg(legs, 1, REST, REST, 1 + 2);

    // a_message_too_wide_also_crawls_to_its_end_and_pauses_there
    double tail = 1200 - REST - 2000;
    CHECK(banner_plan(2000, 1200, legs) == 5, "a message too wide has 5 legs");
    expect_leg(legs, 0, 1200, REST, (1200 - REST) / SCROLL);
    expect_leg(legs, 1, REST, REST, 1);
    expect_leg(legs, 2, REST, tail, (REST - tail) / READ);
    expect_leg(legs, 3, tail, tail, 1 + 2);
    expect_leg(legs, 4, tail, -2000, (tail + 2000) / ZOOM);

    // no leg is instantaneous
    banner_plan(0, REST, legs);
    CHECK(near(legs[2], 0.05), "a zero-length move still takes 0.05 s, found %g", legs[2]);

    printf(failed ? "%d FAILED\n" : "all msg tests passed\n", failed);
    return failed != 0;
}
