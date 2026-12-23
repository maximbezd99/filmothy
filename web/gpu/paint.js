// Draws an item, or a zone's name, into a card, as a job says (jobs.js); in a worker or in the page.

import { Pen } from './text.js';

export const CARD_PAD = 10;   // room around an item for its shadow
const LARGEST = 4096;         // px of a card's side

const SHADOWS = { light: [[1, 2, .06], [2, 8, .05]], dark: [[1, 2, .3], [2, 8, .2]] };   // [down, blur, alpha]
const SHADOW_INK = { light: '40,35,25', dark: '0,0,0' };

export class Painter {
  constructor() {
    this.canvas = typeof OffscreenCanvas !== 'undefined' ? new OffscreenCanvas(1, 1) : document.createElement('canvas');
    // Not drawn by the graphics card: that's busy with the board, and would have to be waited for.
    this.g = this.canvas.getContext('2d', { willReadFrequently: true });
    this.pen = this.g && new Pen(this.g);
  }

  layout(job) {
    const { pen } = this;
    if (job.kind === 'text') {
      pen.set(450, job.font, -.02 * job.font);
      const lines = pen.lines(job.text, job.w);
      return { height: lines.length * job.font * 1.2 + 4, lines };
    }
    if (!job.text) return { height: job.h, lines: [] };
    pen.set(400, 13);
    const lines = pen.lines(job.text, job.w - 4);
    return { height: job.h + 10 + lines.length * 18.85, lines };
  }

  item(job, picture) {
    const { g, canvas, pen } = this;
    const { height, lines } = this.layout(job);
    const { k, dx, dy, w, h } = fit(job, height);
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    g.setTransform(1, 0, 0, 1, 0, 0);
    g.clearRect(0, 0, w, h);
    g.setTransform(k, 0, 0, k, CARD_PAD * k + dx, CARD_PAD * k + dy);
    g.textBaseline = 'alphabetic';
    if (job.kind === 'text') {
      pen.set(450, job.font, -.02 * job.font);
      this.lines(job, lines, 0, 2, job.theme.ink);
    } else {
      this.picture(job, picture, k);
      if (lines.length) {
        pen.set(400, 13);
        this.lines(job, lines, 2, job.h + 10, job.theme.ink2);
      }
    }
    return { n: job.n, w, h, k, px: dx, py: dy, height };
  }

  lines(job, lines, x, y, ink) {
    this.g.fillStyle = ink;
    lines.forEach((l, i) => this.pen.write(l, x, snap(job, job.y + y + baseline(job.down, i)) - job.y));
  }

  picture(job, picture, k) {
    const { g } = this, video = job.kind === 'video';
    const x = snap(job, job.x) - job.x, y = snap(job, job.y) - job.y;
    const w = snap(job, job.x + job.w) - snap(job, job.x), h = snap(job, job.y + job.h) - snap(job, job.y);
    const shape = () => { g.beginPath(); g.roundRect(x, y, w, h, 3); };
    g.fillStyle = video ? '#111111' : job.theme.bg;
    if (!job.flat) this.shadow(job.theme, shape, k);
    else if (video) { shape(); g.fill(); }
    g.save();
    shape();
    g.clip();
    g.imageSmoothingQuality = 'high';
    if (picture) {
      const z = Math.max(w / picture.width, h / picture.height);
      g.drawImage(picture, x + (w - picture.width * z) / 2, y + (h - picture.height * z) / 2, picture.width * z, picture.height * z);
    }
    if (video) this.videoMarks(job);
    g.restore();
  }

  shadow(theme, shape, k) {
    const { g } = this, look = theme.dark ? 'dark' : 'light';
    for (const [down, blur, alpha] of SHADOWS[look]) {
      g.shadowColor = `rgba(${SHADOW_INK[look]},${alpha})`;
      g.shadowOffsetY = down * k;
      g.shadowBlur = blur * k;
      shape();
      g.fill();
    }
    g.shadowColor = 'transparent';
  }

  // The bar along the bottom, the play button and the length, as video.css has them.
  videoMarks(job) {
    const { g, pen } = this, h = job.h, line = 3 * Math.min(job.inv, job.w / 170);
    g.fillStyle = 'rgba(150,150,150,.55)';
    g.fillRect(0, h - line, job.w, line);
    g.fillStyle = 'rgba(0,0,0,.5)';
    g.beginPath(); g.arc(job.w / 2, h / 2, 26, 0, 7); g.fill();
    if (job.time) {
      pen.set(400, 11.5);
      const w = g.measureText(job.time).width + 14;
      g.beginPath(); g.roundRect(job.w - 8 - w, 8, w, 21.25, 10.6); g.fill();
      g.fillStyle = '#fff';
      g.textBaseline = 'middle';
      g.fillText(job.time, job.w - 1 - w, 19.1);
      g.textBaseline = 'alphabetic';
    }
    g.translate(job.w / 2 - 11, h / 2 - 11);
    g.scale(22 / 24, 22 / 24);
    g.fillStyle = '#fff';
    g.beginPath(); g.moveTo(8, 5.5); g.lineTo(8, 18.5); g.lineTo(18.5, 12); g.closePath(); g.fill();
  }

  zoneName(job) {
    const { g, canvas, pen } = this, { k } = job;
    const before = job.eye ? 31 : 11;
    pen.set(600, 12.5);
    const { text, width } = this.shortened(job.text, job.max - before - 11);
    const all = Math.min(job.max, width + before + 11), w = Math.ceil(all * k), h = Math.ceil(26 * k);
    canvas.width = w;
    canvas.height = h;
    g.setTransform(k, 0, 0, k, 0, 0);
    g.fillStyle = job.fill;
    g.beginPath(); g.roundRect(0, 0, all, 26, 13); g.fill();
    pen.set(600, 12.5);
    g.fillStyle = g.strokeStyle = job.ink;
    g.textBaseline = 'alphabetic';
    if (job.eye) {
      g.save();
      g.translate(11, 6);
      g.scale(14 / 24, 14 / 24);
      g.lineWidth = 1.6;
      g.lineCap = g.lineJoin = 'round';
      for (const d of job.eye) g.stroke(new Path2D(d));
      g.restore();
    }
    g.fillText(text, before, job.down);
    return { n: job.n, w, h, k };
  }

  shortened(text, room) {
    const wide = (s) => this.g.measureText(s).width;
    if (wide(text) > room) {
      while (text && wide(text + '…') > room) text = text.slice(0, -1);
      text = text.trimEnd() + '…';
    }
    return { text, width: wide(text) };
  }
}

// Browsers put lines and the edges of pictures on whole pixels before the zoom (Safari: on
// those of the screen), so it depends on where the item is.
const snap = (job, v) => Math.round(v * job.grain) / job.grain;

// `down`: how far down each line stands, as the page says; more lines follow evenly.
const baseline = (down, i) => (i < down.length ? down[i]
  : down.at(-1) + (i - down.length + 1) * (down.at(-1) - down[0]) / Math.max(1, down.length - 1));

// The card's size, and its place between two pixels: a sharp one's is the item's on the screen.
function fit(job, height) {
  for (let k = job.k; ; k /= 2) {
    const part = (v) => (job.big ? v * k - Math.floor(v * k) : 0);
    const dx = part(job.x - CARD_PAD), dy = part(job.y - CARD_PAD);
    const w = Math.ceil((job.w + 2 * CARD_PAD) * k + dx), h = Math.ceil((height + 2 * CARD_PAD) * k + dy);
    if (w <= LARGEST && h <= LARGEST) return { k, dx, dy, w, h };
  }
}
