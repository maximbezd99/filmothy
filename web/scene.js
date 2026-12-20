// The board while it moves, drawn by the graphics card.
//
// Going through hundreds of elements with all their text for every frame is too
// much for a browser. So each item is drawn once into a picture ("card") that's
// kept on the graphics card; while the view changes, only the places of the cards
// do, and the elements are hidden. Once it stops they're back, the same as before:
// everything that can be done with an item still happens on its element.
//
// The dots and the zones' frames are always drawn here. Without WebGL 2 nothing
// of this is used, and the board is drawn by its elements alone (see app.js).

const scene = (() => {
  const canvas = $('#board-gl');
  const gl = !new URLSearchParams(location.search).has('noscene') && canvas.getContext('webgl2', { alpha: false, antialias: false, powerPreference: 'high-performance' });
  if (!gl) { canvas.remove(); return null; }
  $('#grid').hidden = true;

  const SMALL = 0.25;             // pixels per board unit of the copy every item on the page has
  const ROOM = coarse ? 60e6 : 220e6;   // bytes for the sharper copies (phones have less)
  const PAD = 10;                 // room around an item for its shadow
  let dpr = 1, W = 0, H = 0;      // of the canvas; W and H in screen pixels
  let awake = true;               // the elements are shown (the board is still)
  let lost = false;

  // ---------- drawing ----------

  const program = (vs, fs) => {
    const p = gl.createProgram();
    for (const [type, src] of [[gl.VERTEX_SHADER, vs], [gl.FRAGMENT_SHADER, fs]]) {
      const s = gl.createShader(type);
      gl.shaderSource(s, '#version 300 es\nprecision highp float;\n' + src);
      gl.compileShader(s);
      gl.attachShader(p, s);
    }
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error(gl.getProgramInfoLog(p) || 'shader');
    const u = {};
    for (let i = 0; i < gl.getProgramParameter(p, gl.ACTIVE_UNIFORMS); i++) { const n = gl.getActiveUniform(p, i).name; u[n] = gl.getUniformLocation(p, n); }
    return { p, u };
  };
  // A rectangle `box` (x, y, w, h in canvas pixels, from the top left).
  const CORNERS = `uniform vec4 box; uniform vec2 size; out vec2 at;
    void main() { vec2 c = vec2(gl_VertexID & 1, gl_VertexID >> 1); at = c; vec2 p = (box.xy + c * box.zw) / size * 2. - 1.; gl_Position = vec4(p.x, -p.y, 0, 1); }`;
  let cardP, dotP, zoneP;
  function setUp() {
    cardP = program(CORNERS, `uniform sampler2D tex; uniform vec2 look; in vec2 at; out vec4 o;
      void main() { vec4 c = texture(tex, at); o = vec4(mix(c.rgb, vec3(dot(c.rgb, vec3(.2126, .7152, .0722))), look.y), c.a) * look.x; }`);
    // Every other dot fades out as the view is zoomed out (`dot.z`), so that the density stays even.
    dotP = program(CORNERS, `uniform vec2 size_; uniform vec3 bg, ink; uniform vec2 from; uniform vec3 dots; in vec2 at; out vec4 o;
      void main() {
        vec2 q = (at * size_ - from) / dots.x, n = floor(q + .5), odd = mod(n, 2.);
        float d = length(q - n) * dots.x, a = clamp(dots.y - d + .5, 0., 1.) * (odd.x + odd.y > .5 ? dots.z : 1.);
        o = vec4(mix(bg, ink, a), 1);
      }`);
    zoneP = program(CORNERS, `uniform vec4 box_; uniform vec3 ink; uniform vec4 how; uniform vec2 from; in vec2 at; out vec4 o;
      void main() {   // how: line's opacity, fill's opacity, width, dash (0: none)
        vec2 p = at * box_.zw, h = box_.zw / 2.; float r = how.w > 0. ? 0. : min(how.z * 4., min(h.x, h.y));
        vec2 q = abs(p - h) - h + r; float d = length(max(q, 0.)) + min(max(q.x, q.y), 0.) - r;
        float line = clamp(d + how.z + .5, 0., 1.) * clamp(.5 - d, 0., 1.), fill = clamp(.5 - d, 0., 1.);
        if (how.w > 0.) { float along = min(p.x, box_.z - p.x) < min(p.y, box_.w - p.y) ? p.y : p.x; line *= step(fract(along / (how.w * 1.8)), .5556); }
        float a = max(line * how.x, fill * how.y); o = vec4(ink * a, a);
      }`);
    gl.bindVertexArray(gl.createVertexArray());
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
  }
  setUp();

  const rgb = (() => {   // '#rrggbb' -> [r, g, b], 0..1
    const known = new Map();
    return (c) => {
      let v = known.get(c);
      if (!v) { const n = parseInt(c.slice(1), 16); known.set(c, v = c.length === 7 && n >= 0 ? [(n >> 16) / 255, (n >> 8 & 255) / 255, (n & 255) / 255] : [.5, .5, .5]); }
      return v;
    };
  })();

  let theme = {};
  function readTheme() {
    const css = getComputedStyle(document.documentElement), v = (n) => css.getPropertyValue(n).trim();
    theme = { bg: v('--bg'), dot: v('--dot'), ink: v('--ink'), ink2: v('--ink-2'), dark: matchMedia('(prefers-color-scheme: dark)').matches, font: getComputedStyle(document.body).fontFamily };
  }
  readTheme();
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => { readTheme(); soon(); requestAnimationFrame(render); });

  function render() {
    if (lost || !vpRect.width || !vpRect.height) return;
    const want = Math.min(window.devicePixelRatio || 1, 2);
    if (want !== dpr || W !== vpRect.width || H !== vpRect.height) {
      dpr = want; W = vpRect.width; H = vpRect.height;
      canvas.width = Math.ceil(W * dpr); canvas.height = Math.ceil(H * dpr);
      canvas.style.width = canvas.width / dpr + 'px'; canvas.style.height = canvas.height / dpr + 'px';
    }
    const cw = canvas.width, ch = canvas.height;
    gl.viewport(0, 0, cw, ch);
    // the dots
    let L = GRID * view.s;
    while (L < 16) L *= 2;
    while (L >= 32) L /= 2;
    const mod = (a, n) => ((a % n) + n) % n;
    gl.disable(gl.BLEND);
    gl.useProgram(dotP.p);
    gl.uniform2f(dotP.u.size, cw, ch);
    gl.uniform2f(dotP.u.size_, cw, ch);
    gl.uniform4f(dotP.u.box, 0, 0, cw, ch);
    gl.uniform3fv(dotP.u.bg, rgb(theme.bg));
    gl.uniform3fv(dotP.u.ink, rgb(theme.dot));
    gl.uniform2f(dotP.u.from, (mod(view.x, 2 * L) - 2 * L) * dpr, (mod(view.y, 2 * L) - 2 * L) * dpr);
    gl.uniform3f(dotP.u.dots, L * dpr, 1.1 * dpr, (L - 16) / 16);
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    gl.enable(gl.BLEND);
    // the zones' frames
    gl.useProgram(zoneP.p);
    gl.uniform2f(zoneP.u.size, cw, ch);
    for (const n of zoneLayer.children) {
      const b = n._box;
      if (!b) continue;
      const x = (b.x * view.s + view.x) * dpr, y = (b.y * view.s + view.y) * dpr, w = b.w * view.s * dpr, h = b.h * view.s * dpr;
      if (x > cw || y > ch || x + w < 0 || y + h < 0) continue;
      const skip = n.classList.contains('skip');
      gl.uniform4f(zoneP.u.box, x, y, w, h);
      gl.uniform4f(zoneP.u.box_, x, y, w, h);
      gl.uniform3fv(zoneP.u.ink, rgb(n._color || '#888888'));
      gl.uniform4f(zoneP.u.how, n.classList.contains('selected') ? 1 : .55, skip ? 0 : .05, 1.5 * dpr, skip ? 5 * dpr : 0);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }
    if (!awake || covering) drawCards(cw, ch); else drawn.clear();
  }

  function drawCards(cw, ch) {
    gl.useProgram(cardP.p);
    gl.uniform2f(cardP.u.size, cw, ch);
    const at = placed(), vx = Math.round(at.x * dpr), vy = Math.round(at.y * dpr);
    drawn.clear();
    const k = view.s * dpr, x0 = -view.x / view.s, y0 = -view.y / view.s, x1 = x0 + W / view.s, y1 = y0 + H / view.s;
    const missing = [];
    for (const it of sorted()) {
      const b = boxes.get(it.id);
      if (!b || b.x0 > x1 + PAD || b.x1 < x0 - PAD || b.y0 > y1 + PAD || b.y1 < y0 - PAD || (awake ? ready(it) : shown.has(it.id))) continue;
      const c = cards.get(it.id), t = c && (c.big && (c.big.k < k * 2.5 || !c.small) ? c.big : c.small || c.big);
      if (!t) { missing.push(it); continue; }
      t.used = frame;
      gl.bindTexture(gl.TEXTURE_2D, t.tex);
      drawn.add(it.id);
      // Made for just this size: pixel on pixel, so it's as sharp as the page's own.
      if (t.k === k) gl.uniform4f(cardP.u.box, Math.floor((it.x - PAD) * k) + vx, Math.floor((it.y - PAD) * k) + vy, t.w, t.h);
      else gl.uniform4f(cardP.u.box, ((it.x - PAD - t.px / t.k) * view.s + view.x) * dpr, ((it.y - PAD - t.py / t.k) * view.s + view.y) * dpr, t.w / t.k * k, t.h / t.k * k);
      gl.uniform2f(cardP.u.look, isDisabled(it) ? .5 : 1, isDisabled(it) ? .85 : 0);
      gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
    }
    frame++;
    // Not made yet (moved far, or just opened): the ones on screen first.
    const t0 = performance.now();
    if (awake) return;
    for (const it of missing) { make(it, SMALL); if (performance.now() - t0 > 4) break; }
    if (missing.length) again();
    else if (view.s === lastS) sharpen();   // (not during a zoom: they'd be the wrong size at once)
    lastS = view.s;
  }
  const drawn = new Set();   // ids of the items drawn here the last time
  let lastS = 0, sharpenAt = 0;
  // Moving on and on: sharper cards for what comes into view, a little at a time.
  function sharpen() {
    if (performance.now() - sharpenAt < 30) return;
    prepare(2);
    sharpenAt = performance.now();
  }
  let frame = 0, asked = false;
  function again() {
    if (asked) return;
    asked = true;
    requestAnimationFrame(() => { asked = false; if (!awake) render(); });
  }

  let order_ = null;   // the items, lowest first
  function sorted() {
    return order_ ||= [...items.values()].sort((a, b) => (a.z || 0) - (b.z || 0) || order.get(a.id) - order.get(b.id));
  }

  // ---------- cards ----------

  const cards = new Map();   // item id -> { sig, small, big }: textures
  let bytes = 0;             // of the big ones
  const pad2d = document.createElement('canvas');
  const g = pad2d.getContext('2d');

  const signature = (it) => [it.w, it.font, it.text, it.caption, it.file, it.url, it.poster, it.iw, it.ih, it.seconds, theme.dark].join('\u0001');

  function drop(t, big) {
    if (!t) return;
    gl.deleteTexture(t.tex);
    if (big) bytes -= t.w * t.h * 4;
  }
  function forget(id) {
    const c = cards.get(id);
    if (c) { drop(c.small); drop(c.big, true); cards.delete(id); }
  }

  // Pictures come as they're needed, unpacked outside the page's own thread.
  const pics = new Map();    // url -> { bmp, used } or { wait }
  let loading = 0;
  function picture(url) {
    const p = pics.get(url);
    if (p) { p.used = performance.now(); return p.bmp || null; }
    if (loading >= 6) return null;
    loading++;
    const q = { used: performance.now() };
    pics.set(url, q);
    const img = new Image();
    img.src = url;
    img.decode().then(() => createImageBitmap(img)).then((bmp) => { q.bmp = bmp; }, () => { q.failed = true; }).finally(() => {
      loading--;
      soon(0);
      const old = [...pics].filter(([, v]) => v.bmp).sort((a, b) => a[1].used - b[1].used);
      for (const [u, v] of old.slice(0, Math.max(0, old.length - 24))) { v.bmp.close(); pics.delete(u); }
    });
    return null;
  }

  // Break text into lines the way the page does (pre-wrap, overflow-wrap: anywhere).
  function lines(text, width) {
    const out = [];
    for (const para of text.split('\n')) {
      let line = '', w = 0;
      for (const word of para.match(/\s+|[^\s\-–—]*[\-–—]+|[^\s\-–—]+/g) || []) {
        const ww = g.measureText(word).width;
        if (/^\s/.test(word)) { line += word; w += ww; continue; }   // (spaces hang over the edge)
        if (w + ww > width + .01 && line.trim()) { out.push(line); line = ''; w = 0; }
        if (ww > width) {
          for (const ch of word) {
            const cw = g.measureText(ch).width;
            if (w + cw > width && line) { out.push(line); line = ''; w = 0; }
            line += ch; w += cw;
          }
        } else { line += word; w += ww; }
      }
      out.push(line);
    }
    return out;
  }

  // Browsers put lines and the edges of pictures on whole pixels before the zoom
  // (Safari: on those of the screen).
  const grain = /Chrome\//.test(navigator.userAgent) ? 1 : Math.max(1, Math.round(window.devicePixelRatio || 1));
  const snap = (v) => Math.round(v * grain) / grain;
  const spaced = 'letterSpacing' in g;
  function setFont(weight, size, spacing) {
    g.font = `${weight} ${size}px ${theme.font}`;
    if (spaced) g.letterSpacing = spacing + 'px';
  }
  // How far down each line of text stands: asked of the page, once for each size, as
  // browsers round this in their own ways.
  const standing = new Map();   // weight|size -> [first line, second, ...]
  function baselines(weight, size, lead, count) {
    const key = weight + '|' + size;
    let v = standing.get(key);
    if (!v || v.length < count) {
      const box = el('div'), n = Math.max(16, count * 2);
      box.style.cssText = `position:absolute;left:0;top:0;visibility:hidden;white-space:pre;font:${weight} ${size}px/${lead / size} ${theme.font}`;
      const marks = Array.from({ length: n }, (_, i) => {
        const mark = el('span');
        mark.style.cssText = 'display:inline-block;width:0;height:0';
        box.append((i ? '\n' : '') + 'x', mark);
        return mark;
      });
      document.body.append(box);
      const top = box.getBoundingClientRect().top;
      v = marks.map((m) => m.getBoundingClientRect().bottom - top);
      box.remove();
      standing.set(key, v);
    }
    return v;
  }
  function write(text, x, y, width, size, lead, weight, color, spacing, top) {
    setFont(weight, size, spacing);
    g.fillStyle = color;
    const list = lines(text, width);
    const down = baselines(weight, size, lead, list.length);
    list.forEach((l, i) => g.fillText(l, x, snap(top + y + down[i]) - top));
    if (spaced) g.letterSpacing = '0px';
    return list.length;
  }

  // Its height, from its own lines: the page may not have drawn it yet.
  function heightOfCard(it) {
    if (it.kind === 'text') {
      const f = it.font || 28;
      setFont(450, f, -.02 * f);
      return lines(it.text || '', it.w).length * f * 1.2 + 4;
    }
    if (!it.caption) return pictureHeight(it);
    setFont(400, 13, 0);
    return pictureHeight(it) + 10 + lines(it.caption, it.w - 4).length * 18.85;
  }

  // Draw an item at `k` pixels per board unit. False if its picture isn't there yet.
  // `big`: the sharp one for the present zoom (which may be as small as the small one).
  function make(it, k, big, want = k) {
    const sig = signature(it);
    let c = cards.get(it.id);
    if (c && c.sig !== sig) { forget(it.id); c = null; }
    let src = null;
    if (it.kind !== 'text') {
      const need = it.w * k, w = need <= 480 ? 480 : need <= 960 ? 960 : it.kind === 'video' ? 960 : 1920;
      const base = it.kind === 'video' ? it.poster && fileUrl(it.poster) : it.url && !it.file ? null : fileUrl(it.file);
      if (it.kind === 'image' && !base) { const el = nodes.get(it.id)?.querySelector('img'); src = el?.complete && el.naturalWidth ? el : null; }
      else if (base) { src = picture(it.kind === 'image' && (!it.iw || w >= it.iw) ? base : base + '?w=' + w); if (!src && !pics.get(base + '?w=' + w)?.failed && !pics.get(base)?.failed) return false; }
    }
    // Its place between two pixels is the one it has on the screen.
    const part = (v) => (big ? v * k - Math.floor(v * k) : 0), ox = part(it.x - PAD), oy = part(it.y - PAD);
    const max = 4096, tw = Math.ceil((it.w + 2 * PAD) * k + ox), th = Math.ceil((heightOfCard(it) + 2 * PAD) * k + oy);
    if (tw > max || th > max) { if (!big) return false; return make(it, k / 2, big, want); }
    if (pad2d.width !== tw) pad2d.width = tw;
    if (pad2d.height !== th) pad2d.height = th;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, tw, th);
    g.setTransform(k, 0, 0, k, PAD * k + ox, PAD * k + oy);
    if (it.kind === 'text') {
      const f = it.font || 28;
      write(it.text || '', 0, 2, it.w, f, f * 1.2, 450, theme.ink, -.02 * f, it.y);
    } else {
      const h = pictureHeight(it);
      const ax = snap(it.x) - it.x, ay = snap(it.y) - it.y, aw = snap(it.x + it.w) - snap(it.x), ah = snap(it.y + h) - snap(it.y);
      const shape = () => { g.beginPath(); g.roundRect(ax, ay, aw, ah, 3); };
      g.fillStyle = it.kind === 'video' ? '#111111' : theme.bg;
      for (const [y, blur, a] of theme.dark ? [[1, 2, .3], [2, 8, .2]] : [[1, 2, .06], [2, 8, .05]]) {
        g.shadowColor = theme.dark ? `rgba(0,0,0,${a})` : `rgba(40,35,25,${a})`;
        g.shadowOffsetY = y * k; g.shadowBlur = blur * k;
        shape(); g.fill();
      }
      g.shadowColor = 'transparent';
      g.save();
      shape(); g.clip();
      g.imageSmoothingQuality = 'high';
      if (src) {
        const sw = src.naturalWidth || src.width, sh = src.naturalHeight || src.height, z = Math.max(aw / sw, ah / sh);
        g.drawImage(src, ax + (aw - sw * z) / 2, ay + (ah - sh * z) / 2, sw * z, sh * z);
      }
      if (it.kind === 'video') {
        const u = Math.min(1 / view.s, it.w / 170);
        g.fillStyle = 'rgba(150,150,150,.55)';
        g.fillRect(0, h - 3 * u, it.w, 3 * u);
        g.fillStyle = 'rgba(0,0,0,.5)';
        g.beginPath(); g.arc(it.w / 2, h / 2, 26, 0, 7); g.fill();
        if (it.seconds) {
          const s = clockTime(it.seconds);
          g.font = `400 11.5px ${theme.font}`;
          const w = g.measureText(s).width + 14;
          g.beginPath(); g.roundRect(it.w - 8 - w, 8, w, 21.25, 10.6); g.fill();
          g.fillStyle = '#fff'; g.textBaseline = 'middle'; g.fillText(s, it.w - 1 - w, 19.1); g.textBaseline = 'alphabetic';
        }
        g.translate(it.w / 2 - 11, h / 2 - 11); g.scale(22 / 24, 22 / 24);
        g.fillStyle = g.strokeStyle = '#fff'; g.lineWidth = 1.6; g.lineJoin = g.lineCap = 'round';
        const p = playPath(); g.fill(p); g.stroke(p);
      }
      g.restore();
      if (it.caption) write(it.caption, 2, h + 10, it.w - 4, 13, 18.85, 400, theme.ink2, 0, it.y);
    }
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, pad2d);
    if (!big) gl.generateMipmap(gl.TEXTURE_2D);   // (the sharp ones are never shown much smaller)
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, big ? gl.LINEAR : gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    const t = { tex, w: tw, h: th, k, want, px: ox, py: oy, x: it.x, y: it.y, used: frame };
    c = cards.get(it.id) || { sig, small: null, big: null };
    c.sig = sig;
    if (big) { drop(c.big, true); c.big = t; bytes += tw * th * 4; } else { drop(c.small); c.small = t; }
    cards.set(it.id, c);
    return true;
  }
  let play_ = null;
  const playPath = () => play_ ||= new Path2D(/ d="([^"]+)"/.exec(ICONS.play)?.[1] || 'M8 5l11 7-11 7z');

  // ---------- getting them ready, in spare moments ----------

  let timer = 0;
  function soon(ms = 250) {
    if (timer && ms) return;
    clearTimeout(timer);
    timer = setTimeout(() => { timer = 0; if (awake) prepare(); }, ms || 8);
  }

  function prepare(limit = 8) {
    if (lost || !board || !W || document.hidden) return;
    const t0 = performance.now();
    const px = W / view.s, py = H / view.s, x0 = -view.x / view.s, y0 = -view.y / view.s;
    const cx = x0 + px / 2, cy = y0 + py / 2, k = view.s * dpr;
    const todo = [];
    for (const it of items.values()) {
      const b = boxes.get(it.id);
      if (!b) continue;
      const c = cards.get(it.id), dx = Math.max(b.x0 - cx, cx - b.x1, 0) / px, dy = Math.max(b.y0 - cy, cy - b.y1, 0) / py, far = Math.max(dx, dy);
      const fresh = c && c.sig === signature(it);
      if (c && !fresh) forget(it.id);
      if (!fresh || !c.small) todo.push([far, it, SMALL, false]);
      if (far < 1.6 && !(fresh && c.big?.want === k && c.big.x === it.x && c.big.y === it.y)) todo.push([far + 1, it, k, true]);
    }
    for (const id of cards.keys()) if (!items.has(id)) forget(id);
    todo.sort((a, b) => a[0] - b[0]);
    let left = false;
    for (const [, it, size, big] of todo) {
      if (performance.now() - t0 > limit) { left = true; break; }
      if (!make(it, size, big)) left ||= loading < 6;
    }
    // Too much: the sharp ones that weren't seen for longest go.
    if (bytes > ROOM) {
      const old = [...cards.values()].filter((c) => c.big).sort((a, b) => a.big.used - b.big.used);
      for (const c of old) { if (bytes < ROOM * .8) break; drop(c.big, true); c.big = null; }
    }
    if (left && awake) soon(16);
  }

  // ---------- asleep and awake ----------

  const shown = new Set();   // items whose elements stay: selected, playing, being edited
  function sleep() {
    order_ = null;
    shown.clear();
    for (const id of keptDrawn()) shown.add(id);
    for (const n of world.querySelectorAll('.vid.started, .vid.playing')) shown.add(n.closest('.item').dataset.id);
    for (const id of shown) nodes.get(id)?.classList.add('stays');
    awake = false;
    covering = 0;
    world.classList.remove('covered');
    world.classList.toggle('partly', shown.size > 0 || world.contains(document.activeElement) || !!world.querySelector(':scope > :not(.item)'));
    world.classList.add('asleep');
  }
  let woke = 0;
  function wake() {
    awake = true;
    woke = performance.now();
    world.classList.remove('asleep');
    for (const id of shown) nodes.get(id)?.classList.remove('stays');
    soon(60);
    covering = performance.now();
    world.classList.add('covered');
    cover();
  }

  // Back to the elements. The card of each item is drawn until its element is there
  // with its picture, and not after: both at once would make text look bolder.
  let covering = 0, coverAsked = false;
  const unpacked = new WeakMap();   // img -> the address it's ready with
  function ready(it) {
    const node = nodes.get(it.id);
    if (!node) return false;
    if (it.kind === 'text') return true;
    if (it.kind === 'video') return !node.querySelector('.vid.waiting');
    const img = node.querySelector('img'), src = img?.getAttribute('src');
    if (!src) return !!img?.classList.contains('loaded');
    if (unpacked.get(img) === src) return true;
    if (img.complete) img.decode().catch(() => {}).then(() => { unpacked.set(img, src); });
    return false;
  }
  function cover() {
    if (!awake || !covering) return;
    render();
    const done = !toDraw.length && !drawn.size;
    if (done || performance.now() - covering > 4000) {
      covering = 0;
      world.classList.remove('covered');
      render();
    } else if (!coverAsked) {
      coverAsked = true;
      requestAnimationFrame(() => { coverAsked = false; cover(); });
    }
  }

  canvas.addEventListener('webglcontextlost', (e) => { e.preventDefault(); lost = true; if (!awake) wake(); cards.clear(); bytes = 0; });
  canvas.addEventListener('webglcontextrestored', () => { lost = false; setUp(); render(); soon(); });
  hooks.itemRender.push(() => { order_ = null; soon(); });
  hooks.pageShown.push(() => { order_ = null; soon(50); });
  hooks.boardShown.push(() => { order_ = null; soon(50); });

  return {
    render,
    // The view changed: called for every step of a movement.
    // True if it's drawn here now, and the page needn't be.
    moved() { if (awake && !lost && drag?.type !== 'move' && drag?.type !== 'resize') sleep(); render(); return !awake; },
    covers: () => !lost && cards.size >= items.size * .9 && covering > 0 && performance.now() - woke < 300,
    stopped() { if (!awake) wake(); },
    cover,   // (elements were added)
    drawn,
    // Pressed while it's hidden: the elements are needed now.
    hurry() { if (awake) return false; wake(); woke = 0; return true; },
    stats: () => ({ cards: cards.size, big: [...cards.values()].filter((c) => c.big).length, mb: Math.round(bytes / 1e6), awake, pics: pics.size, loading }),
    heightOfCard,
  };
})();
