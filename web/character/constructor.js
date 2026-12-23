// A character's window: its features, chosen from the catalogue. The categories are on the left, the
// items of one (or what a search finds in all) on the right. Every choice is saved as it's made.

import { state } from '../core/state.js';
import { el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { Items, dot } from './catalogue.js';
import { change, packOf, thumbUrl } from './edit.js';
import { goButton } from './go-button.js';
import { copyPrompt, styleSwitch } from './parts.js';

// `at`: the category shown first.
export async function openConstructor(id, at) {
  let pack = null, made = null;
  try { pack = await packOf(state.all.get(id).character.pack); } catch { return toast('Couldn’t load the catalogue.'); }
  modal((box, close) => { made = new Constructor(id, pack, box, close, at || pack.categories[0].id); }, 'chr-modal', () => made.saveNote());
}

class Constructor {
  constructor(id, pack, box, close, at) {
    this.id = id;
    this.pack = pack;
    this.at = at;            // the id of the category shown
    this.saved = '';         // the note, as the server has it
    this.close = () => { this.saveNote(); close(); };
    this.groups = pack.groups.map((g) => ({ ...g, categories: pack.categories.filter((c) => c.group === g.id) }))
      .filter((g) => g.categories.length);
    const count = pack.categories.reduce((n, c) => n + c.items.length, 0);
    this.find = el('input', 'chr-find', {
      type: 'search', placeholder: `Search ${count} features`, spellcheck: false, autocomplete: 'off', oninput: () => this.showItems(),
    });
    this.head = el('div', 'chr-m-head');
    this.nav = el('nav', 'chr-nav', { ariaLabel: 'Categories' });
    this.items = new Items(pack, (traits, label) => this.change({ traits }, label));
    const body = el('div', 'chr-body');
    body.append(this.nav, this.items.root);
    box.append(this.head, body, this.foot());
    this.render();
    this.showItems();
    this.nav.querySelector('.on')?.scrollIntoView({ block: 'center', inline: 'center' });
  }

  get it() { return state.all.get(this.id); }

  foot() {
    this.note = el('textarea', 'chr-notes', {
      rows: 2, maxLength: 1000, placeholder: 'Anything to add? E.g. a scar over the left eyebrow, wet hair',
      ariaLabel: 'Add to the prompt', onchange: () => this.saveNote(),
    });
    this.note.onkeydown = (e) => {
      if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); this.note.blur(); }
    };
    const foot = el('div', 'chr-m-foot'), all = el('div', 'chr-all');
    all.append(
      this.forAll('shuffle', 'Randomize', 'Choose everything at random', { random: true }),
      this.forAll('', 'Clear', 'Take everything off', { clear: true }),
    );
    foot.append(all, this.note, el('button', 'chr-pill chr-copy', {
      type: 'button', title: 'Copy the prompt', innerHTML: icon('copy', 18), onclick: () => { this.saveNote(); copyPrompt(this.id); },
    }), goButton(this.id, () => true, this.close));
    return foot;
  }

  // What's added in words stays, whatever this does to the features.
  forAll(ic, label, title, body) {
    return el('button', 'chr-pill', {
      type: 'button', title, ariaLabel: label, innerHTML: `${ic && icon(ic, 16)}<span>${label}</span>`,
      onclick: async () => { await this.change(body, `${label} character`); this.showItems(); },
    });
  }

  async change(body, label) {
    if (!this.it) { this.close(); return toast('The character was removed.'); }
    if (await change(this.id, body, label)) this.render();
  }

  saveNote() {
    const note = this.note.value.trim();
    if (note === this.saved || !this.it) return;
    this.saved = note;
    this.change({ note }, 'Add to the prompt');
  }

  render() {
    const c = this.it.character;
    this.head.replaceChildren(
      el('b', 'chr-title', this.it.caption || 'Character'),
      styleSwitch(this.id, c.style, () => this.render()),
      this.find,
      el('button', 'icon-btn', { type: 'button', title: 'Done (Esc)', innerHTML: icon('x', 18), onclick: this.close }),
    );
    this.renderNav(c);
    if (document.activeElement !== this.note) this.note.value = this.saved = c.note || '';
    this.items.mark(c.traits);
  }

  renderNav({ traits }) {
    const { scrollTop, scrollLeft } = this.nav;
    this.nav.replaceChildren(...this.groups.flatMap((g) => [
      el('div', 'chr-group', g.label), ...g.categories.map((c) => this.navRow(c, traits[c.id])),
    ]));
    Object.assign(this.nav, { scrollTop, scrollLeft });
  }

  navRow(category, trait) {
    const item = trait && category.byId.get(trait.item), on = category.id === this.at && !this.find.value;
    const b = el('button', 'chr-cat' + (on ? ' on' : ''), { type: 'button', onclick: () => this.go(category.id) });
    const pic = el('span', 'chr-cat-pic'), words = el('span', 'chr-cat-words');
    if (item) pic.append(el('img', '', { src: thumbUrl(this.pack, item.id), alt: '', loading: 'lazy' }));
    words.append(el('span', '', category.label), el('small', '', item?.label || 'None'));
    b.append(pic, words);
    if (trait?.color && trait.color !== 'auto') b.append(dot(this.pack, trait.color));
    return b;
  }

  go(category) {
    this.at = category;
    this.find.value = '';
    this.renderNav(this.it.character);
    this.showItems();
  }

  showItems() {
    const words = this.find.value.toLowerCase().split(/\s+/).filter(Boolean);
    this.nav.querySelector('.on')?.classList.toggle('on', !words.length);
    if (words.length) this.items.showFound(words); else this.items.showCategory(this.pack.byId.get(this.at));
    if (this.it) this.items.mark(this.it.character.traits);
  }
}
