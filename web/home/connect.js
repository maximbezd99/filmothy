// The Connect dialog (the info buttons): addresses for AI assistants (MCP) and
// scripts (REST API), and the OpenRouter key.

import { request } from '../core/api.js';
import { gen } from '../core/state.js';
import { closeGen } from '../generate/panel.js';
import { button, copyButton, el, toast } from '../ui/dom.js';
import { modal } from '../ui/modal.js';
import { signInModal } from './openrouter.js';

// How to connect an AI assistant (MCP) or a script (REST API).
export function connectModal() {
  const base = location.origin;
  modal((box, close) => {
    const row = (label, value) => {
      const r = el('div', 'connect-row');
      const field = el('div', 'copy-field');
      field.append(el('code', '', value), copyButton('icon-btn', 'Copy', value));
      r.append(el('label', '', label), field);
      return r;
    };
    const foot = el('div', 'modal-foot');
    foot.append(el('span', 'grow'), button('Done', 'dark', close));
    box.append(
      el('h2', 'modal-title', 'Connect'),
      row('MCP server', `${base}/mcp`),
      row('Add to Claude Code', `claude mcp add --transport http moodboard ${base}/mcp`),
      row('Add to Codex', `codex mcp add moodboard --url ${base}/mcp`),
      row('REST API (OpenAPI spec)', `${base}/openapi.json`),
      keyRow(),
      foot,
    );
  }, 'wide');
}

// OpenRouter key status, with connect / change / remove.
function keyRow() {
  const r = el('div', 'connect-row');
  const line = el('div', 'key-line');
  r.append(el('label', '', 'OpenRouter (for generating images and videos)'), line);
  const status = (text, sub, cls = '') => {
    const st = el('div', 'key-status ' + cls);
    st.append(el('div', '', text));
    if (sub) st.append(el('div', 'key-file', { textContent: sub, title: sub }));
    return st;
  };
  const render = () => {
    const s = gen.settings?.openrouter;
    line.replaceChildren();
    if (!s) return line.append(status('Checking…', '', 'muted'));
    const change = button(s.connected || s.file ? 'Change' : 'Sign in', 'ghost sm', () => signInModal(connectModal, connectModal));
    const remove = button('Remove', 'ghost sm danger', async () => {
      try {
        gen.settings = await request('DELETE', '/api/settings/openrouter');
        closeGen();
        render();
      } catch (err) { toast(err.message); }
    });
    if (s.file && s.file_error) {
      line.append(status(`Can’t read the key file: ${s.file_error}`, s.file, 'error'), change, remove);
    } else if (s.file) {
      remove.title = s.file_managed ? 'Delete the saved key' : 'Stop using this file (the file itself is kept)';
      line.append(status(`Connected ${s.hint}`, s.file), change, remove);
    } else if (s.from_env) {
      line.append(status(`Connected ${s.hint}`, 'from the OPENROUTER_API_KEY environment variable'), change);
    } else {
      line.append(status('Not connected', '', 'muted'), change);
    }
  };
  render();
  request('GET', '/api/settings').then((s) => { gen.settings = s; render(); }).catch(() => {});
  return r;
}

// The info buttons open it.
export function install() {
  for (const b of document.querySelectorAll('.info-btn')) b.onclick = connectModal;
}
