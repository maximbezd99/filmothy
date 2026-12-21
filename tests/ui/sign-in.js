// Signing in with OpenRouter, against a stand-in.
const { chromium } = require('./browser'); const fs = require('fs'); const os = require('os');
const S = __dirname + '/../files', ok = (n, c, x = '') => console.log(c ? 'ok  ' : 'FAIL', n, typeof x === 'string' ? x : JSON.stringify(x));
const cfg = process.env.CONFIG + '/moodboard/'; const M = process.env.AUTH;
const ip = '127.0.0.2';   // not 'localhost', but somewhere WebGPU is allowed
(async () => {
  const br = await chromium.launch(); const c = await br.newContext({ viewport: { width: 1000, height: 800 }, colorScheme: 'dark' });
  const errs = []; const open = async (host) => { const p = await c.newPage(); p.setDefaultTimeout(8000); p.on('pageerror', (e) => errs.push(e.message)); await p.goto(`http://${host}:${process.env.PORT}`); await p.evaluate(() => moodboard.scriptsReady); return p; };
  const pop = async (p, sel) => { const w = c.waitForEvent('page'); await p.click(sel); const t = await w; await t.waitForSelector('#ok, #c'); return t; };
  let p = await open('127.0.0.1'); await p.evaluate(() => moodboard.connectModal()); await p.waitForTimeout(400); await p.screenshot({ path: process.env.OUT + '/50-connect.png' });
  ok('one sign-in offered, no Kling', (await p.$$eval('.connect-row .btn', (b) => b.map((x) => x.textContent).filter((t) => t === 'Sign in').length)) === 1 && !/kling/i.test(await p.textContent('body')));
  // OpenRouter on localhost: by itself
  await p.click('.connect-row .btn:text-is("Sign in") >> nth=0'); await p.waitForSelector('.sign .modal-title'); await p.waitForTimeout(400); await p.screenshot({ path: process.env.OUT + '/53-or.png' }); let t = await pop(p, '.modal .btn.dark');
  await t.click('#no'); await t.waitForSelector('h1'); ok('denied page', /Not connected/.test(await t.textContent('h1')));
  await p.waitForSelector('.sign-error:has-text("access_denied")'); ok('denied: says so, can retry', true);
  t = await pop(p, '.modal .btn.dark'); await t.click('#ok').catch(() => {}); await p.waitForFunction(() => /Connected …1234/.test(document.body.textContent)); ok('OpenRouter connected by itself', fs.readFileSync(cfg + 'openrouter.key', 'utf8').trim() === 'sk-or-signed1234');
  const st = JSON.stringify(await (await fetch(process.env.BASE + '/api/settings')).json()); ok('no tokens in settings', !/at\d|rt\d|signed/.test(st));
  // over the network: bring the code back
  p = await open(ip); await p.evaluate(() => moodboard.signInModal()); t = await pop(p, '.modal .btn.dark'); const code = await t.textContent('#c'); await t.close();
  await p.fill('.modal .field', 'wrong'); await p.click('.modal .btn.dark'); await p.waitForFunction(() => document.querySelector('.sign-error').textContent); ok('wrong code explained', true, await p.textContent('.sign-error'));
  await p.fill('.modal .field', code); await p.click('.modal .btn.dark'); await p.waitForFunction(() => moodboard.$('#modal-root').hidden); ok('OpenRouter by code', true);
  ok('Kling routes gone', (await Promise.all(['/api/kling/account', '/oauth/kling'].map((u) => fetch(process.env.BASE + u)))).every((r) => r.status === 404) && (await fetch(process.env.BASE + '/api/connect/kling/start', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{"origin":"http://localhost"}' })).status === 404);
  ok('no errors', !errs.length, errs.join()); process.exit(0);
})().catch((e) => { console.log('CRASH', e.stack.slice(0, 600)); process.exit(1); });
