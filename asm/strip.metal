// The whole strip in one fragment shader over one quad: no vertex buffer, no blending
// state, one texture. Apple GPUs are tile-based deferred renderers, so a single opaque
// full-target primitive with a don't-care load is the cheapest frame there is - no tile
// is loaded, none is shaded twice.
//
// Everything is in pixels with the origin top-left. Colours are premultiplied sRGB.
#include <metal_stdlib>
using namespace metal;

struct U {
    float4 accent;
    float4 bg;
    float4 a;   // strip width, strip height, tag width, end width
    float4 b;   // text x within the track, text width, tag label width, end label width
    float4 c;   // edge fade width, pixels per point, opacity, atlas row height
};

struct V {
    float4 pos [[position]];
};

vertex V vs(uint vid [[vertex_id]]) {
    V o;
    o.pos = float4(float(vid & 1) * 2.0 - 1.0, float(vid >> 1) * 2.0 - 1.0, 0.0, 1.0);
    return o;
}

// One row of the atlas, filtered along x only: the text moves sideways by fractions of a
// pixel, never vertically. `x` is in pixels from the label's left edge, `w` its width.
static float4 texel(texture2d<float> t, float x, float row, float y, float w) {
    float s = x - 0.5;
    float i0 = floor(s);
    float f = s - i0;
    uint yy = uint(row + y);
    float4 p0 = (i0 >= 0.0 && i0 < w) ? t.read(uint2(uint(i0), yy)) : float4(0.0);
    float4 p1 = (i0 >= -1.0 && i0 + 1.0 < w) ? t.read(uint2(uint(i0 + 1.0), yy)) : float4(0.0);
    return mix(p0, p1, f);
}

static float4 over(float4 src, float4 dst) {
    return src + dst * (1.0 - src.a);
}

fragment float4 fs(V in [[stage_in]], constant U &u [[buffer(0)]], texture2d<float> atlas [[texture(0)]]) {
    float2 p = in.pos.xy;
    float2 size = u.a.xy;
    float tag_w = u.a.z, end_w = u.a.w, row = u.c.w;
    float4 accent = float4(u.accent.rgb, 1.0);
    float4 col = u.bg;

    if (p.x < tag_w) {
        float x0 = floor((tag_w - u.b.z) * 0.5);
        col = over(texel(atlas, p.x - x0, 0.0, p.y, u.b.z), accent);
    } else if (p.x >= size.x - end_w) {
        float x0 = size.x - end_w + floor((end_w - u.b.w) * 0.5);
        col = over(texel(atlas, p.x - x0, row, p.y, u.b.w), col);
    } else {
        float tx = p.x - tag_w;
        float track = size.x - tag_w - end_w;
        float fade = saturate(min(tx, track - tx) / u.c.x);
        col = over(texel(atlas, tx - u.b.x, 2.0 * row, p.y, u.b.y) * fade, col);
    }

    // Hairlines top and bottom, each with a glow falling off into the strip.
    float d = min(p.y, size.y - p.y);
    float sigma = 3.5 * u.c.y;
    float glow = 0.5 * exp(-(d * d) / (2.0 * sigma * sigma));
    col = over(accent * glow, col);
    col = mix(col, accent, saturate(1.5 * u.c.y - d + 0.5));
    return col * u.c.z;
}
