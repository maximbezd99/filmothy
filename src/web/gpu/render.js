// Puts the board's parts on the screen through WebGPU: pictures and simple shapes.

import { SHADERS } from './shaders.js';

// A frame is dots { x, y, gap, r, fine }, colors, and a list of things, lowest first, in pixels
// of the canvas:
//   { tex, x, y, w, h, alpha, gray, small }                a picture
//   { x, y, w, h, ink, line, fill, width, dash, radius }   a frame

const FLOATS = 16;   // per thing

// `onLost`: the graphics card was taken away. null if there's none.
export async function boardRenderer(canvas, onLost) {
  const adapter = await navigator.gpu?.requestAdapter({ powerPreference: 'high-performance' });
  if (!adapter) return null;
  const device = await adapter.requestDevice();
  const format = navigator.gpu.getPreferredCanvasFormat();
  const layouts = bindLayouts(device), pipelines = await buildPipelines(device, format, layouts);
  const ctx = canvas.getContext('webgpu');
  if (!ctx) return null;
  ctx.configure({ device, format, alphaMode: 'opaque' });
  return new Renderer(ctx, device, layouts, pipelines, onLost);
}

function bindLayouts(device) {
  return {
    page: device.createBindGroupLayout({ entries: [
      { binding: 0, visibility: GPUShaderStage.VERTEX | GPUShaderStage.FRAGMENT, buffer: {} },
      { binding: 1, visibility: GPUShaderStage.FRAGMENT, sampler: {} }] }),
    tex: device.createBindGroupLayout({ entries: [{ binding: 0, visibility: GPUShaderStage.FRAGMENT, texture: {} }] }),
  };
}

async function buildPipelines(device, format, layouts) {
  const module = device.createShaderModule({ code: SHADERS });
  const over = { srcFactor: 'one', dstFactor: 'one-minus-src-alpha' };
  const attributes = [0, 1, 2, 3].map((i) => ({ shaderLocation: i, offset: i * 16, format: 'float32x4' }));
  const things = [{ arrayStride: FLOATS * 4, stepMode: 'instance', attributes }];
  const pipeline = (vertex, fragment, groups, onTop) => device.createRenderPipelineAsync({
    layout: device.createPipelineLayout({ bindGroupLayouts: groups }),
    vertex: { module, entryPoint: vertex, buffers: onTop ? things : [] },
    fragment: { module, entryPoint: fragment, targets: [{ format, ...(onTop && { blend: { color: over, alpha: over } }) }] },
    primitive: { topology: onTop ? 'triangle-strip' : 'triangle-list' },
  });
  const [dots, card, frame] = await Promise.all([
    pipeline('all', 'dots', [layouts.page], false),
    pipeline('corner', 'card', [layouts.page, layouts.tex], true),
    pipeline('corner', 'frame', [layouts.page], true),
  ]);
  return { dots, card, frame };
}

class Renderer {
  constructor(ctx, device, layouts, pipelines, onLost) {
    Object.assign(this, { ctx, device, layouts, pipelines, lost: false, room: 0, data: null, things: null });
    this.pageData = new Float32Array(16);
    this.pageBuffer = device.createBuffer({ size: 64, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
    this.page = device.createBindGroup({ layout: layouts.page, entries: [
      { binding: 0, resource: { buffer: this.pageBuffer } },
      { binding: 1, resource: device.createSampler({ magFilter: 'linear', minFilter: 'linear' }) }] });
    device.lost.then(() => { this.lost = true; onLost(); });
  }

  upload(source, w, h) {
    const { device } = this;
    const usage = GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST | GPUTextureUsage.RENDER_ATTACHMENT;
    const texture = device.createTexture({ size: [w, h], format: 'rgba8unorm', usage });
    device.queue.copyExternalImageToTexture({ source }, { texture, premultipliedAlpha: true }, [w, h]);
    const bind = device.createBindGroup({ layout: this.layouts.tex, entries: [{ binding: 0, resource: texture.createView() }] });
    return { texture, bind };
  }

  free(tex) { tex.texture.destroy(); }

  draw({ bg, ink, dots }, list) {
    if (this.lost) return;
    const { device, ctx, pipelines } = this, { width, height } = ctx.canvas;
    this.pageData.set([width, height, dots.x, dots.y, ...bg, 1, ...ink, 1, dots.gap, dots.r, dots.fine, 0]);
    device.queue.writeBuffer(this.pageBuffer, 0, this.pageData);
    this.makeRoom(list.length);
    fillThings(this.data, list);
    if (list.length) device.queue.writeBuffer(this.things, 0, this.data, 0, list.length * FLOATS);

    const commands = device.createCommandEncoder();
    const pass = commands.beginRenderPass({
      colorAttachments: [{ view: ctx.getCurrentTexture().createView(), loadOp: 'clear', storeOp: 'store' }],
    });
    pass.setBindGroup(0, this.page);
    pass.setPipeline(pipelines.dots);
    pass.draw(3);
    if (list.length) pass.setVertexBuffer(0, this.things);
    let set = null;
    list.forEach(({ tex }, i) => {
      const p = tex ? pipelines.card : pipelines.frame;
      if (p !== set) pass.setPipeline(set = p);
      if (tex) pass.setBindGroup(1, tex.bind);
      pass.draw(4, 1, 0, i);
    });
    pass.end();
    device.queue.submit([commands.finish()]);
  }

  makeRoom(n) {
    if (n <= this.room) return;
    this.room = Math.max(256, n * 2);
    this.data = new Float32Array(this.room * FLOATS);
    this.things?.destroy();
    this.things = this.device.createBuffer({ size: this.data.byteLength, usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST });
  }

  lose() { this.device.destroy(); }   // (for tests)
}

function fillThings(data, list) {
  let o = 0;
  for (const q of list) {
    data[o] = q.x; data[o + 1] = q.y; data[o + 2] = q.w; data[o + 3] = q.h;
    if (q.tex) {
      data[o + 8] = q.alpha; data[o + 9] = q.gray; data[o + 10] = q.small ? 1 : 0;
    } else {
      data[o + 4] = q.ink[0]; data[o + 5] = q.ink[1]; data[o + 6] = q.ink[2];
      data[o + 8] = q.line; data[o + 9] = q.fill; data[o + 10] = q.width; data[o + 11] = q.dash; data[o + 12] = q.radius;
    }
    o += FLOATS;
  }
}
