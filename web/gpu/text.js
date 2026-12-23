// Text on a canvas, broken into lines and spaced the way the page does it.

export class Pen {
  constructor(g) {
    this.g = g;
    this.canSpace = 'letterSpacing' in g;
    this.spacing = 0;
    this.family = 'sans-serif';
  }

  set(weight, size, spacing = 0) {
    this.g.font = `${weight} ${size}px ${this.family}`;
    this.spacing = spacing;
    if (this.canSpace) this.g.letterSpacing = spacing + 'px';
  }

  width(s) {
    return this.g.measureText(s).width + (this.canSpace ? 0 : this.spacing * s.length);
  }

  write(s, x, y) {
    if (this.canSpace || !this.spacing) { this.g.fillText(s, x, y); return; }
    let before = '';
    for (const ch of s) { this.g.fillText(ch, x + this.width(before), y); before += ch; }
  }

  // As CSS does with pre-wrap and overflow-wrap: anywhere. (A last line break starts no line.)
  lines(text, width) {
    return text.replace(/\n$/, '').split('\n').flatMap((paragraph) => this.wrap(paragraph, width));
  }

  wrap(paragraph, width) {
    const out = [];
    let line = '', w = 0;
    const next = () => { out.push(line); line = ''; w = 0; };
    for (const word of paragraph.match(/\s+|[^\s\-–—]*[\-–—]+|[^\s\-–—]+/g) || []) {
      const ww = this.width(word);
      if (/^\s/.test(word)) { line += word; w += ww; continue; }   // spaces hang over the edge
      if (w + ww > width + .01 && line.trim()) next();
      if (ww <= width) { line += word; w += ww; continue; }
      for (const ch of word) {
        const cw = this.width(ch);
        if (w + cw > width && line) next();
        line += ch; w += cw;
      }
    }
    out.push(line);
    return out;
  }
}
