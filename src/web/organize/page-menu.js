import { showPage } from '../board/pages.js';
import { hooks } from '../core/hooks.js';
import { state } from '../core/state.js';
import { plural } from '../lib/format.js';
import { $, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import * as popover from '../ui/popover.js';
import { addPage, boardPages, deletePage, pageCount, pageName, renamePage } from './pages.js';

const pageBtn = el('button', 'page-btn', { type: 'button', title: 'Pages', onclick: () => openMenu() });

function renderButton() {
  pageBtn.querySelector('.page-label').textContent = pageName(state.currentPage);
  pageBtn.classList.toggle('single', boardPages().length < 2);
}

function openMenu() {
  popover.open(pageBtn, { cls: 'lb-pop pg-menu', align: 'left', shift: -8, gap: 10 }, (root, panel) => new PageMenu(root, panel));
}

const act = (cls, title, name, onclick) => el('button', cls, { type: 'button', title, innerHTML: icon(name, 15), onclick });

class PageMenu {
  constructor(root, panel) {
    Object.assign(this, { root, panel, renaming: null, confirming: null, adding: false });   // the first two: page ids
    panel.refresh = () => this.render();
    this.render();
    this.centerCurrent();
  }

  refresh() { if (popover.current === this.panel) this.render(); }
  set(change) { Object.assign(this, { renaming: null, confirming: null, adding: false }, change); this.render(); }

  centerCurrent() {
    const list = this.root.querySelector('.pg-list'), row = list.querySelector('.on');
    if (row) list.scrollTop = row.offsetTop - list.offsetTop - (list.clientHeight - row.offsetHeight) / 2;
  }

  render() {
    const scrolled = this.root.querySelector('.pg-list')?.scrollTop ?? 0;
    const list = el('div', 'pg-list');
    list.append(...boardPages().map((p) => this.row(p)));
    this.root.replaceChildren(list, this.foot());
    list.scrollTop = scrolled;
    const input = this.root.querySelector('.pg-input');
    input?.focus();
    if (this.renaming) input?.select();
    popover.place();
  }

  row(p) {
    const row = el('div', 'pg-row' + (p.id === state.currentPage ? ' on' : ''));
    if (this.renaming === p.id) row.append(this.nameField(p));
    else if (this.confirming === p.id) {
      const n = pageCount(p.id);
      row.classList.add('confirm');
      row.append(
        el('span', 'pg-confirm', n ? `Delete “${p.name}” and its ${plural(n, 'item')}?` : `Delete “${p.name}”?`),
        el('button', 'pg-no', { textContent: 'Cancel', type: 'button', onclick: () => this.set() }),
        el('button', 'pg-yes', { textContent: 'Delete', type: 'button', onclick: () => this.remove(p) }),
      );
    } else {
      row.append(this.pick(p), act('pg-act', 'Rename', 'pencil', () => this.set({ renaming: p.id })));
      if (boardPages().length > 1) row.append(act('pg-act del', 'Delete page', 'trash', () => this.set({ confirming: p.id })));
    }
    return row;
  }

  pick(p) {
    const b = el('button', 'pg-pick', {
      type: 'button',
      onclick: () => { popover.close(); showPage(p.id); },
      ondblclick: () => { if (!state.locked) this.set({ renaming: p.id }); },
    });
    const check = el('span', 'lb-check', { innerHTML: p.id === state.currentPage ? icon('check', 16) : '' });
    b.append(check, el('span', 'pg-name', p.name), el('span', 'pg-count', String(pageCount(p.id))));
    return b;
  }

  foot() {
    const foot = el('div', 'pg-foot');
    foot.append(this.adding ? this.newField() : el('button', 'pg-add', {
      type: 'button', innerHTML: icon('plus', 16) + '<span>New page</span>', onclick: () => this.set({ adding: true }),
    }));
    return foot;
  }

  // Enter and leaving the field end it with `done(name)`, Escape with `done('')`.
  field(props, done) {
    let ended = false;
    const end = (name) => { if (!ended) { ended = true; done(name.trim()); } };
    return el('input', 'pg-input', {
      ...props, maxLength: 60, spellcheck: false,
      onblur: (e) => end(e.target.value),
      onkeydown: (e) => {
        if (e.key !== 'Enter' && e.key !== 'Escape') return;
        e.preventDefault();
        if (e.key === 'Escape') e.stopPropagation();
        end(e.key === 'Enter' ? e.target.value : '');
      },
    });
  }

  nameField(p) {
    return this.field({ value: p.name }, async (name) => {
      this.renaming = null;
      if (name && name !== p.name) {
        try { await renamePage(p.id, name); renderButton(); } catch (err) { toast(err.message); }
      }
      this.refresh();
    });
  }

  newField() {
    return this.field({ placeholder: 'Page name' }, async (name) => {
      this.adding = false;
      if (!name) return this.refresh();
      try {
        await addPage(name);
        popover.close();
      } catch (err) { toast(err.message); this.refresh(); }
    });
  }

  async remove(p) {
    try {
      await deletePage(p.id);
      this.confirming = null;
      renderButton();
      this.refresh();
    } catch (err) { toast(err.message); }
  }
}

export function install() {
  pageBtn.append(el('span', 'page-sep'), el('span', 'page-label'));
  $('.float.topbar').append(pageBtn);
  hooks.boardShown.push(() => { renderButton(); popover.refresh(); });
  hooks.pageShown.push(() => { renderButton(); popover.close(); });
}
