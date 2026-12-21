// OpenRouter, for generating: signing in in the browser, or giving a key. On
// localhost the sign-in tab comes back by itself. At any other address it can't:
// OpenRouter then shows a code, and the user brings it back.

import { request, sleep } from '../core/api.js';
import { gen } from '../core/state.js';
import { sentence } from '../lib/format.js';
import { button, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';

// `then` runs once signed in; `back` when the dialog is left.
export function signInModal(then, back) {
  let over = false;

  modal((box, close) => {
    const body = el('div');
    const leave = () => { over = true; close(); back?.(); };
    const x = el('button', 'icon-btn sm sign-x', { type: 'button', title: 'Close (Esc)', innerHTML: icon('x', 16), onclick: leave });
    box.append(x, el('h2', 'modal-title', 'Sign in to OpenRouter'), body);

    const ask = (error) => {
      const foot = el('div', 'sign-foot');
      const parts = [el('p', 'modal-sub', 'One account for models from Google, OpenAI, Black Forest Labs and others. What you generate is billed to it.')];
      foot.append(button('Use an API key instead', 'ghost', () => { over = true; close(); keyModal(then, back); }));
      if (error) parts.push(el('p', 'sign-error', error));
      foot.prepend(button('Continue with OpenRouter', 'dark', go));
      body.replaceChildren(...parts, foot);
    };

    async function go() {
      // Opened right away: browsers block tabs that open later than the click.
      const tab = window.open('about:blank', '_blank');
      let s;
      try {
        s = await request('POST', '/api/connect/openrouter/start', { origin: location.origin });
      } catch (err) {
        tab?.close();
        return ask(err.message);
      }
      if (tab) { tab.opener = null; tab.location.href = s.url; }
      wait(s);
    }

    function wait(s) {
      const done = async () => {
        if (over) return;
        over = true;
        gen.settings = await request('GET', '/api/settings').catch(() => gen.settings);
        close();
        toast('Connected to OpenRouter');
        then?.();
      };
      const open = el('a', 'btn ghost', { textContent: 'Open the page again', href: s.url, target: '_blank', rel: 'noopener' });
      const foot = el('div', 'sign-foot');
      foot.append(open);
      if (s.back === 'auto') {
        body.replaceChildren(el('p', 'modal-sub', `Approve access in the tab that just opened. This closes by itself when it’s done.`), foot);
        let on = true;
        (async () => {
          while (on && !over && box.isConnected) {
            await sleep(1200);
            const r = await request('GET', `/api/connect/${s.id}`).catch(() => null);
            if (over || !on || !r) continue;
            if (r.status === 'done') return done();
            if (r.status === 'failed') { on = false; return ask(r.error); }
          }
        })();
        return;
      }
      const form = el('form'), input = el('input', 'field', { placeholder: 'Paste the code', autocomplete: 'off', spellcheck: false }), error = el('p', 'sign-error');
      const steps = el('ol', 'sign-steps');
      const step = (...t) => { const li = el('li'); li.append(...t); steps.append(li); };
      step('In the tab that just opened, approve access.');
      step('OpenRouter then shows a code. Copy it and paste it here.');
      const save = button('Connect', 'dark', null, 'submit');
      foot.prepend(save);
      form.append(steps, input, error, foot);
      form.onsubmit = async (e) => {
        e.preventDefault();
        if (!input.value.trim()) return input.focus();
        save.disabled = true;
        error.textContent = '';
        try {
          await request('POST', `/api/connect/${s.id}`, { pasted: input.value });
          done();
        } catch (err) {
          error.textContent = err.message;
          save.disabled = false;
          input.select();
        }
      };
      body.replaceChildren(form);
      setTimeout(() => input.focus(), 30);
    }
    ask();
  }, 'sign', () => { over = true; back?.(); });
}

// `then` runs after a key is saved; `back` when the dialog is left (cancel, remove).
// The key is either pasted (the app saves it to its own key file) or read
// from a file the user already has.
function keyModal(then, back) {
  const s = gen.settings?.openrouter;
  const ownFile = s?.file && !s.file_managed ? s.file : '';
  let mode = ownFile ? 'file' : 'key';
  modal((box, close) => {
    const form = el('form'), input = el('input', 'field', { autocomplete: 'off', spellcheck: false });
    const help = el('p', 'key-help'), toggle = el('button', 'link-btn', { type: 'button' });

    const showMode = () => {
      input.value = mode === 'file' ? ownFile : '';
      input.type = mode === 'file' ? 'text' : 'password';
      input.placeholder = mode === 'file' ? '~/.secrets/openrouter' : 'sk-or-…';
      help.replaceChildren();
      if (mode === 'file') {
        help.append('A text file with your OpenRouter key in it. Moodboard reads the key from that file each time and doesn’t copy it anywhere.');
        toggle.textContent = 'Paste the key instead';
      } else {
        const a = el('a', '', { textContent: 'openrouter.ai/keys', href: 'https://openrouter.ai/keys', target: '_blank', rel: 'noopener' });
        help.append('Create one at ', a, '. It’s saved in its own file in Moodboard’s settings folder, readable only by you. What you generate is billed to your OpenRouter account.');
        toggle.textContent = 'Use a key file instead';
      }
      input.focus();
    };
    toggle.onclick = () => { mode = mode === 'file' ? 'key' : 'file'; showMode(); };

    const foot = el('div', 'modal-foot');
    foot.append(toggle);
    const save = button(s?.connected ? 'Save' : 'Connect', 'dark', null, 'submit');
    foot.append(el('span', 'grow'), button('Cancel', 'ghost', () => { close(); back?.(); }), save);
    form.append(input, help, foot);
    form.onsubmit = async (e) => {
      e.preventDefault();
      const value = input.value.trim();
      if (!value) return input.focus();
      save.disabled = true;
      save.textContent = 'Checking…';
      try {
        gen.settings = await request('PUT', '/api/settings/openrouter', mode === 'file' ? { file: value } : { key: value });
        close();
        then?.();
      } catch (err) {
        toast(sentence(err.message));
        save.disabled = false;
        save.textContent = s?.connected ? 'Save' : 'Connect';
        input.select();
      }
    };
    box.append(
      el('h2', 'modal-title', 'OpenRouter key'),
      el('p', 'modal-sub', s?.connected || s?.file
        ? 'Paste a new key, or choose a file that holds one. It’s checked with OpenRouter before it’s saved.'
        : 'Moodboard generates images and videos with OpenRouter, which offers models from Google, OpenAI, Black Forest Labs and others. Add your OpenRouter API key to start.'),
      form,
    );
    showMode();
    setTimeout(() => input.focus(), 30);
  }, '', back);
}
