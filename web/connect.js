// Signing in to OpenRouter in the browser. On localhost the new tab comes back
// by itself. At any other address it can't: OpenRouter then shows a code, and
// the user brings it back.

// `then` runs once signed in; `back` when the dialog is left.
function signInModal(then, back) {
  let over = false;

  modal((box, close) => {
    const body = el('div');
    const leave = () => { over = true; close(); back?.(); };
    const x = el('button', 'icon-btn sm sign-x');
    x.type = 'button';
    x.title = 'Close (Esc)';
    x.innerHTML = icon('x', 16);
    x.onclick = leave;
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
      const open = el('a', 'btn ghost', 'Open the page again');
      open.href = s.url;
      open.target = '_blank';
      open.rel = 'noopener';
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
      const form = el('form'), input = el('input', 'field'), error = el('p', 'sign-error');
      const steps = el('ol', 'sign-steps');
      const step = (...t) => { const li = el('li'); li.append(...t); steps.append(li); };
      step('In the tab that just opened, approve access.');
      step('OpenRouter then shows a code. Copy it and paste it here.');
      input.placeholder = 'Paste the code';
      input.autocomplete = 'off';
      input.spellcheck = false;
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
