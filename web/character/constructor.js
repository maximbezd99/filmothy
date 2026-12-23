// A character's window: its style and format, and its features, chosen from the catalogue. What there is
// to choose is on the left, the choices (or what a search finds) on the right. Every choice is saved as
// it's made.

import { state } from '../core/state.js';
import { el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import { modal } from '../ui/modal.js';
import { Items, dot } from './catalogue.js';
import { diagram } from './diagram.js';
import { change, formatOf, packOf, thumbUrl } from './edit.js';
import { goButton, setShape } from './go-button.js';
import { copyPrompt } from './parts.js';
import { Sheet } from './sheet.js';
import { styleOf } from './styles.js';

// `at`: what's shown first: 'style', 'format' or a category's id.
export async function openConstructor(id, at = 'style') {
  let pack = null, made = null;
  try { pack = await packOf(state.all.get(id).character.pack); } catch { return toast('Couldn’t load the catalogue.'); }
  modal((box, close) => { made = new Constructor(id, pack, box, close, at); }, 'chr-modal', () => made.saveNote());
}

class Constructor {
  constructor(id, pack, box, close, at) {
    this.id = id;
    this.pack = pack;
    this.at = at;            // what's shown: 'style', 'format' or a category's id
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
    const body = el('div', 'chr-body'), main = el('div', 'chr-main');
    this.items = new Items(main, pack, (traits, label) => this.change({ traits }, label));
    this.sheet = new Sheet(main, pack, { choose: (change, label) => this.change(change, label), changed: () => this.render() });
    body.append(this.nav, main);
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
    this.go = goButton(this.id, formatOf(this.pack, this.it.character)?.aspect_ratio, () => true, this.close);
    all.append(
      this.forAll('shuffle', 'Randomize', 'Choose everything at random', { random: true }),
      this.forAll('', 'Clear', 'Take everything off', { clear: true }),
    );
    foot.append(all, this.note, el('button', 'chr-pill chr-copy', {
      type: 'button', title: 'Copy the prompt', innerHTML: icon('copy', 18), onclick: () => { this.saveNote(); copyPrompt(this.id); },
    }), this.go);
    return foot;
  }

  // The style, the format and what's added in words stay, whatever this does to the features.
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
      this.find,
      el('button', 'icon-btn', { type: 'button', title: 'Done (Esc)', innerHTML: icon('x', 18), onclick: this.close }),
    );
    this.renderNav(c);
    if (document.activeElement !== this.note) this.note.value = this.saved = c.note || '';
    setShape(this.go, formatOf(this.pack, c)?.aspect_ratio);
    this.items.mark(c.traits);
    this.sheet.mark(c);
  }

  renderNav(c) {
    const { scrollTop, scrollLeft } = this.nav, { pack } = this, format = formatOf(pack, c);
    this.nav.replaceChildren(
      el('div', 'chr-group', 'Character sheet'),
      this.navRow('style', 'Style', styleOf(pack, c.style)?.name, icon('palette', 20)),
      this.navRow('format', 'Format', format?.label, format && diagram(format)),
      ...this.groups.flatMap((g) => [el('div', 'chr-group', g.label), ...g.categories.map((of) => this.categoryRow(of, c.traits[of.id]))]),
    );
    Object.assign(this.nav, { scrollTop, scrollLeft });
  }

  categoryRow(category, trait) {
    const item = trait && category.byId.get(trait.item), b = this.navRow(category.id, category.label, item?.label, '');
    if (item) b.firstChild.append(el('img', '', { src: thumbUrl(this.pack, item.id), alt: '', loading: 'lazy' }));
    if (trait?.color && trait.color !== 'auto') b.append(dot(this.pack, trait.color));
    return b;
  }

  // `chosen`: in words. `pic`: SVG.
  navRow(at, label, chosen, pic) {
    const on = at === this.at && !this.find.value, words = el('span', 'chr-cat-words');
    const b = el('button', 'chr-cat' + (on ? ' on' : ''), { type: 'button', onclick: () => this.goTo(at) });
    words.append(el('span', '', label), el('small', '', chosen || 'None'));
    b.append(el('span', 'chr-cat-pic', { innerHTML: chosen ? pic : '' }), words);
    return b;
  }

  goTo(at) {
    this.at = at;
    this.find.value = '';
    this.renderNav(this.it.character);
    this.showItems();
  }

  showItems() {
    const words = this.find.value.toLowerCase().split(/\s+/).filter(Boolean);
    this.nav.querySelector('.on')?.classList.toggle('on', !words.length);
    if (words.length) this.items.showFound(words);
    else if (this.at === 'style') this.sheet.showStyles();
    else if (this.at === 'format') this.sheet.showFormats();
    else this.items.showCategory(this.pack.byId.get(this.at));
    if (this.it) this.items.mark(this.it.character.traits);
  }
}
