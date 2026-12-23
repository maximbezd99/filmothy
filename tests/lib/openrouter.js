// Stands in for OpenRouter, so that tests cost nothing.
const http = require('http'), fs = require('fs'), path = require('path'), crypto = require('crypto');
const { png, sizeOf } = require('./pictures');
const FILES = path.join(__dirname, '../files/');

const KEY = 'testkey', SIGNED_IN_KEY = 'sk-or-signed1234';
const PLAIN_MODEL = {
  id: 'google/gemini-3.1-flash-image', name: 'Google: Nano', created: 1,
  supported_parameters: { aspect_ratio: { values: ['1:1'] }, input_references: { max: 4 } },
};

// Those of the model that PLAIN_MODEL is named after.
const RATIOS = ['1:1', '2:3', '3:2', '3:4', '4:3', '4:5', '5:4', '9:16', '16:9', '21:9'];

/// As real models do it: in the shape that's asked for, or as near as they come to the first reference's.
function shaped(r) {
  const of = (ratio) => ratio.split(':').reduce((w, h) => w / h), [first] = r.input_references || [];
  const [w, h] = first ? sizeOf(Buffer.from(first.image_url.url.split(',')[1], 'base64')) : [1, 1];
  const off = (ratio) => Math.abs(Math.log(of(ratio) / (w / h)));
  const shape = of(r.aspect_ratio || RATIOS.reduce((a, b) => (off(b) < off(a) ? b : a)));
  return png(Math.round(512 * Math.sqrt(shape)), Math.round(512 / Math.sqrt(shape)));
}

/// A prompt can say REFUSE, FAIL, NEED<n> (asked n times before it's done), SLOW<n> (answered after n ms), DRAWING (an SVG), NOTHING or ELSEWHERE.
/// `elsewhere`: another server's address, which answers then point to. `shapes`: images come as `shaped`, not all tall.
exports.start = async ({ models = [], elsewhere, log, shapes } = {}) => {
  const plain = shapes ? { ...PLAIN_MODEL, supported_parameters: { ...PLAIN_MODEL.supported_parameters, aspect_ratio: { values: RATIOS } } } : PLAIN_MODEL;
  const jobs = new Map(), codes = new Map(), asked = [], signIns = [];
  // What each picture shows, in words, by its bytes in base64.
  const pictures = new Map(), embedded = [];
  const note = (r) => { asked.push(r); if (log) fs.appendFileSync(log, JSON.stringify(r) + '\n'); };
  if (log) fs.writeFileSync(log, '');
  const server = http.createServer(async (req, res) => {
    const parts = []; for await (const p of req) parts.push(p);
    const raw = Buffer.concat(parts).toString(), url = new URL(req.url, 'http://x'), at = url.pathname, q = Object.fromEntries(url.searchParams);
    const out = (o, code = 200, type = 'application/json', more = {}) => {
      res.writeHead(code, { 'content-type': type, ...more });
      res.end(Buffer.isBuffer(o) || typeof o === 'string' ? o : JSON.stringify(o));
    };
    const error = (code, message) => out({ error: { message } }, code);
    const key = (req.headers.authorization || '').replace('Bearer ', ''), allowed = key === KEY || key === SIGNED_IN_KEY;
    let m;

    if (req.method === 'GET') {
      if (at === '/videos/models') return out(fs.readFileSync(FILES + 'video-models.json'));
      if (at === '/images/models') return out({ data: [plain, ...models] });
      if ((m = /^\/images\/models\/(.+)\/endpoints$/.exec(at))) {
        const { pricing } = models.find((x) => x.id === m[1]) || {};
        return pricing ? out({ endpoints: [{ pricing }] }) : error(404, 'nope');
      }
      if (at === '/key') return out({}, allowed ? 200 : 401);
      if ((m = /^\/videos\/([\w-]+)(\/content)?$/.exec(at)) && jobs.has(m[1])) {
        const j = jobs.get(m[1]);
        if (!allowed) return error(401, 'no key');
        if (m[2]) return out(fs.readFileSync(FILES + 'clip.mp4'), 200, 'video/mp4');
        j.polls++;
        if (j.polls === 2) return out({}, 503);   // it happens: the board must ask again
        if (j.polls < j.need) return out({ status: 'in_progress', progress: j.polls * 10 });
        if (j.prompt.includes('FAIL')) return out({ status: 'failed', error: 'Generated video rejected by content moderation.' });
        const from = j.prompt.includes('ELSEWHERE') ? elsewhere : base;
        return out({ status: 'completed', unsigned_urls: [`${from}/videos/${m[1]}/content?index=0`], usage: { cost: 0.5 } });
      }
      if (at === '/auth') {
        if (q.code_challenge_method !== 'S256') return error(400, 'S256 only');
        const c = 'code' + codes.size; codes.set(c, q); signIns.push(q);
        if (!q.callback_url) return out(`<b id=c>${c}</b>`, 200, 'text/html');
        const back = (o) => q.callback_url + '?' + new URLSearchParams({ ...o, state: q.state });
        return out(`<a id=ok href="${back({ code: c })}">ok</a> <a id=no href="${back({ error: 'access_denied' })}">no</a>`, 200, 'text/html');
      }
      return error(404, 'nope');
    }

    const r = raw ? JSON.parse(raw) : {};
    if (at === '/embeddings') {
      if (!allowed) return error(401, 'no key');
      // To see what's shown meanwhile.
      if (r.input.some((x) => typeof x === 'string' && x.includes('SLOW'))) await new Promise((ok) => setTimeout(ok, 2500));
      const data = r.input.map((x, index) => {
        if (typeof x === 'string') { embedded.push({ text: x }); return { index, embedding: vector(x) }; }
        const url = x.content[0].image_url.url, bytes = url.slice(url.indexOf(',') + 1);
        embedded.push({ picture: url.slice(0, 30) });
        return { index, embedding: pictures.has(bytes) ? vector(pictures.get(bytes)) : vector('', bytes) };
      });
      return out({ data, usage: { cost: 0.0001 * data.length } });
    }
    if (at === '/auth/keys') {
      const c = codes.get(r.code); codes.delete(r.code);
      const proof = crypto.createHash('sha256').update(String(r.code_verifier)).digest('base64url');
      return c && proof === c.code_challenge ? out({ key: SIGNED_IN_KEY }) : error(403, 'Invalid code');
    }
    if (at !== '/images' && at !== '/videos') return error(404, 'nope');
    if (!allowed) return error(401, 'no key');
    for (const f of r.frame_images || []) f.image_url.url = f.image_url.url.slice(0, 30);
    note(r);
    const slow = /SLOW(\d+)/.exec(r.prompt);
    if (slow) await new Promise((ok) => setTimeout(ok, +slow[1]));
    if (r.prompt.includes('REFUSE')) return error(403, 'Prompt was flagged');
    if (at === '/images') {
      const drawing = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>');
      const made = r.prompt.includes('DRAWING') ? drawing : shapes ? shaped(r) : fs.readFileSync(FILES + 'tall.png');
      const data = r.prompt.includes('NOTHING') ? [] : [{ b64_json: made.toString('base64') }];
      return out({ data, usage: { cost: 0.04 } }, 200, 'application/json', { 'x-provider-name': 'Stand-in', 'x-generation-id': 'gen-1' });
    }
    const id = `job-${jobs.size + 1}-${Date.now()}`;
    jobs.set(id, { polls: 0, prompt: r.prompt, need: +(/NEED(\d+)/.exec(r.prompt)?.[1] || 4) });
    out({ id, polling_url: `${r.prompt.includes('ELSEWHERE') ? elsewhere : base}/videos/${id}`, status: 'pending' }, 202);
  });
  // Or it hangs up on the app now and then, just as that asks for something.
  server.keepAliveTimeout = server.headersTimeout = server.requestTimeout = 0;
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const base = 'http://127.0.0.1:' + server.address().port;
  return { base, asked, signIns, pictures, embedded, close: () => { server.closeAllConnections?.(); server.close(); } };
};
/// Each word gives it a share, so things that share words are close.
function vector(words, noise) {
  const v = new Array(3072).fill(0);
  if (noise) {
    const h = crypto.createHash('sha256').update(noise).digest();
    for (let i = 0; i < 768; i++) v[i] = h[i % 32] / 255 - 0.5 + Math.sin(i * h[(i * 7) % 32]) * 0.1;
  }
  for (const w of words.toLowerCase().match(/[a-z]{3,}/g) || []) v[crypto.createHash('md5').update(w).digest().readUInt16BE(0) % 768] += 1;
  if (!v.some((x) => x)) v[0] = 1;
  return v;
}

exports.KEY = KEY;
exports.SIGNED_IN_KEY = SIGNED_IN_KEY;
