// `page.dots`: gap, radius, how visible every other one is. What `how` and `more` say depends on
// the thing drawn: see `card` and `frame`, and fillThings in render.js.
export const SHADERS = /* wgsl */`
  struct Page { size: vec2f, start: vec2f, bg: vec4f, ink: vec4f, dots: vec4f }
  @group(0) @binding(0) var<uniform> page: Page;
  @group(0) @binding(1) var samp: sampler;
  @group(1) @binding(0) var tex: texture_2d<f32>;

  struct In {
    @builtin(vertex_index) i: u32,
    @location(0) box: vec4f, @location(1) ink: vec4f, @location(2) how: vec4f, @location(3) more: vec4f,
  }
  struct Out {
    @builtin(position) pos: vec4f,
    @location(0) at: vec2f, @location(1) @interpolate(flat) size: vec2f,
    @location(2) @interpolate(flat) ink: vec4f, @location(3) @interpolate(flat) how: vec4f, @location(4) @interpolate(flat) more: vec4f,
  }

  @vertex fn corner(v: In) -> Out {
    let c = vec2f(f32(v.i & 1u), f32(v.i >> 1u));
    let p = (v.box.xy + c * v.box.zw) / page.size * 2. - 1.;
    return Out(vec4f(p.x, -p.y, 0, 1), c, v.box.zw, v.ink, v.how, v.more);
  }

  @vertex fn all(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32(i & 1u) * 4. - 1., f32(i >> 1u) * 4. - 1., 0, 1);
  }

  @fragment fn dots(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let q = (pos.xy - page.start) / page.dots.x;
    let n = floor(q + .5);
    let odd = n - 2. * floor(n / 2.);
    let a = clamp(page.dots.y - length(q - n) * page.dots.x + .5, 0., 1.) * select(1., page.dots.z, odd.x + odd.y > .5);
    return vec4f(mix(page.bg.rgb, page.ink.rgb, a), 1);
  }

  // how: opacity, greyness, whether it's shown much smaller than it is
  @fragment fn card(v: Out) -> @location(0) vec4f {
    let d = fwidth(v.at) * .25 * v.how.z;
    var c = textureSampleLevel(tex, samp, v.at, 0.);
    if (v.how.z > 0.) {
      c = (textureSampleLevel(tex, samp, v.at + d, 0.) + textureSampleLevel(tex, samp, v.at - d, 0.)
        + textureSampleLevel(tex, samp, v.at + vec2f(d.x, -d.y), 0.) + textureSampleLevel(tex, samp, v.at + vec2f(-d.x, d.y), 0.)) / 4.;
    }
    return vec4f(mix(c.rgb, vec3f(dot(c.rgb, vec3f(.2126, .7152, .0722))), v.how.y), c.a) * v.how.x;
  }

  // how: the line's opacity, the fill's, the line's width, its dashes (0: none); more: radius
  @fragment fn frame(v: Out) -> @location(0) vec4f {
    let p = v.at * v.size;
    let h = v.size / 2.;
    let r = min(v.more.x, min(h.x, h.y));
    let q = abs(p - h) - h + r;
    let d = length(max(q, vec2f(0))) + min(max(q.x, q.y), 0.) - r;
    var line = clamp(d + v.how.z + .5, 0., 1.) * clamp(.5 - d, 0., 1.);
    let fill = clamp(.5 - d, 0., 1.);
    if (v.how.w > 0.) {
      let along = select(p.x, p.y, min(p.x, v.size.x - p.x) < min(p.y, v.size.y - p.y));
      line *= step(fract(along / (v.how.w * 1.8)), .5556);
    }
    let a = max(line * v.how.x, fill * v.how.y);
    return vec4f(v.ink.rgb * a, a);
  }
`;
