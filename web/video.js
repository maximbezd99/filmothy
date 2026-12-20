'use strict';
// Videos: playing them on the board, and generating them. A video takes
// minutes to make, so the server keeps track of it: `board.jobs` lists the ones
// being made (and failed ones not dismissed yet), whoever started them, and
// each is drawn as a placeholder where the video will go.

Object.assign(ICONS, {
  chevron: '<path d="m6 9.5 6 6 6-6"/>',
  video: '<rect x="3" y="6" width="12.5" height="12" rx="2.5"/><path d="m15.5 10.8 5-3v8.4l-5-3"/>',
  play: '<path d="M8 5.5v13l10.5-6.5Z" fill="currentColor"/>',
  pause: '<path d="M9 6v12M15 6v12" stroke-width="3"/>',
  sound: '<path d="M4.5 9.5v5h3l4.5 4v-13l-4.5 4Z"/><path d="M15.5 9a4.2 4.2 0 0 1 0 6M18 6.5a7.8 7.8 0 0 1 0 11"/>',
  expand: '<path d="M14 4.5h5.5V10M10 19.5H4.5V14M19.5 4.5 13.5 10.5M4.5 19.5l6-6"/>',
  mute: '<path d="M4.5 9.5v5h3l4.5 4v-13l-4.5 4Z"/><path d="m16 9.5 5 5M21 9.5l-5 5"/>',
});

// 5.04 -> "0:05"
const clockTime = (s) => `${Math.floor(Math.round(s) / 60)}:${String(Math.round(s) % 60).padStart(2, '0')}`;

// 5.04 -> "0:05.0": videos here are mostly a few seconds long
function clockTenths(s) {
  const t = Math.max(0, Math.round(s * 10));
  return `${Math.floor(t / 600)}:${String(Math.floor(t / 10) % 60).padStart(2, '0')}.${t % 10}`;
}

// ---------- videos on the board ----------

let soundOn = (() => { try { return localStorage.getItem('sound') !== '0'; } catch { return true; } })();

// Scrolled away, removed, or its page was left: stop playing.
const videoSeen = new IntersectionObserver((seen) => {
  // (a fullscreen one counts as gone from the board, but it's being watched)
  for (const e of seen) if (!e.isIntersecting && document.fullscreenElement !== e.target) e.target.pause();
}, { root: viewport });

// Space always plays or pauses a fullscreen video, also when it isn't focused.
document.addEventListener('keydown', (e) => {
  const v = document.fullscreenElement;
  if (v?.tagName !== 'VIDEO' || e.target === v) return;
  e.stopPropagation();
  if (e.code !== 'Space') return;
  e.preventDefault();
  if (e.repeat) return;
  if (v.paused) v.play().catch(() => {}); else v.pause();
}, true);

function buildVideo(node) {
  const box = el('div', 'vid');
  const v = el('video');
  v.loop = true;
  v.playsInline = true;
  v.draggable = false;
  const play = el('button', 'vid-play');
  play.type = 'button';
  const time = el('span', 'vid-time');
  // The timeline is always there, along the bottom edge; the controls only when pointed at.
  const ctl = el('div', 'vid-ctl');
  const toggle = el('button', 'vid-btn vid-toggle');
  toggle.type = 'button';
  const now = el('span', 'vid-now'), end = el('span', 'vid-now vid-end');
  const bar = el('div', 'vid-bar');
  const fill = el('i'), tip = el('span', 'vid-tip');
  bar.append(fill, tip);
  bar.tabIndex = 0;
  bar.setAttribute('role', 'slider');
  bar.setAttribute('aria-label', 'Position in the video');
  const stop = (e) => e.stopPropagation();   // not a drag or a selection

  const showState = () => {
    box.classList.toggle('playing', !v.paused);
    play.innerHTML = icon('play', 22);
    play.title = 'Play';
    toggle.innerHTML = icon(v.paused ? 'play' : 'pause', 16);
    toggle.title = v.paused ? 'Play' : 'Pause';
  };
  play.onpointerdown = stop;
  play.ondblclick = stop;
  const start = () => {
    v.muted = !soundOn;
    box.classList.add('started');
    if (v.currentTime < 0.2) v.currentTime = 0;
    // One sound at a time (silent ones may play side by side).
    if (soundOn) for (const o of world.querySelectorAll('video')) if (o !== v) o.muted = true;
    v.play().catch((err) => { if (err.name !== 'AbortError') toast('This browser can’t play that video'); });
  };
  play.onclick = toggle.onclick = (e) => {
    e.stopPropagation();
    if (v.paused) start(); else v.pause();
  };
  const full = el('button', 'vid-btn vid-full');
  full.type = 'button';
  full.title = 'Fullscreen';
  full.innerHTML = icon('expand', 15);
  full.onpointerdown = stop;
  full.ondblclick = stop;
  full.onclick = async (e) => {
    e.stopPropagation();
    full.blur();
    // (iPhones only have their own fullscreen player)
    if (v.requestFullscreen) v.requestFullscreen().catch(() => toast('This browser doesn’t allow fullscreen here'));
    else if (v.webkitEnterFullscreen) v.webkitEnterFullscreen();
    else return toast('This browser has no fullscreen');
    if (v.paused) start();
  };
  // The browser's own controls, only in fullscreen.
  v.onfullscreenchange = () => {
    v.controls = document.fullscreenElement === v;
    if (v.controls) v.focus();
  };
  // In fullscreen everything is for the player: the board behind it would take the
  // clicks (they'd select the item instead of playing or pausing), keys and wheel.
  v.onkeydown = v.onpointerdown = v.ondblclick = v.onwheel = stop;

  const length = () => (v.duration && isFinite(v.duration) ? v.duration : items.get(box.closest('.item')?.dataset.id)?.seconds || 0);
  let wanted = null;   // where it's being moved to, until the video is there
  const showTime = () => {
    const d = length(), at = wanted ?? (box.classList.contains('started') ? v.currentTime : 0);
    fill.style.width = d ? clamp(at / d, 0, 1) * 100 + '%' : '0';
    // (whole seconds passed, as players count them; the bubble is exact)
    now.textContent = d ? clockTime(Math.floor(at + 0.01)) : '';
    end.textContent = d ? '/ ' + clockTime(d) : '';
    bar.setAttribute('aria-valuemax', d.toFixed(1));
    bar.setAttribute('aria-valuenow', at.toFixed(1));
    bar.setAttribute('aria-valuetext', `${clockTenths(at)} of ${clockTenths(d)}`);
  };
  // One seek at a time, always ending at the last place asked for.
  const seek = () => {
    if (wanted == null || v.seeking) return;
    if (!v.readyState) {   // (nothing is loaded until it's needed)
      if (v.preload !== 'auto') { v.preload = 'auto'; v.load(); }
      return;
    }
    if (Math.abs(v.currentTime - wanted) > 0.01) v.currentTime = wanted;
    else { wanted = null; showTime(); }
  };
  const seekTo = (s) => {
    const d = length();
    if (!d) return;
    box.classList.add('started');
    wanted = clamp(s, 0, Math.max(0, d - 0.05));   // (the very end would loop to the start)
    showTime();
    seek();
  };
  v.addEventListener('loadeddata', seek);
  v.onseeked = () => {
    if (wanted != null && Math.abs(v.currentTime - wanted) < 0.05) wanted = null;
    seek();
    showTime();
  };
  const pointed = (e) => {
    const r = bar.getBoundingClientRect();
    return clamp((e.clientX - r.left) / r.width, 0, 1);
  };
  const showTip = (e) => {
    const k = pointed(e);
    tip.style.setProperty('--at', k * 100 + '%');
    tip.textContent = clockTenths(k * length());
  };
  let resume = false;
  bar.onpointerdown = (e) => {
    e.stopPropagation();
    if (e.button) return;
    e.preventDefault();
    bar.setPointerCapture(e.pointerId);
    resume = !v.paused;
    v.pause();
    box.classList.add('scrubbing');
    showTip(e);
    seekTo(pointed(e) * length());
  };
  bar.onpointerenter = showTip;
  bar.onpointermove = (e) => {
    showTip(e);
    if (!box.classList.contains('scrubbing')) return;
    e.stopPropagation();
    seekTo(pointed(e) * length());
  };
  bar.onlostpointercapture = () => {
    box.classList.remove('scrubbing');
    if (resume) v.play().catch(() => {});
    resume = false;
  };
  bar.onkeydown = (e) => {
    const step = { ArrowLeft: -1, ArrowDown: -1, ArrowRight: 1, ArrowUp: 1 }[e.key];
    const at = wanted ?? v.currentTime;
    if (step) seekTo(at + step * (e.shiftKey ? 0.1 : 1));
    else if (e.key === 'Home') seekTo(0);
    else if (e.key === 'End') seekTo(length());
    else if (e.key === ' ') play.click();
    else return;
    e.preventDefault();
    e.stopPropagation();
  };
  ctl.onpointerdown = stop;   // (a press on a button isn't a drag of the item)
  ctl.ondblclick = bar.ondblclick = stop;
  // Smoother than the browser's own few updates a second.
  const tick = () => { showTime(); if (!v.paused && box.isConnected) requestAnimationFrame(tick); };
  v.onplay = () => { showState(); requestAnimationFrame(tick); };
  v.onpause = () => { showState(); showTime(); };
  v.onloadedmetadata = () => { boundsChanged(); if (v.duration && isFinite(v.duration)) time.textContent = clockTime(v.duration); showTime(); };
  v.onloadeddata = () => {
    if (v.seeking) v.addEventListener('seeked', () => sendPoster(node, v), { once: true }); else sendPoster(node, v);
  };
  box._showTime = showTime;
  v.onerror = () => box.classList.add('broken');
  showState();
  ctl.append(toggle, now, end, full);
  box.append(v, play, time, ctl, bar);
  videoSeen.observe(v);
  return box;
}

function updateVideo(node, it) {
  const v = node.querySelector('video');
  v.style.aspectRatio = it.iw && it.ih ? `${it.iw} / ${it.ih}` : '';
  if (it.seconds) node.querySelector('.vid-time').textContent = clockTime(it.seconds);
  if (it.poster) {
    const p = fileUrl(it.poster);
    if (v.getAttribute('poster') !== p) v.poster = p;
  }
  const url = imageUrl(it);
  if (v.dataset.src === url) return;
  v.dataset.src = url;
  const box = v.closest('.vid');
  box.classList.remove('broken', 'started');
  box._showTime();
  // With a still to show, nothing is downloaded until it's played.
  v.preload = it.poster ? 'none' : 'metadata';
  v.src = it.poster ? url : url + '#t=0.1';
}

// The server can't decode videos: the first browser to show one sends it a
// still, used for previews and to let AI assistants see it.
async function sendPoster(node, v) {
  const it = items.get(node.dataset.id);
  if (!it || it.poster || v._sent || !v.videoWidth) return;
  v._sent = true;
  const k = Math.min(1, 1280 / Math.max(v.videoWidth, v.videoHeight));
  const c = document.createElement('canvas');
  c.width = Math.round(v.videoWidth * k);
  c.height = Math.round(v.videoHeight * k);
  c.getContext('2d').drawImage(v, 0, 0, c.width, c.height);
  const jpeg = await new Promise((ok) => c.toBlob(ok, 'image/jpeg', 0.86));
  if (jpeg) request('POST', `/api/items/${encodeURIComponent(it.id)}/poster`, jpeg).catch(() => { v._sent = false; });
}

hooks.itemTools.push((inner, item) => {
  if (item.kind === 'video') {
    const b = toolBtn(icon(soundOn ? 'sound' : 'mute', 17), 'Sound', () => {
      soundOn = !soundOn;
      try { localStorage.setItem('sound', soundOn ? '1' : '0'); } catch {}
      for (const x of document.querySelectorAll('.vid-sound')) x.innerHTML = icon(soundOn ? 'sound' : 'mute', 17);
      for (const v of world.querySelectorAll('video')) v.muted = !soundOn || v !== nodes.get(item.id)?.querySelector('video');
    });
    b.classList.add('vid-sound');
    inner.append(b);
  } else if (item.kind === 'image') {
    // What the image is for is the user's choice, every time.
    const b = toolBtn(icon('video', 17), 'Use in a video…', () => {
      const others = gen.mode === 'video' ? gen.refs : [];
      roleMenu(b, { others }, async (role) => {
        const it = items.get(item.id);
        if (!it) return;
        await openGen({ mode: 'video', at: besideItem(it.id) || undefined });
        if (gen.mode === 'video' && !$('#gen').hidden) addRefs([refFromItem(it)], role);
      });
    });
    inner.append(b);
  }
});

// ---------- the generate panel: image or video ----------

const modeBtns = { image: $('#gen-mode-image'), video: $('#gen-mode-video') };
for (const [mode, b] of Object.entries(modeBtns)) {
  b.innerHTML = icon(mode, 17);
  b.onclick = () => { if (gen.mode !== mode) openGen({ mode, at: gen.at }); };
}

// What the current choices cost, in US dollars: per second, and for the whole video
// (null: unknown).
function videoCost(m) {
  const p = m?.prices.find((x) => x.resolution === gen.resolution);
  if (!p || !gen.duration) return null;
  const refs = withRole('ref').length, frames = gen.refs.length - refs;
  const rate = refs && p.per_second_references ? p.per_second_references
    : m.audio === 'optional' && !gen.audio ? p.per_second_silent ?? p.per_second : p.per_second;
  return { rate, total: rate * gen.duration + m.per_frame * frames + m.per_reference * refs };
}
const usd = (n) => '$' + (n >= 0.1 ? n.toFixed(2) : String(Number(n.toPrecision(2))));

const perSecond = (n) => `${usd(n)}/s`;

// Model menu: the price of a second at 720p (or the lowest the model has).
function videoRateLabel(m) {
  const p = m.prices.find((x) => x.resolution === '720p') || m.prices[0];
  return p ? perSecond(p.per_second) : '';
}
const videoRateHint = (m) => m.prices.length
  ? 'Per second of video: ' + m.prices.map((p) => `${p.resolution} ${usd(p.per_second)}${p.per_second_silent != null ? ` (${usd(p.per_second_silent)} without sound)` : ''}`).join(', ')
  : 'Price unknown';
const videoModelHint = (m) => (m.description ? m.description + '\n\n' : '') + [
  `${m.durations[0]}–${m.durations[m.durations.length - 1]} seconds`, m.resolutions.join(', '), m.aspect_ratios.join(', '),
  [m.first_frame && 'start frame', m.last_frame && 'end frame', m.max_references && `up to ${m.max_references} references`].filter(Boolean).join(', '),
  { optional: 'sound on or off', always: 'always with sound', never: 'no sound' }[m.audio],
].join(' · ');

// Every model takes other lengths, sizes and frames: keep the choices to what
// this one can do, as close as possible to what was chosen.
const lengthsFor = (m) => (m.reference_seconds && withRole('ref').length ? [m.reference_seconds] : m.durations);
const sizesFor = (m) => (withRole('ref').length && m.max_references ? m.reference_resolutions : m.resolutions);
function fitVideoChoices(m) {
  const sizes = sizesFor(m);
  if (!sizes.includes(gen.resolution)) gen.resolution = sizes.includes('720p') ? '720p' : sizes[0];
  const want = gen.duration || 5;
  const can = lengthsFor(m);
  gen.duration = can.reduce((best, d) => (Math.abs(d - want) < Math.abs(best - want) ? d : best), can[0]);
}

const opts = $('#gen-opts');
function optSelect(title, values, value, label, set) {
  const s = el('select', 'chip gen-select');
  s.title = title;
  for (const v of values) {
    const o = el('option', '', label(v));
    o.value = v;
    o.selected = v === value;
    s.append(o);
  }
  s.disabled = values.length < 2;
  s.onchange = () => { set(s.value); renderGenControls(); };
  return s;
}

hooks.genControls.push(() => {
  const video = gen.mode === 'video';
  for (const [mode, b] of Object.entries(modeBtns)) {
    b.classList.toggle('on', mode === gen.mode);
    b.setAttribute('aria-pressed', mode === gen.mode);
  }
  // The shapes sit with the other video choices, or in the bottom row for images.
  opts.hidden = !video;
  const shapes = $('#gen-aspects');
  if (!video) { $('#gen-go').title = ''; $('#gen .gen-row .grow').before(shapes); return; }
  const m = modelInfo(gen.model);
  if (!m) { opts.replaceChildren(shapes); return; }
  fitVideoChoices(m);
  const sound = el('button', 'chip gen-sound' + (m.audio === 'always' || (m.audio === 'optional' && gen.audio) ? ' on' : ''));
  sound.type = 'button';
  const hasSound = m.audio === 'always' || (m.audio === 'optional' && gen.audio);
  sound.innerHTML = icon(hasSound ? 'sound' : 'mute', 15);
  sound.append(el('span', '', hasSound ? 'Sound' : 'No sound'));
  sound.disabled = m.audio !== 'optional';
  sound.title = { optional: 'With or without sound', always: 'This model always adds sound', never: 'This model makes silent videos' }[m.audio];
  sound.onclick = () => { gen.audio = !gen.audio; renderGenControls(); };
  opts.replaceChildren(
    shapes,
    optSelect(lengthsFor(m).length < 2 ? 'With references, this model only makes this length' : 'Length', lengthsFor(m), gen.duration, (d) => `${d} s`, (v) => { gen.duration = +v; }),
    optSelect('Resolution', sizesFor(m), gen.resolution, (r) => r, (v) => { gen.resolution = v; }),
    sound,
  );
  const cost = videoCost(m);
  const price = $('#gen-model .chip-price');
  const total = cost && `About ${usd(cost.total)} for this video (${gen.duration} s)`;
  price.textContent = cost ? perSecond(cost.rate) : '';
  price.title = cost ? `${total}. ${videoRateHint(m)}` : 'Price unknown';
  $('#gen-go').title = total || '';
  matchFrame();
});

// A new start frame: give the video its shape.
const startKey = () => { const r = withRole('start')[0]; return r ? refKey(r) : null; };
function matchFrame() {
  const r = withRole('start')[0];
  const key = startKey();
  if (key === gen.frameKey) return;
  gen.frameKey = key;
  if (!r) return;
  const img = new Image();
  img.onload = () => {
    const can = aspectsFor(gen.model);
    if (gen.mode !== 'video' || gen.frameKey !== key || !can.length) return;
    const off = (a) => Math.abs(Math.log(ratio(a) / (img.naturalWidth / img.naturalHeight)));
    gen.aspect = can.reduce((best, a) => (off(a) < off(best) ? a : best));
    renderGenControls();
  };
  img.src = r.thumb;
}

// ---------- making one ----------

const starting = new Map();   // generation id -> our own placeholder, until the board's shows up

function generateVideo(job) {
  const w = 400, h = Math.round(w / ratio(job.aspect || '16:9'));
  const n = job.exact ? 0 : world.querySelectorAll('.generating').length;
  const x = Math.round(job.at.x - w / 2 + n * 28), y = Math.round(job.at.y - h / 2 + n * 28);
  const { ph, meta } = placeholder({ x, y, w, h }, job.prompt, `Starting ${modelLabel(job.model)}`);
  updateEmpty();
  const images = (role) => job.refs.filter((r) => (r.role || 'ref') === role).map(refInput);
  request('POST', '/api/videos/generate', {
    prompt: job.prompt, model: job.model, aspect_ratio: job.aspect, resolution: job.resolution, duration: job.duration,
    audio: modelInfo(job.model)?.audio === 'optional' ? job.audio : undefined,
    first_frame: images('start')[0], last_frame: images('end')[0], references: images('ref'), x, y, w, page: currentPage,
  }).then((g) => {
    if (jobNodes.has(g.id)) return ph.remove();
    starting.set(g.id, ph);
    setTimeout(() => { starting.delete(g.id); ph.remove(); updateEmpty(); }, 3000);
  }).catch((err) => {
    const at = { x: x + w / 2, y: y + h / 2 };
    failPlaceholder(ph, meta, modelLabel(job.model), err.message, {
      retry: () => { ph.remove(); generateVideo({ ...job, at, exact: true }); },
      edit: () => { ph.remove(); updateEmpty(); openGen({ ...job, mode: 'video', at }); },
      dismiss: () => { ph.remove(); updateEmpty(); },
    });
    if (/API key/i.test(err.message)) gen.settings = null;
  });
}

// ---------- placeholders for the board's jobs ----------

const jobNodes = new Map();   // generation id -> { ph, text, g, key }

const isJobNode = (n) => [...jobNodes.values()].some((j) => j.ph === n);

// What to ask for to make the same video again.
async function jobAgain(g) {
  const j = g.job;
  return {
    ...await remake(g),
    ...(j ? { at: { x: j.x + j.w / 2, y: j.y + j.h / 2 }, exact: true } : {}),
  };
}

function renderJobs() {
  const jobs = (board?.jobs || []).filter((g) => g.job.page === currentPage);
  const keep = new Set(jobs.map((g) => g.id));
  for (const [id, n] of jobNodes) {
    if (!keep.has(id) || !n.ph.isConnected) { n.ph.remove(); jobNodes.delete(id); }
  }
  for (const g of jobs) {
    starting.get(g.id)?.remove();
    starting.delete(g.id);
    const old = jobNodes.get(g.id);
    if (old && old.g.status === g.status) { old.g = g; continue; }
    old?.ph.remove();
    const { ph, meta, text } = placeholder(g.job, g.prompt, '');
    jobNodes.set(g.id, { ph, text, g });
    if (g.status === 'failed') {
      const dismiss = () => request('DELETE', `/api/generations/${encodeURIComponent(g.id)}/placeholder`).catch((err) => toast(err.message));
      failPlaceholder(ph, meta, genModel(g)[0], g.error || 'The video couldn’t be made', {
        retry: async () => {
          const job = await jobAgain(g);
          await dismiss();
          // Not the same video without all its images: let the user decide.
          if (job.missing) openGen(job); else generateVideo(job);
        },
        edit: async () => { const job = await jobAgain(g); await dismiss(); openGen(job); },
        dismiss,
      });
    }
  }
  tickJobs();
  updateEmpty();
}

function tickJobs() {
  for (const { text, g } of jobNodes.values()) {
    if (g.status !== 'running') continue;
    const s = Math.max(0, Math.floor(Date.now() / 1000 - g.started));
    const t = `${genModel(g)[0]} · ${g.progress ? g.progress + '% · ' : ''}${clockTime(s)}`;
    if (text.textContent !== t) text.textContent = t;
  }
}
setInterval(tickJobs, 1000);
