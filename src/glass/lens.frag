// A slab of glass: the blurred backdrop, saturated, bent at the bevel and lit at the rim.
uniform sampler2D sharp;
uniform sampler2D soft;
uniform vec2 size;      // logical pixels
uniform float scale;
uniform vec4 shape;     // centre, half extent
uniform float radius;
uniform float saturation;
uniform float refraction;
uniform float specular;
uniform float tint;
uniform float shade;
uniform float lift;
uniform vec3 body;
uniform float dark;
out vec4 color;

float field(vec2 p) {
    vec2 q = abs(p) - shape.zw + radius;
    return length(max(q, 0.)) + min(max(q.x, q.y), 0.) - radius;
}
vec2 normal(vec2 p) {
    vec2 q = abs(p) - shape.zw + radius;
    vec2 g = q.x > 0. && q.y > 0. ? q / max(length(q), 1e-4)
           : q.x > q.y ? vec2(1., 0.) : vec2(0., 1.);
    return g * vec2(p.x < 0. ? -1. : 1., p.y < 0. ? -1. : 1.);
}
vec3 through(vec2 at, float clarity) {
    vec2 uv = vec2(at.x, size.y - at.y) / size;
    uv = clamp(uv, .001, .999);
    return mix(texture(soft, uv).rgb, textureLod(sharp, uv, 1.).rgb, clarity);
}

void main() {
    vec2 at = vec2(gl_FragCoord.x / scale, size.y - gl_FragCoord.y / scale);
    vec2 p = at - shape.xy;
    float d = field(p);
    float inside = clamp(.5 - d * scale, 0., 1.);

    float drop = field(p - vec2(0., 7.));
    float shadow = shade * (.62 * exp(-pow(max(drop, 0.) / 15., 2.)) + .38 * exp(-max(d, 0.) / 3.));
    if (inside <= 0.) {
        color = vec4(0., 0., 0., shadow);
        return;
    }

    vec2 n = normal(p);
    float bevel = min(30., min(shape.z, shape.w) * .8);
    float t = clamp(1. + d / bevel, 0., 1.);
    float slope = 1. - sqrt(max(1. - t * t, 0.));
    float bend = refraction * 118. * slope;
    float clarity = refraction * .9 * smoothstep(.25, 1., t);

    vec3 c;
    c.r = through(at - n * bend * .90, clarity).r;
    c.g = through(at - n * bend, clarity).g;
    c.b = through(at - n * bend * 1.12, clarity).b;

    float grey = dot(c, vec3(.2126, .7152, .0722));
    c = clamp(mix(vec3(grey), c, saturation), 0., 1.);
    c = mix(c, body, tint * (1. - .30 * slope * refraction));
    c += lift * mix(.07, .055, dark);

    // Light from the upper left catches the near rim and, more faintly, the far one.
    float facing = dot(n, normalize(vec2(-.55, -.84)));
    float catch_ = pow(max(facing, 0.), 1.6) + .55 * pow(max(-facing, 0.), 2.2);
    float line = smoothstep(1.7, .35, -d);
    float glow = pow(t, 5.) * .16;
    float rim = specular * (line * (.10 + .90 * catch_) + glow * catch_);
    vec3 light = mix(vec3(1.), clamp(c * 1.5 + .22, 0., 1.), .28);
    c = mix(c, light, clamp(rim * mix(.95, .62, dark), 0., 1.));
    c -= (1. - dark) * specular * .05 * line * (1. - catch_);

    float noise = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - .5;
    c += noise / 255.;
    color = vec4(c * inside, inside + shadow * (1. - inside));
}
