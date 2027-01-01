// The backdrop every glass surface bends: painted once, then only when it changes.
uniform vec2 size;
uniform vec3 warm, sky, vivid, deep;
uniform float dark;
uniform int style;
uniform sampler2D picture;
uniform float aspect;
out vec4 color;

float luma(vec3 c) { return dot(c, vec3(.2126, .7152, .0722)); }
vec3 linear(vec3 c) { return pow(max(c, 0.), vec3(2.2)); }

// Overlapping folded sheets, each lit along its leading edge.
vec3 ribbons(vec2 p, float wide) {
    float slant = p.x / wide;
    vec3 c = mix(warm, sky, smoothstep(.05, .95, slant * .62 + p.y * .55));
    for (int i = 0; i < 6; i++) {
        float n = float(i);
        float curve = .30 + n * .17
            - .62 * pow(max(slant - .06 * n, 0.), 1.35)
            + .15 * sin(slant * 3.1 + n * 1.25 + .5)
            + .05 * sin(slant * 7. - n * 2.1);
        float s = p.y - curve;
        float sheet = smoothstep(-.0025, .0025, s);
        float edge = exp(-max(s, 0.) * 26.);
        float body = exp(-max(s, 0.) * 5.2);
        vec3 tone = mix(deep, vivid, body);
        tone = mix(tone, sky, body * body * .55 * (.55 + .45 * sin(slant * 4. + n)));
        tone = mix(tone, mix(sky, vec3(1.), .55 * (1. - dark)), edge * .75);
        float fall = exp(-max(-s, 0.) * 15.) * .20;
        c = mix(c * (1. - fall), tone, sheet * (.96 - n * .035));
    }
    return c;
}

// Bold discs seen through reeded glass.
vec3 fluted(vec2 p, float wide) {
    float reeds = 46.;
    float f = fract(p.y * reeds);
    float bend = (f - .5) * (f - .5) * 4.;
    vec2 q = p + vec2((bend - .35) * .075, 0.);
    float r = length(q - vec2(wide * .66, .46));
    vec3 c = mix(sky, warm, smoothstep(.6, 1.5, r));
    c = mix(vivid, c, smoothstep(.50, .53, r));
    c = mix(mix(deep, vivid, .25), c, smoothstep(.27, .30, r));
    c = mix(warm, c, smoothstep(.105, .125, r));
    return c * (.93 + .10 * sin(f * 3.14159));
}

vec3 calm(vec2 p, float wide) {
    vec3 c = mix(warm, sky, smoothstep(0., 1.1, p.y * .7 + p.x / wide * .4));
    c = mix(c, vivid, .62 * exp(-3.2 * pow(length(p - vec2(wide * .9, .12)), 2.)));
    return mix(c, deep, .55 * exp(-3.4 * pow(length(p - vec2(wide * .25, 1.08)), 2.)));
}

vec3 photo(vec2 uv, float wide) {
    vec2 q = uv - .5;
    if (wide > aspect) q.y *= aspect / wide; else q.x *= wide / aspect;
    vec3 original = texture(picture, q + .5).rgb;
    return mix(original, mix(deep, sky, luma(original)), .20);
}

// Text sits straight on the backdrop, so its brightness stays in a readable range.
vec3 readable(vec3 c) {
    const float floor_ = .27, ceiling = .10;
    vec3 v = linear(c);
    float l = luma(v);
    vec3 tone = mix(vec3(1.), linear(sky), .72);
    vec3 light = l < floor_ ? mix(v, tone, (floor_ - l) / max(luma(tone) - l, .01)) : v;
    vec3 night = l > ceiling ? v * ceiling / l : v;
    return pow(mix(light, night, dark), vec3(1. / 2.2));
}

void main() {
    vec2 uv = vec2(gl_FragCoord.x, size.y - gl_FragCoord.y) / size;
    float wide = size.x / size.y;
    vec2 p = vec2(uv.x * wide, uv.y);
    vec3 c = style == 0 ? ribbons(p, wide)
           : style == 1 ? fluted(p, wide)
           : style == 2 ? calm(p, wide)
           : photo(uv, wide);
    color = vec4(readable(c), 1.);
}
