// The board: everything on it is drawn by the graphics card, all the time.
//
// Each item is drawn once into a picture ("card", see cards.js) that's kept on the
// graphics card; a frame only says where the cards go (render.js). So moving the board
// costs the same however much there is on it, and nothing happens when it stops.
//
// Page elements are only there for what needs one: the item that's pointed at or
// selected (its buttons and tags; what it looks like is still its card), text being
// edited, a video that's used, and what can't be a card (see `needs`). Which those are
// is decided by draw() in board/draw.js.

import { boxes, draw, measured, order, place, queueDraw } from '../board/draw.js';
import { GRID, placed, viewQueued } from '../board/view.js';
import { fileUrl } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { state, testing } from '../core/state.js';
import { clockTime } from '../lib/format.js';
import { pictureHeight, words } from '../lib/geometry.js';
import { isDisabled } from '../organize/tags.js';
import { zoneLayer, zoneNodes } from '../organize/zones.js';
import { $, coarse, el } from '../ui/dom.js';
import { iconPaths } from '../ui/icons.js';
import { CARD_PAD, cardMaker } from './cards.js';
import { boardRenderer } from './render.js';

// Set once the graphics card is ready (see startScene); null until then, and where there's none.
export let scene = null;

// Gets the graphics card and the worker that makes cards; resolves when that's done.
export function startScene() {
  return (async () => {
    const SMALL = 0.25;             // pixels per board unit of the copy every item on the page has
    const NARROW = 60;              // screen px: a zone narrower than this shows no name
    const CORNER = { image: 3, video: 3, timeline: 6, audio: 12 };   // board px: how round each kind's corners are (style.css, video.css, timeline.css)
    // Phones have little memory, and the browser closes a page that takes too much of it,
    // also if only for a moment. So there, few cards are made at a time.
    const { ROOM, PICTURES, NEAR, AT_ONCE, WAITING } = coarse
      ? { ROOM: 50e6, PICTURES: 20e6, NEAR: .8, AT_ONCE: 3, WAITING: 4 }
      : { ROOM: 220e6, PICTURES: 150e6, NEAR: 1.6, AT_ONCE: 12, WAITING: 80 };
      // bytes of the sharp copies, bytes of unpacked pictures, how far around the middle
      // of the screen (in screens) cards are sharp, how many are made and waiting at once
    let canvas = $('#board-gl');
    let gpu = null, lost = false, losses = 0;
    let dpr = 1, W = 0, H = 0;      // of the canvas; W and H in screen pixels

    // The graphics card was taken away (it was reset, or the browser needed it): start anew.
    async function onLost() {
      lost = true;
      cards.clear(); labels.clear(); asked.clear(); arrived.length = 0;
      bytes = 0;
      await new Promise((ok) => setTimeout(ok, Math.min(5000, 200 * 2 ** losses++)));
      const fresh = canvas.cloneNode();
      canvas.replaceWith(fresh);
      canvas = fresh;
      gpu = await boardRenderer(canvas, onLost).catch(() => null);
      if (!gpu) return onLost();
      lost = false;
      W = 0;
      changed();
    }

    const rgb = (() => {   // '#rrggbb' -> [r, g, b], 0..1
      const known = new Map();
      return (c) => {
        let v = known.get(c);
        if (!v) { const n = parseInt(c.slice(1), 16); known.set(c, v = c.length === 7 && n >= 0 ? [(n >> 16) / 255, (n >> 8 & 255) / 255, (n & 255) / 255] : [.5, .5, .5]); }
        return v;
      };
    })();
    const mix = (a, b, k) => { const p = rgb(a), q = rgb(b); return p.map((v, i) => v * k + q[i] * (1 - k)); };

    const dark = matchMedia('(prefers-color-scheme: dark)');
    let theme = {}, empty = [.5, .5, .5];
    function readTheme() {
      const css = getComputedStyle(document.documentElement), v = (n) => css.getPropertyValue(n).trim();
      theme = { bg: v('--bg'), dot: v('--dot'), ink: v('--ink'), ink2: v('--ink-2'), surface: v('--surface'), accent: v('--accent'), dark: dark.matches, font: getComputedStyle(document.body).fontFamily };
      empty = mix(theme.ink, theme.bg, .07);
    }
    readTheme();
    dark.addEventListener('change', () => { readTheme(); changed(); });

    // ---------- drawing ----------

    let frame = 0, due = false, seen = false;   // seen: there's something new to see
    // Something changed: draw it with the next frame.
    function dirty() { seen = true; tick(); }
    function tick() {
      if (due) return;
      due = true;
      requestAnimationFrame(() => {
        if (!due) return;
        due = false;
        if (gpu && !lost && arrived.length) takeArrived();
        if (viewQueued) return;   // (the board moves: that draws it too)
        if (seen) render(); else { if (arrived.length) tick(); plan(); }
      });
    }

    const drawn = new Set();   // ids of the items drawn as cards the last time
    let caught = new Set(), caughtInk = '';   // what a zone being drawn or moved catches
    let lastS = 0, zoomedAt = 0;

    function render() {
      due = seen = false;
      if (!gpu || lost || !state.board || !state.vpRect.width || !state.vpRect.height) return;
      const want = Math.min(window.devicePixelRatio || 1, 2);
      if (want !== dpr || W !== state.vpRect.width || H !== state.vpRect.height) {
        dpr = want; W = state.vpRect.width; H = state.vpRect.height;
        canvas.width = Math.ceil(W * dpr); canvas.height = Math.ceil(H * dpr);
        canvas.style.width = canvas.width / dpr + 'px'; canvas.style.height = canvas.height / dpr + 'px';
      }
      if (state.view.s !== lastS) { lastS = state.view.s; zoomedAt = performance.now(); }
      takeArrived();
      const s = state.view.s, k = s * dpr, at = placed(), vx = Math.round(at.x * dpr), vy = Math.round(at.y * dpr);
      const list = [];

      // the zones' frames, and their names above them
      for (const n of zoneLayer.children) {
        const b = n._box;
        if (!b) continue;
        const x = b.x * k + vx, y = b.y * k + vy, w = b.w * k, h = b.h * k;
        if (x > canvas.width || y > canvas.height || x + w < 0 || y + h < 0) continue;
        const skip = n.classList.contains('skip');
        list.push({ x, y, w, h, ink: rgb(n._color || '#888888'), line: n.classList.contains('selected') ? 1 : .55, fill: skip ? 0 : .05, width: 1.5 * dpr, dash: skip ? 5 * dpr : 0, radius: skip ? 0 : 6 * dpr });
      }
      for (const n of zoneLayer.children) {
        if (!n._box) continue;
        // (far out, a narrow zone's name would be a stub on top of its neighbours': none)
        const narrow = n._box.w * s < NARROW;
        if (('narrow' in n.dataset) !== narrow) { if (narrow) n.dataset.narrow = ''; else delete n.dataset.narrow; }
        const t = !narrow && label(n, n._box.w * s);
        if (t) list.push({ tex: t.tex, x: Math.round(n._box.x * k + vx), y: Math.round(n._box.y * k + vy - 31 * dpr), w: t.w, h: t.h, alpha: 1, gray: 0 });
      }

      // the items
      drawn.clear();
      const x0 = -state.view.x / s - CARD_PAD, y0 = -state.view.y / s - CARD_PAD, x1 = x0 + W / s + 2 * CARD_PAD, y1 = y0 + H / s + 2 * CARD_PAD;
      const marks = [];
      let late = false;
      for (const it of sorted()) {
        const b = boxes.get(it.id);
        if (!b) continue;
        const h = b.y1 - b.y0;
        if (it.x > x1 || it.x + it.w < x0 || it.y > y1 || it.y + h < y0) continue;
        // (rounded as the item's own corner is, gap and all: the two curves run side by side)
        const r = (CORNER[it.kind] ?? 0) * state.view.s;
        if (caught.has(it.id)) marks.push(around(it, h, 4, 2, r ? r + 4 : 5, rgb(caughtInk || theme.accent), .75));
        if (it.id === state.selectedId) marks.push(around(it, h, 5, 1.5, r ? r + 5 : 4, rgb(theme.accent), 1));
        const node = state.nodes.get(it.id);
        if (node?._real) { if (ready(node, it)) continue; late = true; }
        const c = cards.get(it.id), t = c && (c.big && (c.big.k < k * 2.5 || !c.small) ? c.big : c.small || c.big);
        if (!t) {   // not there yet: where it will be
          if (it.kind !== 'text') list.push({ x: it.x * k + vx, y: it.y * k + vy, w: it.w * k, h: pictureHeight(it) * k, ink: empty, line: 0, fill: 1, width: 0, dash: 0, radius: 3 * k });
          continue;
        }
        t.used = frame;
        drawn.add(it.id);
        const off = isDisabled(it), q = { tex: t.tex, alpha: off ? (it.id === state.selectedId ? .62 : .5) : 1, gray: off ? .85 : 0, small: t.k > k * 1.3 };
        // Made for just this size: pixel on pixel, so it's as sharp as the page's own.
        if (t.k === k) Object.assign(q, { x: Math.floor((it.x - CARD_PAD) * k) + vx, y: Math.floor((it.y - CARD_PAD) * k) + vy, w: t.w, h: t.h });
        else Object.assign(q, { x: (it.x - CARD_PAD - t.px / t.k) * k + vx, y: (it.y - CARD_PAD - t.py / t.k) * k + vy, w: t.w / t.k * k, h: t.h / t.k * k });
        list.push(q);
      }
      list.push(...marks);

      let L = GRID * s;
      while (L < 16) L *= 2;
      while (L >= 32) L /= 2;
      const mod = (a, n) => ((a % n) + n) % n;
      gpu.draw({ bg: rgb(theme.bg), ink: rgb(theme.dot), dots: { x: (mod(state.view.x, 2 * L) - 2 * L) * dpr, y: (mod(state.view.y, 2 * L) - 2 * L) * dpr, gap: L * dpr, r: 1.1 * dpr, fine: (L - 16) / 16 } }, list);
      frame++;
      if (late) setTimeout(dirty, 30);   // (an element whose picture isn't there yet)
      if (arrived.length) tick();
      plan();
    }

    // A frame around an item, as wide at any zoom.
    function around(it, h, gap, width, radius, ink, line) {
      const k = state.view.s * dpr, g = gap * dpr, at = placed();
      return { x: (it.x * state.view.s + at.x) * dpr - g, y: (it.y * state.view.s + at.y) * dpr - g, w: it.w * k + 2 * g, h: h * k + 2 * g, ink, line, fill: 0, width: width * dpr, dash: 0, radius: radius * dpr };
    }

    // Is an element's own picture on the screen? Until then its card is drawn behind it.
    const unpacked = new WeakMap();   // img -> the address it's ready with
    function ready(node, it) {
      if (it.kind === 'text' || it.kind === 'audio' || it.kind === 'timeline') return true;
      if (it.kind === 'video') return !node.querySelector('.vid.waiting');
      const img = node.querySelector('img'), src = img?.getAttribute('src');
      if (!src || !img.classList.contains('loaded')) return false;
      if (unpacked.get(img) === src) return true;
      if (img.complete) img.decode().catch(() => {}).then(() => { unpacked.set(img, src); });
      return false;
    }

    let order_ = null;   // the items, lowest first
    function sorted() {
      return order_ ||= [...state.items.values()].sort((a, b) => (a.z || 0) - (b.z || 0) || order.get(a.id) - order.get(b.id));
    }

    // ---------- cards ----------

    const cards = new Map();    // item id -> { small, big }: { tex, w, h, k, want, px, py, x, y, sig, used }
    const labels = new Map();   // zone id -> { tex, w, h, key }
    let bytes = 0;              // of the big ones
    const failed = new Map();   // signature -> how often: e.g. an SVG, which can't be unpacked

    const signature = (it) => [it.w, it.font, it.text, it.caption, it.file, it.url, it.poster, it.iw, it.ih, it.seconds, theme.dark].join('\u0001');
    const bad = (it) => failed.size > 0 && (failed.get(signature(it)) || 0) >= 3;

    // Shown by its element: moving pictures, what's on another site, what can't be
    // unpacked, and videos that don't have a still yet (their element makes one).
    // Sounds and timelines are their elements (they're few, and they're used).
    const needs = (it) => (it.kind === 'image' ? !it.file || /\.gif$/i.test(it.file) || bad(it) : it.kind === 'video' ? !it.poster : it.kind === 'audio' || it.kind === 'timeline');

    function forget(id) {
      const c = cards.get(id);
      if (!c) return;
      for (const t of [c.small, c.big]) if (t) gpu.free(t.tex);
      if (c.big) bytes -= c.big.w * c.big.h * 4;
      cards.delete(id);
    }

    // How far down each line of text stands: asked of the page, once for each size, as
    // browsers round this in their own ways.
    const standing = new Map();   // weight|size|lead -> [first line, second, ...]
    function baselines(weight, size, lead) {
      const key = [weight, size, lead, theme.font].join('|');
      let v = standing.get(key);
      if (!v) {
        const box = el('div');
        box.style.cssText = `position:absolute;left:0;top:0;visibility:hidden;white-space:pre;font:${weight} ${size}px/${lead / size} ${theme.font}`;
        const marks = Array.from({ length: 40 }, (_, i) => {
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

    const GRAIN = /Chrome\//.test(navigator.userAgent) ? 1 : Math.max(1, Math.round(window.devicePixelRatio || 1));
    function jobFor(it, k, big) {
      const font = it.font || 28, text = it.kind === 'text';
      const j = { kind: it.kind, x: it.x, y: it.y, w: it.w, k, big, grain: GRAIN, theme, flat: coarse, text: (text ? it.text : it.caption) || '', font, h: text ? 0 : pictureHeight(it) };
      j.down = text ? baselines(450, font, font * 1.2) : j.text ? baselines(400, 13, 18.85) : null;
      if (it.kind === 'video') { j.inv = 1 / state.view.s; j.time = it.seconds ? clockTime(it.seconds) : ''; }
      const base = it.kind === 'video' ? it.poster && fileUrl(it.poster) : !text && fileUrl(it.file);
      if (base) {
        const need = it.w * k, w = need <= 480 ? 480 : need <= 960 ? 960 : it.kind === 'video' ? 960 : 1920;
        j.url = it.kind === 'image' && (!it.iw || w >= it.iw) ? base : base + '?w=' + w;
        if (j.url !== base) j.url2 = base;
      }
      return j;
    }

    // ---------- having them made ----------

    let count = 0;
    const asked = new Map();    // number -> { id, big, sig, want, x, y } or { label, key }: being made
    const underway = new Set(); // "id|big" of those
    const arrived = [];         // made, not on the graphics card yet
    const page = cardMaker((r, pad) => {   // (made by the page itself: put there at once)
      if (!lost) take(r, pad);
      tick();
    }, PICTURES);
    let worker = null;
    let atOnce = 2;             // (by the page itself: fewer)

    // The worker, if it writes with the same letters as the page.
    await new Promise((ok) => {
      let w;
      const done = (good) => {
        if (good) { worker = w; atOnce = AT_ONCE; w.onmessage = ({ data }) => { arrived.push(data); refill(); tick(); }; w.onerror = () => {}; }
        else w?.terminate();
        ok();
      };
      try {
        w = new Worker(new URL('./cards.js', import.meta.url), { type: 'module' });
        const here = page.probe(theme.font);
        w.onerror = () => done(false);
        w.onmessage = ({ data }) => done(Math.abs(data.probe - here) < here * .001);
        w.postMessage({ probe: theme.font, room: PICTURES });
        setTimeout(() => { if (!worker) done(false); }, 3000);
      } catch { done(false); }
    });

    function ask(job, info) {
      job.n = ++count;
      asked.set(job.n, info);
      underway.add(info.key);
      if (worker) worker.postMessage(job); else page.make(job);
    }

    // Put cards that were made on the graphics card: a few per frame.
    function takeArrived() {
      const t0 = performance.now();
      while (arrived.length) {
        const r = arrived.shift();
        take(r, r.bmp);
        r.bmp?.close();
        if (performance.now() - t0 > 3) break;
      }
    }

    function take(r, source) {
      const a = asked.get(r.n);
      asked.delete(r.n);
      if (!a) return;
      underway.delete(a.key);
      if (a.label) {
        if (r.failed || !zoneNodes.has(a.label)) return;
        const old = labels.get(a.label);
        if (old) gpu.free(old.tex);
        labels.set(a.label, { tex: gpu.upload(source, r.w, r.h), w: r.w, h: r.h, look: a.look });
        seen = true;
        return;
      }
      const it = state.items.get(a.id);
      if (!it) return;
      if (r.failed) {
        failed.set(a.sig, (failed.get(a.sig) || 0) + 1);
        if (bad(it)) draw(true);
        return;
      }
      const t = { tex: gpu.upload(source, r.w, r.h), w: r.w, h: r.h, k: r.k, want: a.want, px: r.px, py: r.py, x: a.x, y: a.y, sig: a.sig, used: frame };
      const c = cards.get(a.id) || { small: null, big: null }, old = a.big ? c.big : c.small;
      if (old) { gpu.free(old.tex); if (a.big) bytes -= old.w * old.h * 4; }
      if (a.big) { c.big = t; bytes += t.w * t.h * 4; } else c.small = t;
      cards.set(a.id, c);
      const b = boxes.get(a.id), x = -state.view.x / state.view.s, y = -state.view.y / state.view.s;
      if (b && b.x1 > x && b.y1 > y && b.x0 < x + W / state.view.s && b.y0 < y + H / state.view.s) seen = true;
      // Its height is known now: it was a guess, if it was never an element.
      if (a.sig === signature(it)) {
        const m = measured.get(it.id);
        if (!m || m.w !== it.w || m.font !== it.font || m.text !== words(it) || Math.abs(m.h - r.height) > .6) {
          measured.set(it.id, { h: r.height, w: it.w, font: it.font, text: words(it) });
          place(it);
        }
        if (a.big && state.nodes.get(it.id)?._leaving) queueDraw();
      }
    }

    // A zone's name, as wide as fits on its zone.
    function label(n, width) {
      const id = n.dataset.zone, t = labels.get(id), tag = n._tag;
      if (!tag?.name) return null;
      const skip = tag.skip ? 20 : 0;
      if (tag.wide === undefined) { label.g ||= document.createElement('canvas').getContext('2d'); label.g.font = `600 12.5px ${theme.font}`; tag.wide = Math.ceil(label.g.measureText(tag.name).width) + 23 + skip; }
      const max = Math.round(Math.min(tag.wide, Math.max(90, width)));
      const fill = `rgb(${mix(n._color, theme.surface, .2).map((v) => Math.round(v * 255))})`;
      const look = [tag.name, skip, max, fill, n._ink, dpr].join('|');
      if (t?.look !== look && !underway.has('zone|' + id)) {
        ask({ label: true, text: tag.name, skip: skip ? [...iconPaths('eyeOff').matchAll(/ d="([^"]+)"/g)].map((m) => m[1]) : null, max, k: dpr, fill, ink: n._ink, theme, down: baselines(600, 12.5, 16.25)[0] + 4.875 }, { label: id, look, key: 'zone|' + id });
      }
      return t;
    }

    // Which cards are missing, the ones on screen first.
    let todo = [], planned = '', stale = true, timer = 0;
    function plan() {
      if (!state.board || lost || !W) return;
      const zooming = performance.now() - zoomedAt < 160 || state.drag?.type === 'pinch';
      const key = [state.view.s, Math.round(state.view.x / 100), Math.round(state.view.y / 100), dpr, zooming].join();
      if (stale || key !== planned) {
        const all = stale;
        stale = false;
        planned = key;
        look(all, zooming);
      }
      refill();
      if (!todo.length && again && !asked.size) { again = false; stale = true; tick(); }
      if (zooming && !timer) timer = setTimeout(() => { timer = 0; tick(); }, 170);
    }
    function refill() {
      while (todo.length && asked.size - arrived.length < atOnce && arrived.length < WAITING) {
        const [, it, k, big] = todo.pop(), key = it.id + '|' + big;
        if (state.items.get(it.id) !== it || underway.has(key)) { if (underway.has(key)) again = true; continue; }
        ask(jobFor(it, k, big), { id: it.id, big, sig: signature(it), want: k, x: it.x, y: it.y, key });
      }
    }
    let again = false;   // one was asked for while an older one of it was being made

    let lacking = true;  // some items don't have their small card yet
    function look(all, zooming) {
      const px = W / state.view.s, py = H / state.view.s, cx = -state.view.x / state.view.s + px / 2, cy = -state.view.y / state.view.s + py / 2, k = state.view.s * dpr;
      const full = bytes > ROOM * .85;
      todo = [];
      if (all) { for (const id of cards.keys()) if (!state.items.has(id)) forget(id); lacking = true; }
      let some = false;
      for (const it of state.items.values()) {
        const b = boxes.get(it.id);
        if (!b || needs(it)) continue;
        const c = cards.get(it.id);
        const far = Math.max((b.x0 - cx) / px, (cx - b.x1) / px, (b.y0 - cy) / py, (cy - b.y1) / py, 0);
        const near = far < (full ? .55 : NEAR);
        if (!all && !near && !(lacking && !c?.small)) continue;
        const sig = signature(it);
        if (c?.small?.sig !== sig) { some = true; todo.push([far + (c?.big?.sig === sig ? 2 : .4), it, SMALL, false]); }
        if (!near) continue;
        const t = c?.big, fits = t && t.sig === sig && t.x === it.x && t.y === it.y;
        // During a zoom only what would look really coarse (on phones nothing): it will be another size at once.
        if (zooming ? !coarse && far < .5 && !(t && t.sig === sig && t.k > k * .55) && !(SMALL > k * .55) : !(fits && t.want === k)) todo.push([far, it, k, true]);
      }
      if (lacking && !some) lacking = false;
      todo.sort((a, b) => b[0] - a[0]);   // (taken from the end)
      if (bytes > ROOM) {   // too much: the sharp ones that weren't seen for longest go
        const old = [...cards.values()].filter((c) => c.big && c.small && c.big.used < frame - 1).sort((a, b) => a.big.used - b.big.used);
        for (const c of old) { if (bytes < ROOM * .8) break; gpu.free(c.big.tex); bytes -= c.big.w * c.big.h * 4; c.big = null; }
      }
    }

    // Items were added, changed, raised or removed.
    function changed() { order_ = null; stale = true; dirty(); }
    for (const h of [hooks.itemRender, hooks.pageShown, hooks.boardShown]) h.push(changed);

    gpu = await boardRenderer(canvas, onLost).catch(() => null);
    if (!gpu) return;

    scene = {
      render, dirty, needs, drawn,
      changed: () => { changed(); if (testing.allElements) queueDraw(); },
      has: (id) => cards.has(id),
      // Its sharp card looks as it does now: the element can go.
      fresh(it) { const t = cards.get(it.id)?.big; return !!t && t.want === state.view.s * dpr && t.sig === signature(it); },
      // What a zone catches, outlined.
      caught(ids, ink) { caught = ids; caughtInk = /^#\w{6}$/.test(ink || '') ? ink : ''; dirty(); },
      heightOfCard: (it) => page.heightOf(jobFor(it, 1, false)),
      stats: () => ({ caught: caught.size, cards: cards.size, big: [...cards.values()].filter((c) => c.big).length, mb: Math.round(bytes / 1e6), worker: !!worker, making: asked.size, todo: todo.length + arrived.length, lost }),
      lose: () => gpu.lose(),   // (for tests)
    };
  })().catch((err) => { console.error(err); });
}
