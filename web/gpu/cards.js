// Makes cards in a worker, or in the page where a worker can't (no OffscreenCanvas, or other fonts than the page).

import { Painter } from './paint.js';

// `emit(result, canvas)`: a card is done (the canvas is to be used at once), or failed.
// `room`: bytes for pictures that were unpacked.
export class CardMaker {
  constructor(emit, room) {
    this.emit = emit;
    this.painter = new Painter();
    this.pictures = new Pictures(room);
  }

  async make(job) {
    const { painter } = this;
    painter.pen.family = job.theme.font;
    if (job.label) return this.emit(painter.zoneName(job), painter.canvas);
    let done = false;
    const paint = (picture) => {
      done = true;
      painter.pen.family = job.theme.font;
      try { this.emit(painter.item(job, picture), painter.canvas); } catch (err) { this.emit({ n: job.n, failed: true, why: String(err) }); }
    };
    for (const url of [job.url, job.fallback]) if (url && !done) try { await this.pictures.use(url, paint); } catch {}
    if (done) return;
    if (job.url && job.kind === 'image') this.emit({ n: job.n, failed: true }); else paint(null);
  }

  heightOf(job) {
    this.painter.pen.family = job.theme.font;
    return this.painter.layout(job).height;
  }

  // How wide some text is, to compare a worker's letters with the page's; -1: it can't draw.
  probe(font) {
    const { pen } = this.painter;
    if (!pen) return -1;
    pen.family = font;
    pen.set(450, 100, -2);
    return pen.width('Hamburgefonstiv 0123 — Wäg');
  }
}

// Pictures unpacked by the browser on the side, and kept for a while: `room` bytes of them.
class Pictures {
  constructor(room) {
    this.room = room;
    this.kept = new Map();   // url -> { bitmap: promise, bytes, used, users }
    this.now = 0;
  }

  async use(url, draw) {
    const p = this.kept.get(url) || this.load(url);
    p.used = ++this.now;
    p.users++;
    try { draw(await p.bitmap); } finally {
      p.users--;
      this.tidy();
    }
  }

  load(url) {
    const p = { bytes: 0, users: 0, bitmap: unpack(url) };
    p.bitmap.then((b) => { p.bytes = b.width * b.height * 4; }, () => { if (this.kept.get(url) === p) this.kept.delete(url); });
    this.kept.set(url, p);
    return p;
  }

  tidy() {
    let all = 0;
    for (const [url, p] of [...this.kept].sort((a, b) => b[1].used - a[1].used)) {
      all += p.bytes;
      if (all > this.room && p.bytes && !p.users) { this.kept.delete(url); p.bitmap.then((b) => b.close()); }
    }
  }
}

async function unpack(url) {
  const r = await fetch(url);
  if (!r.ok) throw new Error(r.status);
  return createImageBitmap(await r.blob());
}

if (typeof document === 'undefined') {
  let maker = null;
  onmessage = ({ data }) => {
    if (!data.probe) return maker.make(data);
    maker = new CardMaker((result, canvas) => {
      const bitmap = canvas?.transferToImageBitmap();
      postMessage({ ...result, bitmap }, bitmap ? [bitmap] : []);
    }, data.room);
    postMessage({ probe: maker.probe(data.probe) });
  };
}
