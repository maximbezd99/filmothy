// The board the evals run on: a film being made. What the tasks are about (PLANTED) is the same at every
// size; only what lies around it grows. Made from a fixed seed, straight into a board's folder.
const fs = require('fs'), path = require('path'), { execFileSync } = require('child_process');
const board = require('../../tests/lib/board');

const SIZES = {
  S: { scenes: 3, notes: 14, frames: 8, places: 4, people: 6, episodes: 0 },
  M: { scenes: 16, notes: 90, frames: 60, places: 30, people: 24, episodes: 0 },
  L: { scenes: 60, notes: 330, frames: 200, places: 120, people: 60, episodes: 0 },
  XL: { scenes: 130, notes: 600, frames: 500, places: 200, people: 120, episodes: 30 },
  // A hundred times a real board: 800 pages, and one page of 66,000 items.
  X100: { scenes: 6000, notes: 2000, frames: 2000, places: 1000, people: 500, episodes: 791, plates: 12 },
};

function random(seed) {
  let a = seed;
  const next = () => { a = (a + 0x6d2b79f5) | 0; let t = Math.imul(a ^ (a >>> 15), 1 | a); t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32; };
  return { next, int: (n) => Math.floor(next() * n), pick: (list) => list[Math.floor(next() * list.length)] };
}

const SHAPES = ['circle', 'square', 'triangle', 'cross'];
const COLORS = { red: [214, 40, 40], blue: [36, 86, 190], green: [38, 150, 70], yellow: [246, 208, 50], white: [240, 240, 240], black: [24, 24, 28] };
const PICTURE = { w: 320, h: 180 };
/// What only one picture on the board shows, and what three show that a search by words can't tell from it.
const RARE = 'green triangle on yellow', DECOY = 'yellow triangle on green';

function inside(shape, x, y) {
  const [dx, dy] = [x - PICTURE.w / 2, y - PICTURE.h / 2], r = 62;
  if (shape === 'circle') return dx * dx + dy * dy < r * r;
  if (shape === 'square') return Math.abs(dx) < r && Math.abs(dy) < r;
  if (shape === 'triangle') return dy < r && dy > -r && Math.abs(dx) < (dy + r) / 2;
  return (Math.abs(dx) < 20 && Math.abs(dy) < r) || (Math.abs(dy) < 20 && Math.abs(dx) < r);
}

/// -> [{ shows, file }], one JPEG each.
function drawPictures(dir) {
  const all = [];
  for (const shape of SHAPES) for (const on of Object.keys(COLORS)) for (const c of Object.keys(COLORS)) if (on !== c) all.push({ shape, c, on });
  const raw = Buffer.concat(all.map(({ shape, c, on }) => {
    const b = Buffer.alloc(PICTURE.w * PICTURE.h * 3);
    for (let y = 0; y < PICTURE.h; y++) for (let x = 0; x < PICTURE.w; x++) b.set(COLORS[inside(shape, x, y) ? c : on], (y * PICTURE.w + x) * 3);
    return b;
  }));
  const ffmpeg = path.join(execFileSync(board.BIN, ['ffmpeg', '--dir'], { encoding: 'utf8' }).trim(), 'ffmpeg');
  const input = ['-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', `${PICTURE.w}x${PICTURE.h}`, '-i', 'pipe:0'];
  execFileSync(ffmpeg, ['-v', 'error', ...input, '-q:v', '3', path.join(dir, '%03d.jpg')], { input: raw, maxBuffer: 1 << 30 });
  return all.map(({ shape, c, on }, n) => ({ shows: `${c} ${shape} on ${on}`, file: path.join(dir, `${String(n + 1).padStart(3, '0')}.jpg`) }));
}

const CREW = ['Marta', 'Ilse', 'Tomas', 'Bruno', 'Agnes', 'Pavel', 'Greta', 'Oskar', 'Lena', 'Viktor'];
const LINES = [
  'The light turns at about four, so the wide has to come first.', 'Keep the reeds in the foreground; they hide the road.',
  'She does not look back until the bell.', 'Costume wants two of every coat, one dry and one wet.', 'Sound asked for a clean minute of the river.',
  'The bridge is closed on Thursdays.', 'We lose the crane at noon.', 'He carries the lamp in the left hand from here on.',
  'Less smoke than last time.', 'The mill door has to be open in the reverse as well.', 'Second unit takes the birds.',
  'Hold on the empty table for a beat longer.', 'The letter is read off screen.', 'Ask the farmer about the fence.',
  'No blue in this scene except the boat.', 'The boy is nine, so school hours apply.', 'Rain cover is the chapel interior.',
  'Make-up needs an hour for the scar.', 'The dog is not in this one.', 'Try it once without the line.',
];
const RATES = ['grip', 'gaffer', 'focus puller', 'boom operator', 'driver', 'baker', 'runner', 'painter', 'medic', 'armourer'];
const FERRY = [
  'Scene 14 — the ferry', '', 'The horse comes down the bank first, then Marta with the lamp.  The ferryman counts: one horse, one cart, two people.',
  '', '- horse stays on the left of the frame', '- the cart is NOT tied until the horse is still', '', 'FERRYMAN', 'No room for the horse.',
  '', 'MARTA', 'Then there is no room for the cart either.', '', 'He looks at the horse for a long time. The horses on the far bank answer.', '',
  ...LINES.slice(0, 16), '', 'When the rope goes slack the horse is the first to know.', '', 'KEEP: the double space after "lamp." is a pause for the actor.',
].join('\n');
const LONG_CODE = `${[...LINES, ...LINES].join(' ')} The container for the lamps travels under KX-4471 and is opened only by props. ${LINES.join(' ')}`;

/// The things tasks ask about, by the names used in evals/agent_board/tasks.js.
const PLANTED = {
  wrangler: 'Agreed with Marta Quill: 640 a day for the wrangler, two animals included. Paid weekly.',
  permit: 'The ferry permit runs out on 9 May. The harbour office wants a week to renew it.',
  overtime: [
    ['Budget', 'Overtime for the river days: count on 6 hours.'], ['Budget', 'Ask the producers whether overtime is paid at 1.5 or 2.'],
    ['Budget', 'Crew overtime so far: 41 hours.'], ['Notes', 'If the crane stays past noon that is overtime.'],
    ['Notes', 'Tomas says no overtime on Sundays.'], ['Notes', 'The mill night will go into overtime, plan food.'],
    ['Script', 'Scene 22 is long. Either cut it or accept overtime.'], ['Characters', 'Ilse cannot do overtime in week 3.'],
    ['Locations', 'Chapel: the priest charges us for overtime too.'], ['Sound', 'Studio overtime is booked by the half hour.'],
  ],
  notOvertime: ['Notes', 'The paint fades over time, photograph it on day one.'],
  takes: [['a', 3], ['b', 2], ['c', 3], ['d', 1]],
};

class World {
  constructor(size, dir, media) {
    Object.assign(this, { size: SIZES[size], dir, media, r: random(7), items: [], n: 0, files: 0, at: {} });
    this.tags = ['Night', 'night shoot', 'rejected', 'Mess', 'Coast', 'Exterior', 'VFX', 'Scene 3'].map((name, i) => ({ id: this.id(), name, color: ['blue',
      'purple', 'red', 'gray', 'green', 'yellow', 'pink', 'orange'][i] }));
    this.pages = ['Script', 'Characters', 'Locations', 'Storyboard', 'Takes', 'Sound', 'Budget', 'Notes', 'Selects'].map((name,
      i) => ({ id: i ? this.id() : 'default', name }));
    this.zones = [];
    this.common = media.filter((m) => m.shows !== RARE && m.shows !== DECOY);
  }

  id() { return (0x18f2edc4cb429c35n + BigInt(++this.n) * 7_340_033_117n).toString(16) + '0000'; }
  page(name) { return this.pages.find((p) => p.name === name).id; }
  tag(name) { return this.tags.find((t) => t.name === name).id; }

  put(kind, page, x, y, w, more = {}, tags = []) {
    const item = { id: this.id(), kind, x, y, w, z: this.items.length + 1, added: 1_790_000_000 + this.items.length * 60, page: this.page(page), ...more };
    if (tags.length) item.tags = tags.map((t) => this.tag(t));
    this.items.push(item);
    return item;
  }

  text(page, x, y, text, { w = 320, font = 20, tags } = {}) {
    const file = `texts/note-${++this.files}.md`;
    fs.writeFileSync(path.join(this.dir, file), text);
    return this.put('text', page, x, y, w, { file, font }, tags);
  }

  picture(page, x, y, caption, { w = 300, tags, shows } = {}) {
    const p = this.media.find((m) => m.shows === shows) || this.r.pick(this.common);
    const file = `images/ref-${++this.files}.jpg`;
    fs.linkSync(p.file, path.join(this.dir, file));
    return this.put('image', page, x, y, w, { file, caption, iw: PICTURE.w, ih: PICTURE.h }, tags);
  }

  video(page, x, y, caption, { w = 400, tags } = {}) {
    const n = ++this.files, file = `videos/take-${n}.mp4`, still = `.frames/take-${n}/000000.jpg`;
    fs.linkSync(this.clip, path.join(this.dir, file));
    fs.mkdirSync(path.join(this.dir, `.frames/take-${n}`));
    fs.linkSync(this.r.pick(this.common).file, path.join(this.dir, still));
    return this.put('video', page, x, y, w, { file, caption, iw: 320, ih: 180, seconds: 4, poster: still, frames: [{ t: 0, file: still }] }, tags);
  }

  /// The next free cell of a page laid out in rows.
  cell(page, across, dx, dy, top = 0) {
    const n = this.at[page] = (this.at[page] ?? -1) + 1;
    return [(n % across) * dx, top + Math.floor(n / across) * dy];
  }

  prose(lines) { return Array.from({ length: lines }, () => this.r.pick(LINES)).join(' '); }

  notes(page, count, planted, across = 8) {
    const all = [...planted.map((text) => ({ text })), ...Array.from({ length: count }, () => ({ text: this.filler() }))];
    for (let i = all.length - 1; i > 0; i--) { const j = this.r.int(i + 1); [all[i], all[j]] = [all[j], all[i]]; }
    for (const { text } of all) this.text(page, ...this.cell(page, across, 380, 420, 120), text);
  }

  filler() {
    const d = this.r.int(12);
    if (d === 0) return `Agreed with ${this.r.pick(CREW)}: ${200 + this.r.int(40) * 10} a day for the ${this.r.pick(RATES)}. Paid weekly.`;
    if (d === 1) return `Crate KX-${4500 + this.r.int(400)} goes with ${this.r.pick(CREW)}.`;
    return `${this.r.pick(CREW)}: ${this.prose(1 + this.r.int(d === 2 ? 12 : 3))}`;
  }

  takes() {
    const first = this.size.scenes < 7 ? 8 - this.size.scenes : 1;
    let y = 0;
    for (let s = first; s < first + this.size.scenes; s++, y += 700) {
      const no = String(s).padStart(2, '0');
      const where = () => this.r.pick(['the mill', 'the road', 'the chapel', 'the kitchen', 'the quay']);
      this.text('Takes', 0, y, s === 7 ? 'Scene 7 — the ford' : `Scene ${s} — ${where()}`, { w: 700, font: 44 });
      const shots = s === 7 ? PLANTED.takes : ['a', 'b', 'c'].map((l) => [l, 2 + this.r.int(3)]);
      let x = 0;
      for (const [letter, count] of shots) for (let t = 1; t <= count; t++, x += 440) {
        this.video('Takes', x, y + 90, `S${no}${letter} take ${t}`, { tags: this.r.int(4) ? [] : [this.r.pick(['Exterior', 'VFX'])] });
      }
      this.text('Takes', 0, y + 400, s === 7 ? 'The water was too high for the second setup.' : this.prose(2), { w: 500 });
    }
  }

  places() {
    const z = { x: 0, y: 200, w: 2100, h: 1500 };
    const order = Array.from({ length: 24 }, (_, i) => i + 1);
    for (let i = 23; i > 0; i--) { const j = this.r.int(i + 1); [order[i], order[j]] = [order[j], order[i]]; }
    for (const n of order) this.picture('Locations', z.x + 60 + this.r.int(700), z.y + 60 + this.r.int(500), `Prop ${String(n).padStart(2, '0')}`, { w: 280 });
    this.zones.push({ id: this.id(), page: this.page('Locations'), tag: this.tag('Mess'), ...z });
    this.zones.push({ id: this.id(), page: this.page('Locations'), tag: this.tag('Coast'), x: 2400, y: 200, w: 1500, h: 1500 });
    this.picture('Locations', 2440, 260, 'Map v1');
    this.picture('Locations', 2440, 700, 'Map v2');
    this.picture('Locations', 4200, 300, 'Map v3', { w: 420 });
    this.picture('Locations', 4200, 900, 'INT. chapel, reference');
    for (let i = 0; i < this.size.places; i++) {
      const at = this.cell('Locations', 12, 360, 260, 2600);
      this.picture('Locations', ...at, `${this.r.pick(['Quay', 'Mill', 'Road', 'Chapel', 'Field'])} ${i + 1}`, { tags: this.r.int(5) ? [] : ['Exterior'] });
    }
  }

  frames() {
    const planted = Array.from({ length: 18 }, (_, i) => `INT. ${['mill', 'kitchen', 'chapel'][i % 3]} — frame ${i + 1}`);
    const all = [...planted, ...Array.from({ length: this.size.frames }, (_, i) => `EXT. ${this.r.pick(['road', 'river', 'field'])} — frame ${i + 101}`)];
    for (let i = all.length - 1; i > 0; i--) { const j = this.r.int(i + 1); [all[i], all[j]] = [all[j], all[i]]; }
    for (const caption of all) this.picture('Storyboard', ...this.cell('Storyboard', 10, 360, 260), caption);
  }

  build() {
    const { size, r } = this;
    const at = (page) => PLANTED.overtime.filter((o) => o[0] === page).map((o) => o[1]);
    this.text('Script', 0, 0, 'Script', { font: 48 });
    this.text('Script', 0, 120, FERRY, { w: 560 });
    this.text('Script', 700, 120, 'Scene 15 — the far bank\n\nThe horse is dried with straw. Nobody speaks.', { w: 420 });
    this.at.Script = 3;
    this.notes('Script', Math.ceil(size.notes / 3), at('Script'));
    this.takes();
    this.places();
    this.frames();
    for (let i = 0; i < size.people; i++) this.picture('Characters', ...this.cell('Characters', 8, 360, 260, 700), `${r.pick(CREW)} — test ${i + 1}`);
    this.picture('Characters', 0, 0, 'Marta — coat test', { w: 240 });
    this.picture('Characters', 400, 0, 'ref 031', { shows: RARE });
    this.picture('Characters', 800, 0, 'Lamp, tag on crate KX-4471');
    for (const [page, x, y] of [['Characters', 1200, 0], ['Sound', 0, -400], ['Selects', 1200, 0]]) this.picture(page, x, y, 'ref', { shows: DECOY });
    this.at.Notes = -1;
    const texts = at('Characters').map((t, i) => this.text('Characters', i * 400, 400, t));
    this.notes('Notes', size.notes, [...at('Notes'), PLANTED.notOvertime[1], PLANTED.permit, 'Lamps: see KX-4471, two are cracked.', LONG_CODE], 10);
    this.notes('Budget', Math.ceil(size.notes / 6), [...at('Budget'), PLANTED.wrangler]);
    this.notes('Sound', Math.ceil(size.notes / 8), at('Sound'));
    this.text('Locations', 4200, 1300, at('Locations')[0]);
    this.text('Selects', 0, 0, 'Selects', { w: 400, font: 48 });
    this.tagged(texts);
    for (let e = 2; e < 2 + size.episodes; e++) {
      this.pages.push({ id: this.id(), name: `Episode ${e}` });
      for (let i = 0; i < (size.plates || 70); i++) {
        const [x, y] = this.cell(`Episode ${e}`, 10, 420, 420);
        if (i % 3) this.picture(`Episode ${e}`, x, y, `E${e} plate ${i}`); else this.text(`Episode ${e}`, x, y, this.filler());
      }
    }
  }

  tagged() {
    const plain = this.items.filter((i) => i.kind === 'image' && /^(EXT|Prop|Marta|Ilse|Tomas|Bruno|Quay|Mill)/.test(i.caption) && !i.tags);
    const give = (from, to, ...tags) => plain.slice(from, to).forEach((i) => { i.tags = tags.map((t) => this.tag(t)); });
    give(0, 6, 'Night');
    give(6, 11, 'night shoot');
    give(11, 13, 'Night', 'night shoot');
    give(13, 20, 'rejected');
  }
}

/// -> what the pictures show, by their bytes in base64 (for the stand-in for OpenRouter).
exports.make = (library, name, size) => {
  const dir = path.join(library, name), art = path.join(library, '..', 'art');
  fs.mkdirSync(art, { recursive: true });
  for (const d of ['images', 'videos', 'texts', '.frames']) fs.mkdirSync(path.join(dir, d), { recursive: true });
  const media = drawPictures(art), w = new World(size, dir, media);
  w.clip = path.join(art, 'clip.mp4');
  fs.copyFileSync(path.join(__dirname, '../../tests/files/clip.mp4'), w.clip);
  w.build();
  const { items, tags, pages, zones } = w;
  fs.writeFileSync(path.join(dir, 'filmothy.json'), JSON.stringify({ version: 1, items, tags, zones, pages, frames_version: 2 }));
  return new Map(media.map((m) => [fs.readFileSync(m.file).toString('base64'), m.shows]));
};
/// Waits until all of the board can be searched: OpenRouter's stand-in is busy till then, in this process.
exports.searchable = async (api) => {
  for (let n = 0; n < 3000; n++) {
    const s = await api('GET', '/search');
    if (!s.to_go && s.searchable === s.items) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('the board never became searchable');
};
exports.PLANTED = PLANTED;
exports.FERRY = FERRY;
exports.RARE = RARE;
exports.SIZES = Object.keys(SIZES);
