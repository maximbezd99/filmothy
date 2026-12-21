// Draws an item into a picture ("card") for the graphics card: see scene.js.
//
// This file runs in two places. In a worker it does all of this away from the page's
// own thread, so that making cards never holds up a movement. Where a browser can't
// do that (no OffscreenCanvas there, or other fonts than the page has), the page runs
// the same code itself.

export const CARD_PAD = 10;   // room around an item for its shadow

// `emit(result, source)`: a card is done (`source`: a canvas, to be used at once), or failed.
// `room`: bytes for pictures that were unpacked.
export function cardMaker(emit, room) {
  const pad = typeof OffscreenCanvas !== 'undefined' ? new OffscreenCanvas(1, 1) : document.createElement('canvas');
  // (not drawn by the graphics card: that's busy with the board, and would have to be waited for)
  const g = pad.getContext('2d', { willReadFrequently: true });
  if (!g) return null;
  const spaced = 'letterSpacing' in g;
  let font = 'sans-serif', spacing = 0;

  function setFont(weight, size, space) {
    g.font = `${weight} ${size}px ${font}`;
    spacing = space;
    if (spaced) g.letterSpacing = space + 'px';
  }
  const wide = (s) => g.measureText(s).width + (spaced ? 0 : spacing * s.length);

  // ---------- pictures: unpacked by the browser on the side, and kept for a while ----------

  const pics = new Map();   // url -> { bmp: promise, bytes, used, users }
  let now = 0;
  async function withPicture(url, use) {
    let p = pics.get(url);
    if (!p) {
      p = { bytes: 0, users: 0, bmp: fetch(url).then((r) => { if (!r.ok) throw new Error(r.status); return r.blob(); }).then((b) => createImageBitmap(b)) };
      p.bmp.then((b) => { p.bytes = b.width * b.height * 4; }, () => { if (pics.get(url) === p) pics.delete(url); });
      pics.set(url, p);
    }
    p.used = ++now;
    p.users++;
    try { use(await p.bmp); } finally {
      p.users--;
      // Only so many bytes of them are kept: a phone has little memory to spare.
      let all = 0;
      for (const [u, v] of [...pics].sort((a, b) => b[1].used - a[1].used)) {
        all += v.bytes;
        if (all > room && v.bytes && !v.users) { pics.delete(u); v.bmp.then((b) => b.close()); }
      }
    }
  }

  // ---------- text ----------

  // Break text into lines the way the page does (pre-wrap, overflow-wrap: anywhere).
  function lines(text, width) {
    const out = [];
    for (const para of text.replace(/\n$/, '').split('\n')) {   // (a last line break starts no line)
      let line = '', w = 0;
      for (const word of para.match(/\s+|[^\s\-–—]*[\-–—]+|[^\s\-–—]+/g) || []) {
        const ww = wide(word);
        if (/^\s/.test(word)) { line += word; w += ww; continue; }   // (spaces hang over the edge)
        if (w + ww > width + .01 && line.trim()) { out.push(line); line = ''; w = 0; }
        if (ww > width) {
          for (const ch of word) {
            const cw = wide(ch);
            if (w + cw > width && line) { out.push(line); line = ''; w = 0; }
            line += ch; w += cw;
          }
        } else { line += word; w += ww; }
      }
      out.push(line);
    }
    return out;
  }

  function fill(l, x, y) {
    if (spaced || !spacing) { g.fillText(l, x, y); return; }
    let before = '';   // (a browser that can't space letters itself)
    for (const ch of l) { g.fillText(ch, x + wide(before), y); before += ch; }
  }

  // Browsers put lines and the edges of pictures on whole pixels before the zoom
  // (Safari: on those of the screen), so it depends on where the item is.
  const snapTo = (grain) => (v) => Math.round(v * grain) / grain;

  // `down`: how far down each line stands, as the page says (more lines follow evenly).
  const standing = (down, i) => (i < down.length ? down[i]
    : down.at(-1) + (i - down.length + 1) * (down.at(-1) - down[0]) / Math.max(1, down.length - 1));

  const size = (j) => {   // -> [height, lines]
    if (j.kind === 'text') { setFont(450, j.font, -.02 * j.font); const l = lines(j.text, j.w); return [l.length * j.font * 1.2 + 4, l]; }
    if (!j.text) return [j.h, []];
    setFont(400, 13, 0);
    const l = lines(j.text, j.w - 4);
    return [j.h + 10 + l.length * 18.85, l];
  };

  // ---------- one card ----------

  function draw(j, src) {
    const { theme } = j, snap = snapTo(j.grain);
    const [height, text] = size(j);
    let k = j.k;
    const part = (v) => (j.big ? v * k - Math.floor(v * k) : 0);   // its place between two pixels is the one on the screen
    let ox, oy, tw, th;
    for (;; k /= 2) {   // (a huge one, zoomed in a lot: not quite sharp, then)
      ox = part(j.x - CARD_PAD); oy = part(j.y - CARD_PAD);
      tw = Math.ceil((j.w + 2 * CARD_PAD) * k + ox); th = Math.ceil((height + 2 * CARD_PAD) * k + oy);
      if (tw <= 4096 && th <= 4096) break;
    }
    if (pad.width !== tw) pad.width = tw;
    if (pad.height !== th) pad.height = th;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, tw, th);
    g.setTransform(k, 0, 0, k, CARD_PAD * k + ox, CARD_PAD * k + oy);
    g.textBaseline = 'alphabetic';
    const write = (x, y, color) => { g.fillStyle = color; text.forEach((l, i) => fill(l, x, snap(j.y + y + standing(j.down, i)) - j.y)); };
    if (j.kind === 'text') { setFont(450, j.font, -.02 * j.font); write(0, 2, theme.ink); }
    else {
      const h = j.h, ax = snap(j.x) - j.x, ay = snap(j.y) - j.y, aw = snap(j.x + j.w) - snap(j.x), ah = snap(j.y + h) - snap(j.y);
      const shape = () => { g.beginPath(); g.roundRect(ax, ay, aw, ah, 3); };
      g.fillStyle = j.kind === 'video' ? '#111111' : theme.bg;
      if (!j.flat) {
        for (const [y, blur, a] of theme.dark ? [[1, 2, .3], [2, 8, .2]] : [[1, 2, .06], [2, 8, .05]]) {
          g.shadowColor = theme.dark ? `rgba(0,0,0,${a})` : `rgba(40,35,25,${a})`;
          g.shadowOffsetY = y * k; g.shadowBlur = blur * k;
          shape(); g.fill();
        }
        g.shadowColor = 'transparent';
      } else if (j.kind === 'video') { shape(); g.fill(); }
      g.save();
      shape(); g.clip();
      g.imageSmoothingQuality = 'high';
      if (src) {
        const z = Math.max(aw / src.width, ah / src.height);
        g.drawImage(src, ax + (aw - src.width * z) / 2, ay + (ah - src.height * z) / 2, src.width * z, src.height * z);
      }
      if (j.kind === 'video') {
        const u = Math.min(j.inv, j.w / 170);
        g.fillStyle = 'rgba(150,150,150,.55)';
        g.fillRect(0, h - 3 * u, j.w, 3 * u);
        g.fillStyle = 'rgba(0,0,0,.5)';
        g.beginPath(); g.arc(j.w / 2, h / 2, 26, 0, 7); g.fill();
        if (j.time) {
          setFont(400, 11.5, 0);
          const w = g.measureText(j.time).width + 14;
          g.beginPath(); g.roundRect(j.w - 8 - w, 8, w, 21.25, 10.6); g.fill();
          g.fillStyle = '#fff'; g.textBaseline = 'middle'; g.fillText(j.time, j.w - 1 - w, 19.1); g.textBaseline = 'alphabetic';
        }
        g.translate(j.w / 2 - 11, h / 2 - 11); g.scale(22 / 24, 22 / 24);
        g.fillStyle = '#fff'; g.beginPath(); g.moveTo(8, 5.5); g.lineTo(8, 18.5); g.lineTo(18.5, 12); g.closePath(); g.fill();
      }
      g.restore();
      if (text.length) { setFont(400, 13, 0); write(2, h + 10, theme.ink2); }
    }
    emit({ n: j.n, w: tw, h: th, k, px: ox, py: oy, height }, pad);
  }

  // A zone's name.
  function drawLabel(j) {
    const k = j.k;
    setFont(600, 12.5, 0);
    const room = j.max - 22 - (j.skip ? 20 : 0);
    let s = j.text, w = g.measureText(s).width;
    if (w > room) { while (s && g.measureText(s + '…').width > room) s = s.slice(0, -1); s = s.trimEnd() + '…'; w = g.measureText(s).width; }
    const all = Math.min(j.max, w + 22 + (j.skip ? 20 : 0)), tw = Math.ceil(all * k), th = Math.ceil(26 * k);
    pad.width = tw; pad.height = th;
    g.setTransform(k, 0, 0, k, 0, 0);
    g.fillStyle = j.fill; g.beginPath(); g.roundRect(0, 0, all, 26, 13); g.fill();
    setFont(600, 12.5, 0);
    g.fillStyle = g.strokeStyle = j.ink;
    g.textBaseline = 'alphabetic';
    if (j.skip) {
      g.save(); g.translate(11, 6); g.scale(14 / 24, 14 / 24);
      g.lineWidth = 1.6; g.lineCap = g.lineJoin = 'round';
      for (const d of j.skip) g.stroke(new Path2D(d));
      g.restore();
    }
    g.fillText(s, 11 + (j.skip ? 20 : 0), j.down);
    emit({ n: j.n, w: tw, h: th, k }, pad);
  }

  return {
    async make(j) {
      font = j.theme.font;
      if (j.label) { drawLabel(j); return; }
      let done = false;
      const go = (src) => {
        done = true;
        font = j.theme.font;
        try { draw(j, src); } catch (err) { emit({ n: j.n, failed: true, why: String(err) }); }
      };
      for (const url of [j.url, j.url2]) if (url && !done) try { await withPicture(url, go); } catch {}
      if (done) return;
      if (j.url && j.kind === 'image') emit({ n: j.n, failed: true }); else go(null);
    },
    heightOf(j) { font = j.theme.font; return size(j)[0]; },
    // How wide some text is: the same here as in the page?
    probe(f) { font = f; setFont(450, 100, -2); return wide('Hamburgefonstiv 0123 — Wäg'); },
  };
}

if (typeof document === 'undefined') {
  let maker;
  onmessage = ({ data }) => {
    if (data.probe) maker = cardMaker((r, pad) => {
      const bmp = pad && pad.transferToImageBitmap();
      if (bmp) r.bmp = bmp;
      postMessage(r, bmp ? [bmp] : []);
    }, data.room);
    if (data.probe) postMessage({ probe: maker ? maker.probe(data.probe) : -1 });
    else maker.make(data);
  };
}
