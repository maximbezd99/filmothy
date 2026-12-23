// OpenRouter, for generating: signing in in the browser, or giving a key.

import { request, sleep } from '../core/api.js';
import { gen } from '../core/state.js';
import { sentence } from '../lib/format.js';
import { button, el, toast } from './dom.js';
import { icon } from './icons.js';
import { modal } from './modal.js';

// `then` runs once signed in; `back` when the dialog is left.
export function signInModal(then, back) {
  let over = false;
  modal((box, close) => {
    const leave = () => { over = true; close(); };
    const dialog = {
      body: el('div'),
      left: () => over || !box.isConnected,
      useKey: () => { leave(); keyModal(then, back); },
      async done() {
        if (over) return;
        over = true;
        gen.settings = await request('GET', '/api/settings').catch(() => gen.settings);
        close();
        toast('Connected to OpenRouter');
        then?.();
      },
    };
    const x = el('button', 'icon-btn sm sign-x', {
      type: 'button', title: 'Close (Esc)', innerHTML: icon('x', 16), onclick: () => { leave(); back?.(); },
    });
    box.append(x, el('h2', 'modal-title', 'Sign in to OpenRouter'), dialog.body);
    askToSignIn(dialog);
  }, 'sign', () => { over = true; back?.(); });
}

function askToSignIn(dialog, error) {
  const foot = el('div', 'sign-foot');
  foot.append(
    button('Continue with OpenRouter', 'dark', () => openSignIn(dialog)),
    button('Use an API key instead', 'ghost', dialog.useKey),
  );
  const parts = [el('p', 'modal-sub',
    'One account for models from Google, OpenAI, Black Forest Labs and others. What you generate is billed to it.')];
  if (error) parts.push(el('p', 'sign-error', error));
  dialog.body.replaceChildren(...parts, foot);
}

async function openSignIn(dialog) {
  // Opened right away: browsers block tabs that open later than the click.
  const tab = window.open('about:blank', '_blank');
  let s;
  try {
    s = await request('POST', '/api/connect/openrouter/start', { origin: location.origin });
  } catch (err) {
    tab?.close();
    return askToSignIn(dialog, err.message);
  }
  if (tab) { tab.opener = null; tab.location.href = s.url; }
  const foot = el('div', 'sign-foot');
  foot.append(el('a', 'btn ghost', { textContent: 'Open the page again', href: s.url, target: '_blank', rel: 'noopener' }));
  // Only on localhost can OpenRouter send the tab back here; anywhere else it shows a code.
  if (s.back === 'auto') waitForTab(dialog, s.id, foot); else askForCode(dialog, s.id, foot);
}

async function waitForTab(dialog, id, foot) {
  dialog.body.replaceChildren(
    el('p', 'modal-sub', 'Approve access in the tab that just opened. This closes by itself when it’s done.'), foot);
  while (!dialog.left()) {
    await sleep(1200);
    const r = await request('GET', `/api/connect/${id}`).catch(() => null);
    if (dialog.left() || !r) continue;
    if (r.status === 'done') return dialog.done();
    if (r.status === 'failed') return askToSignIn(dialog, r.error);
  }
}

function askForCode(dialog, id, foot) {
  const form = el('form'), error = el('p', 'sign-error'), steps = el('ol', 'sign-steps');
  const input = el('input', 'field', { placeholder: 'Paste the code', autocomplete: 'off', spellcheck: false });
  const save = button('Connect', 'dark', null, 'submit');
  steps.append(
    el('li', '', 'In the tab that just opened, approve access.'),
    el('li', '', 'OpenRouter then shows a code. Copy it and paste it here.'),
  );
  foot.prepend(save);
  form.append(steps, input, error, foot);
  form.onsubmit = async (e) => {
    e.preventDefault();
    if (!input.value.trim()) return input.focus();
    save.disabled = true;
    error.textContent = '';
    try {
      await request('POST', `/api/connect/${id}`, { pasted: input.value });
      dialog.done();
    } catch (err) {
      error.textContent = err.message;
      save.disabled = false;
      input.select();
    }
  };
  dialog.body.replaceChildren(form);
  setTimeout(() => input.focus(), 30);
}

// `then` runs after a key is saved; `back` when the dialog is left (cancel, remove).
function keyModal(then, back) {
  const s = gen.settings?.openrouter, label = s?.connected ? 'Save' : 'Connect';
  modal((box, close) => {
    const form = el('form'), foot = el('div', 'modal-foot'), save = button(label, 'dark', null, 'submit');
    const field = keyField(s?.file && !s.file_managed ? s.file : '');
    foot.append(field.toggle, el('span', 'grow'), button('Cancel', 'ghost', () => { close(); back?.(); }), save);
    form.append(field.input, field.help, foot);
    form.onsubmit = async (e) => {
      e.preventDefault();
      if (!field.input.value.trim()) return field.input.focus();
      save.disabled = true;
      save.textContent = 'Checking…';
      try {
        gen.settings = await request('PUT', '/api/settings/openrouter', field.value());
        close();
        then?.();
      } catch (err) {
        toast(sentence(err.message));
        save.disabled = false;
        save.textContent = label;
        field.input.select();
      }
    };
    box.append(
      el('h2', 'modal-title', 'OpenRouter key'),
      el('p', 'modal-sub', s?.connected || s?.file
        ? 'Paste a new key, or choose a file that holds one. It’s checked with OpenRouter before it’s saved.'
        : 'Moodboard generates images and videos with OpenRouter, which offers models from Google, OpenAI, Black Forest Labs and others. '
          + 'Add your OpenRouter API key to start.'),
      form,
    );
    field.show();
    setTimeout(() => field.input.focus(), 30);
  }, '', back);
}

// The key itself, or a file that has it (`file`: the user's own one, used now).
function keyField(file) {
  let fromFile = !!file;
  const input = el('input', 'field', { autocomplete: 'off', spellcheck: false });
  const help = el('p', 'key-help'), toggle = el('button', 'link-btn', { type: 'button' });
  const show = () => {
    input.value = fromFile ? file : '';
    input.type = fromFile ? 'text' : 'password';
    input.placeholder = fromFile ? '~/.secrets/openrouter' : 'sk-or-…';
    toggle.textContent = fromFile ? 'Paste the key instead' : 'Use a key file instead';
    if (fromFile) {
      help.textContent = 'A text file with your OpenRouter key in it. '
        + 'Moodboard reads the key from that file each time and doesn’t copy it anywhere.';
    } else {
      const a = el('a', '', { textContent: 'openrouter.ai/keys', href: 'https://openrouter.ai/keys', target: '_blank', rel: 'noopener' });
      help.replaceChildren('Create one at ', a, '. It’s saved in its own file in Moodboard’s settings folder, readable only by you. '
        + 'What you generate is billed to your OpenRouter account.');
    }
    input.focus();
  };
  toggle.onclick = () => { fromFile = !fromFile; show(); };
  return { input, help, toggle, show, value: () => (fromFile ? { file: input.value.trim() } : { key: input.value.trim() }) };
}
