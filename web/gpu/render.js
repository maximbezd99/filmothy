// Puts the board's parts on the screen with the graphics card, through WebGPU: pictures
// (items, names of zones) and simple shapes (dots, frames). scene.js says what there is
// to draw. Browsers have WebGPU only on https:// and localhost.
//
// A frame is: dots { x, y, gap, r, fine }, colors, and a list of things, lowest first:
//   { tex, x, y, w, h, alpha, gray, small }                        a picture
//   { x, y, w, h, ink, line, fill, width, dash, radius }           a frame
// all in pixels of the canvas.

export async function boardRenderer(canvas, onLost) {
  const adapter = await navigator.gpu?.requestAdapter({ powerPreference: 'high-performance' });
  if (!adapter) return null;
  const device = await adapter.requestDevice();
  const format = navigator.gpu.getPreferredCanvasFormat();
  const FLOATS = 16;

  const code = /* wgsl */`
    struct Page { size: vec2f, start: vec2f, bg: vec4f, ink: vec4f, dots: vec4f }   // dots: gap, radius, how visible every other one is
    @group(0) @binding(0) var<uniform> page: Page;
    @group(0) @binding(1) var samp: sampler;
    @group(1) @binding(0) var tex: texture_2d<f32>;
    struct In { @builtin(vertex_index) i: u32, @location(0) box: vec4f, @location(1) ink: vec4f, @location(2) how: vec4f, @location(3) more: vec4f }
    struct Out { @builtin(position) pos: vec4f, @location(0) at: vec2f, @location(1) @interpolate(flat) size: vec2f,
      @location(2) @interpolate(flat) ink: vec4f, @location(3) @interpolate(flat) how: vec4f, @location(4) @interpolate(flat) more: vec4f }
    @vertex fn corner(v: In) -> Out {
      let c = vec2f(f32(v.i & 1u), f32(v.i >> 1u));
      let p = (v.box.xy + c * v.box.zw) / page.size * 2. - 1.;
      return Out(vec4f(p.x, -p.y, 0, 1), c, v.box.zw, v.ink, v.how, v.more);
    }
    @vertex fn all(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f { return vec4f(f32(i & 1u) * 4. - 1., f32(i >> 1u) * 4. - 1., 0, 1); }
    @fragment fn dots(@builtin(position) pos: vec4f) -> @location(0) vec4f {
      let q = (pos.xy - page.start) / page.dots.x; let n = floor(q + .5); let odd = n - 2. * floor(n / 2.);
      let a = clamp(page.dots.y - length(q - n) * page.dots.x + .5, 0., 1.) * select(1., page.dots.z, odd.x + odd.y > .5);
      return vec4f(mix(page.bg.rgb, page.ink.rgb, a), 1);
    }
    @fragment fn card(v: Out) -> @location(0) vec4f {   // how: opacity, greyness, shown much smaller than it is
      let d = fwidth(v.at) * .25 * v.how.z;
      var c = textureSampleLevel(tex, samp, v.at, 0.);
      if (v.how.z > 0.) {
        c = (textureSampleLevel(tex, samp, v.at + d, 0.) + textureSampleLevel(tex, samp, v.at - d, 0.)
          + textureSampleLevel(tex, samp, v.at + vec2f(d.x, -d.y), 0.) + textureSampleLevel(tex, samp, v.at + vec2f(-d.x, d.y), 0.)) / 4.;
      }
      return vec4f(mix(c.rgb, vec3f(dot(c.rgb, vec3f(.2126, .7152, .0722))), v.how.y), c.a) * v.how.x;
    }
    @fragment fn frame(v: Out) -> @location(0) vec4f {   // how: the line's opacity, the fill's, width, dash (0: none); more: radius
      let p = v.at * v.size; let h = v.size / 2.; let r = min(v.more.x, min(h.x, h.y));
      let q = abs(p - h) - h + r; let d = length(max(q, vec2f(0))) + min(max(q.x, q.y), 0.) - r;
      var line = clamp(d + v.how.z + .5, 0., 1.) * clamp(.5 - d, 0., 1.); let fill = clamp(.5 - d, 0., 1.);
      if (v.how.w > 0.) { let along = select(p.x, p.y, min(p.x, v.size.x - p.x) < min(p.y, v.size.y - p.y)); line *= step(fract(along / (v.how.w * 1.8)), .5556); }
      let a = max(line * v.how.x, fill * v.how.y); return vec4f(v.ink.rgb * a, a);
    }`;
  const module = device.createShaderModule({ code });
  const pageLayout = device.createBindGroupLayout({ entries: [
    { binding: 0, visibility: GPUShaderStage.VERTEX | GPUShaderStage.FRAGMENT, buffer: {} },
    { binding: 1, visibility: GPUShaderStage.FRAGMENT, sampler: {} }] });
  const texLayout = device.createBindGroupLayout({ entries: [{ binding: 0, visibility: GPUShaderStage.FRAGMENT, texture: {} }] });
  const over = { srcFactor: 'one', dstFactor: 'one-minus-src-alpha' };
  const buffers = [{ arrayStride: FLOATS * 4, stepMode: 'instance', attributes: [0, 1, 2, 3].map((i) => ({ shaderLocation: i, offset: i * 16, format: 'float32x4' })) }];
  const pipeline = (vs, fs, groups, blend, vertexBuffers, topology) => device.createRenderPipelineAsync({
    layout: device.createPipelineLayout({ bindGroupLayouts: groups }),
    vertex: { module, entryPoint: vs, buffers: vertexBuffers },
    fragment: { module, entryPoint: fs, targets: [{ format, ...(blend && { blend: { color: over, alpha: over } }) }] },
    primitive: { topology },
  });
  const [dotP, cardP, frameP] = await Promise.all([
    pipeline('all', 'dots', [pageLayout], false, [], 'triangle-list'),
    pipeline('corner', 'card', [pageLayout, texLayout], true, buffers, 'triangle-strip'),
    pipeline('corner', 'frame', [pageLayout], true, buffers, 'triangle-strip'),
  ]);

  const ctx = canvas.getContext('webgpu');
  if (!ctx) return null;
  ctx.configure({ device, format, alphaMode: 'opaque' });

  const pageData = new Float32Array(16), pageBuffer = device.createBuffer({ size: 64, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
  const page = device.createBindGroup({ layout: pageLayout, entries: [
    { binding: 0, resource: { buffer: pageBuffer } },
    { binding: 1, resource: device.createSampler({ magFilter: 'linear', minFilter: 'linear' }) }] });
  let room = 0, data, things;
  function makeRoom(n) {
    if (n <= room) return;
    room = Math.max(256, n * 2);
    data = new Float32Array(room * FLOATS);
    things?.destroy();
    things = device.createBuffer({ size: data.byteLength, usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST });
  }
  let gone = false;
  device.lost.then(() => { if (!gone) { gone = true; onLost(); } });

  return {
    upload(src, w, h) {
      const tex = device.createTexture({ size: [w, h], format: 'rgba8unorm', usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST | GPUTextureUsage.RENDER_ATTACHMENT });
      device.queue.copyExternalImageToTexture({ source: src }, { texture: tex, premultipliedAlpha: true }, [w, h]);
      return { tex, bind: device.createBindGroup({ layout: texLayout, entries: [{ binding: 0, resource: tex.createView() }] }) };
    },
    free(t) { t.tex.destroy(); },
    draw({ bg, ink, dots }, list) {
      if (gone) return;
      pageData.set([canvas.width, canvas.height, dots.x, dots.y, ...bg, 1, ...ink, 1, dots.gap, dots.r, dots.fine, 0]);
      device.queue.writeBuffer(pageBuffer, 0, pageData);
      makeRoom(list.length);
      let o = 0;
      for (const q of list) {
        data[o] = q.x; data[o + 1] = q.y; data[o + 2] = q.w; data[o + 3] = q.h;
        if (q.tex) { data[o + 8] = q.alpha; data[o + 9] = q.gray; data[o + 10] = q.small ? 1 : 0; }
        else {
          data[o + 4] = q.ink[0]; data[o + 5] = q.ink[1]; data[o + 6] = q.ink[2];
          data[o + 8] = q.line; data[o + 9] = q.fill; data[o + 10] = q.width; data[o + 11] = q.dash; data[o + 12] = q.radius;
        }
        o += FLOATS;
      }
      if (o) device.queue.writeBuffer(things, 0, data, 0, o);
      const enc = device.createCommandEncoder();
      const pass = enc.beginRenderPass({ colorAttachments: [{ view: ctx.getCurrentTexture().createView(), loadOp: 'clear', storeOp: 'store' }] });
      pass.setBindGroup(0, page);
      pass.setPipeline(dotP);
      pass.draw(3);
      if (list.length) pass.setVertexBuffer(0, things);
      for (let i = 0, was = null; i < list.length; i++) {
        const t = list[i].tex, p = t ? cardP : frameP;
        if (p !== was) pass.setPipeline(was = p);
        if (t) pass.setBindGroup(1, t.bind);
        pass.draw(4, 1, 0, i);
      }
      pass.end();
      device.queue.submit([enc.finish()]);
    },
    lose() { device.destroy(); },   // (for tests)
  };
}
