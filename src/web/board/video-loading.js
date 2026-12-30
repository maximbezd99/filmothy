// How a video in use is loading: how much of it is there, that it's waiting for more, and why.

import { reach } from '../core/api.js';
import { clamp } from '../lib/geometry.js';
import { el } from '../ui/dom.js';

const LOOK = 250;            // ms between looks at it
const SAY_AFTER = 1500;      // ms of waiting before words come with the ring
const SILENT_AFTER = 4000;   // ms without data
const ASK_AFTER = 6000;      // ms without data before asking the server whether it's there
const SPAN = 8000;           // ms the speed is taken over

export class Loading {
  // `place()`: where it is or is moving to, in s.
  constructor(box, video, place) {
    Object.assign(this, { box, video, place, timer: 0, retry: 0, tries: 0, reloads: 0, asking: false });
    this.note = el('span', 'vid-note');
    this.view = el('div', 'vid-load');
    this.view.setAttribute('role', 'status');
    this.view.append(el('i'), this.note);
    this.loaded = el('b');
    box._parts.bar.prepend(this.loaded);
    box._parts.play.after(this.view);
    this.fresh();
  }

  // Another file, or the same one from the start.
  fresh() {
    this.stopRetrying();
    this.wasCut = false;
    this.samples = [];
    this.waitingSince = 0;
    this.heard = performance.now();
    this.say('');
    this.showLoaded();
  }

  // Something changed: look, and go on looking while it plays or loads.
  look() {
    clearTimeout(this.timer);
    const v = this.video, now = performance.now();
    if (v.error || this.retry || this.asking) return;
    this.measure(now);
    this.showLoaded();
    const waiting = this.waiting();
    if (!waiting) this.waitingSince = 0;
    else if (!this.waitingSince) this.waitingSince = this.heard = now;
    this.say(waiting ? 'wait' : '', waiting ? this.why(now) : '');
    if (waiting && now - this.heard > ASK_AFTER) this.ask();
    else if (waiting || !v.paused) this.timer = setTimeout(() => this.look(), LOOK);
  }

  // Bytes came.
  data() {
    this.heard = performance.now();
    this.reloads = 0;
    if (!this.video.error) this.stopRetrying();
    this.look();
  }

  waiting() {
    const v = this.video;
    if (!v.paused) return v.seeking || v.readyState < HTMLMediaElement.HAVE_FUTURE_DATA;
    return v.seeking || (v.preload === 'auto' && v.readyState < HTMLMediaElement.HAVE_CURRENT_DATA);
  }

  // The part that's there around where it is, in s.
  part() {
    const { buffered } = this.video, at = this.place();
    for (let i = 0; i < buffered.length; i++) {
      if (buffered.start(i) <= at + 0.1 && buffered.end(i) >= at) return [buffered.start(i), buffered.end(i)];
    }
    return null;
  }

  measure(now) {
    const part = this.part(), last = this.samples.at(-1);
    if (!part || (last && (part[0] > last.to || part[1] < last.to))) this.samples = [];
    if (!part) return;
    if (last && part[1] > last.to) this.heard = now;
    this.samples.push({ now, to: part[1] });
    while (now - this.samples[0].now > SPAN) this.samples.shift();
  }

  // Seconds of video that come in a second; null when it's too early to say.
  speed() {
    const first = this.samples[0], last = this.samples.at(-1);
    if (!first || last.now - first.now < 2000 || last.to === first.to) return null;
    return (last.to - first.to) / ((last.now - first.now) / 1000);
  }

  why(now) {
    if (now - this.waitingSince < SAY_AFTER) return '';
    const silent = now - this.heard, speed = this.speed();
    if (silent > SILENT_AFTER) return 'No data is coming. Check your connection';
    if (speed != null && speed < 0.95) return `Slow connection: loading at ${Math.max(0.1, speed).toFixed(1)}× playing speed`;
    return 'Loading…';
  }

  showLoaded() {
    const d = this.video.duration, part = d && isFinite(d) ? this.part() : null;
    this.loaded.style.left = part ? clamp(part[0] / d, 0, 1) * 100 + '%' : '0';
    this.loaded.style.width = part ? clamp((part[1] - part[0]) / d, 0, 1) * 100 + '%' : '0';
  }

  // `how`: '' (nothing to say), 'wait', 'cut' (it's tried again) or 'missing'.
  say(how, words = '') {
    if (how) this.box.dataset.load = how; else delete this.box.dataset.load;
    if (this.note.textContent !== words) this.note.textContent = words;
  }

  // It stopped with an error, or nothing comes: the server knows whether that's the link or the file.
  async ask() {
    if (this.asking) return;
    clearTimeout(this.timer);
    const url = this.video.dataset.src;
    if (this.video.error && !this.video.paused) this.toPlay = true;   // the browser pauses it next
    this.asking = true;
    const status = await reach(url);
    this.asking = false;
    if (this.gone || this.video.dataset.src !== url) return;
    const { error } = this.video;
    if (!status || status >= 500) this.again('Connection lost. Trying again…');
    else if (status >= 400) this.say('missing', 'This video’s file is missing');
    else if (error && error.code !== MediaError.MEDIA_ERR_NETWORK && !this.wasCut) {
      this.say('');
      this.box.classList.add('broken');
    } else if (!error && performance.now() - this.heard < ASK_AFTER) this.look();   // it came meanwhile
    else this.reload();
  }

  again(words) {
    this.wasCut = true;
    this.say('cut', words);
    this.retry = setTimeout(() => { this.retry = 0; this.ask(); }, Math.min(5000, 1000 * 2 ** this.tries++));
  }

  stopRetrying() {
    clearTimeout(this.retry);
    this.retry = this.tries = 0;
  }

  // Played after it stopped with an error.
  anew() {
    this.stopRetrying();
    this.reloads = 0;
    this.wasCut = this.toPlay = true;
    this.say('wait');
    this.ask();
  }

  reload() {
    if (this.reloads++ > 4) return this.say('missing', 'This video doesn’t load');
    const v = this.video, plays = !v.paused || this.toPlay;
    this.toPlay = false;
    this.onreload();
    v.preload = 'auto';
    v.load();
    this.fresh();
    if (plays) v.play().catch(() => {});
    this.look();
  }

  leave() {
    this.gone = true;
    clearTimeout(this.timer);
    this.stopRetrying();
    this.say('');
    this.view.remove();
    this.loaded.remove();
  }
}
