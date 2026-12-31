import { request } from '../core/api.js';
import { hooks } from '../core/hooks.js';
import { gen } from '../core/state.js';
import { button, copyButton, el, toast } from '../ui/dom.js';
import { modal } from '../ui/modal.js';
import { signInModal } from '../ui/sign-in.js';

export function connectModal() {
  const base = location.origin;
  modal((box, close) => {
    const foot = el('div', 'modal-foot');
    foot.append(el('span', 'grow'), button('Done', 'dark', close));
    box.append(
      el('h2', 'modal-title', 'Connect'),
      addressRow('MCP server', `${base}/mcp`),
      addressRow('Add to Claude Code', `claude mcp add --transport http filmothy ${base}/mcp`),
      addressRow('Add to Codex', `codex mcp add filmothy --url ${base}/mcp`),
      addressRow('REST API (OpenAPI spec)', `${base}/openapi.json`),
      keyRow(),
      accountRow(),
      foot,
    );
  }, 'wide');
}

function addressRow(label, value) {
  const r = el('div', 'connect-row'), field = el('div', 'copy-field');
  field.append(el('code', '', value), copyButton('icon-btn', 'Copy', value));
  r.append(el('label', '', label), field);
  return r;
}

function keyRow() {
  const r = el('div', 'connect-row'), line = el('div', 'key-line');
  const render = () => line.replaceChildren(...keyLine(gen.settings?.openrouter, render));
  r.append(el('label', '', 'OpenRouter (for generating images and videos)'), line);
  render();
  request('GET', '/api/settings')
    .then((s) => { gen.settings = s; render(); })
    .catch((err) => { if (!gen.settings) line.replaceChildren(keyStatus(`Can’t check: ${err.message}`, '', 'error')); });
  return r;
}

// Only there when Filmothy asks for a username and passcode.
function accountRow() {
  const r = el('div', 'connect-row'), line = el('div', 'key-line');
  r.hidden = true;
  r.append(el('label', '', 'Signed in'), line);
  const leave = button('Sign out', 'ghost sm', async () => {
    try {
      await request('POST', '/logout');
      location.reload();
    } catch (err) { toast(err.message); }
  });
  request('GET', '/api/account').then(({ username }) => {
    r.hidden = !username;
    line.replaceChildren(keyStatus(username, ''), leave);
  }).catch((err) => console.debug('Who’s signed in:', err));
  return r;
}

function keyStatus(text, sub, cls = '') {
  const st = el('div', 'key-status ' + cls);
  st.append(el('div', '', text));
  if (sub) st.append(el('div', 'key-file', { textContent: sub, title: sub }));
  return st;
}

function keyLine(s, render) {
  if (!s) return [keyStatus('Checking…', '', 'muted')];
  const change = button(s.connected || s.file ? 'Change' : 'Sign in', 'ghost sm', () => signInModal(connectModal, connectModal));
  if (s.file) {
    const remove = button('Remove', 'ghost sm danger', async () => {
      try {
        gen.settings = await request('DELETE', '/api/settings/openrouter');
        for (const f of hooks.signedOut) f();
        render();
      } catch (err) { toast(err.message); }
    });
    if (s.file_error) return [keyStatus(`Can’t read the key file: ${s.file_error}`, s.file, 'error'), change, remove];
    remove.title = s.file_managed ? 'Delete the saved key' : 'Stop using this file (the file itself is kept)';
    return [keyStatus(`Connected ${s.hint}`, s.file), change, remove];
  }
  if (s.from_env) return [keyStatus(`Connected ${s.hint}`, 'from the OPENROUTER_API_KEY environment variable'), change];
  return [keyStatus('Not connected', '', 'muted'), change];
}

export function install() {
  for (const b of document.querySelectorAll('.info-btn')) b.onclick = connectModal;
}
