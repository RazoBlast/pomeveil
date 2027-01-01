uniform sampler2D source;
uniform vec2 size;
out vec4 color;
void main() {
    float noise = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - .5;
    color = vec4(textureLod(source, gl_FragCoord.xy / size, 0.).rgb + noise / 255., 1.);
}
