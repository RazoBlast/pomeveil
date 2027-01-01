// One direction of a separable Gaussian.
uniform sampler2D source;
uniform vec2 stride;
uniform vec2 size;
uniform float sigma;
uniform float level;
out vec4 color;

void main() {
    vec2 uv = gl_FragCoord.xy / size;
    vec3 sum = textureLod(source, uv, level).rgb;
    float weight = 1.;
    int reach = int(min(ceil(sigma * 3.), 96.));
    for (int i = 1; i <= reach; i++) {
        float x = float(i);
        float w = exp(-.5 * x * x / (sigma * sigma));
        sum += w * (textureLod(source, uv + stride * x, level).rgb
                  + textureLod(source, uv - stride * x, level).rgb);
        weight += 2. * w;
    }
    color = vec4(sum / weight, 1.);
}
