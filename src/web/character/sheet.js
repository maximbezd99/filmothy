// How a character's sheet is made: its style (the pack's, or the user's own, described in words) and
// its format.

import { button, el, toast } from '../ui/dom.js';
import { icon } from '../ui/icons.js';
import * as popover from '../ui/popover.js';
import { diagram } from './diagram.js';
import { addStyle, changeStyle, removeStyle, stylesFor } from './styles.js';

const EMPTY = { name: '', description: '' };
let draft = { ...EMPTY };   // of a new style, not added yet: it's still there if the window was closed meanwhile

export class Sheet {
  // `root`: where it's shown. `choose(body, label)`: a change, as PATCH /api/boards/{board}/characters/{id} takes it.
  // `changed()`: a style of the user's own reads differently now.
  constructor(root, pack, { choose, changed }) {
    Object.assign(this, { root, pack, choose, changed });
    this.has = {};       // the character: { style, format }
    this.choices = [];   // { node, key: 'style' | 'format', id }
  }

  show(title, content) {
    this.root.replaceChildren(el('div', 'chr-m-title', title), content);
    this.root.scrollTop = 0;
  }

  showFormats() {
    const grid = el('div', 'chr-items chr-formats');
    this.choices = this.pack.formats.map((f) => {
      const node = el('button', 'chr-tile', {
        type: 'button', title: f.description, onclick: () => this.pick('format', f.id, `Format: ${f.label}`),
      });
      node.append(
        el('span', 'chr-tile-pic', { innerHTML: diagram(f) }), el('span', 'chr-tile-name', f.label), el('small', '', f.aspect_ratio),
      );
      return { node, key: 'format', id: f.id };
    });
    grid.append(...this.choices.map((c) => c.node));
    this.show('Format', grid);
    this.mark(this.has);
  }

  showStyles() {
    const list = el('div', 'chr-styles');
    this.choices = stylesFor(this.pack, this.has.style).map((s) => ({ node: this.card(s), key: 'style', id: s.id }));
    list.append(...this.choices.map((c) => c.node), el('button', 'chr-style new', {
      type: 'button', innerHTML: `${icon('plus', 18)}<span>New style</span>`, onclick: () => this.openForm(null),
    }));
    this.show('Style', list);
    this.mark(this.has);
  }

  card(style) {
    const box = el('div', 'chr-style'), words = el('button', 'chr-style-pick', {
      type: 'button', title: style.description, onclick: () => this.pick('style', style.id, `Style: ${style.name}`),
    });
    words.append(el('b', '', style.name), el('span', '', style.description));
    box.append(words);
    if (style.own) {
      box.append(el('button', 'icon-btn sm chr-style-edit', {
        type: 'button', title: 'Edit this style', innerHTML: icon('pencil', 16), onclick: () => this.openForm(style),
      }));
    }
    return box;
  }

  pick(key, id, label) {
    if (this.has[key] !== id) this.choose({ [key]: id }, label);
  }

  mark(character) {
    this.has = character;
    for (const { node, key, id } of this.choices) {
      const on = character[key] === id;
      node.classList.toggle('on', on);
      (node.querySelector('.chr-style-pick') || node).ariaPressed = String(on);
    }
  }

  // `style`: the one to change, or null for a new one.
  openForm(style) {
    const form = el('form', 'chr-form'), { name, description } = style || draft;
    const title = el('input', 'field', { value: name, maxLength: 40, placeholder: 'Name, e.g. Ink and wash', ariaLabel: 'Name', autocomplete: 'off' });
    const words = el('textarea', 'field', {
      value: description, maxLength: 1000, rows: 6, ariaLabel: 'Description',
      placeholder: 'Describe it in words. E.g. loose ink lines on rough paper, muted watercolour, deep shadows, visible brush strokes',
    });
    const save = button(style ? 'Save' : 'Add style', 'dark', null, 'submit'), foot = el('div', 'chr-form-foot');
    const typed = () => ({ name: title.value.trim(), description: words.value.trim() });
    const check = () => { save.disabled = !typed().name || !typed().description; };
    const leave = () => { if (!style) draft = { ...EMPTY }; this.showStyles(); };
    form.oninput = () => { check(); if (!style) draft = { name: title.value, description: words.value }; };
    form.onsubmit = (e) => { e.preventDefault(); if (!save.disabled) this.save(style, typed(), save); };
    words.onkeydown = (e) => {
      if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); form.requestSubmit(); }
    };
    if (style) foot.append(button('Delete', 'ghost danger', () => this.remove(style)));
    foot.append(el('span', 'grow'), button('Cancel', 'ghost', leave), save);
    form.append(title, words, foot);
    this.choices = [];
    this.show(style ? 'Edit style' : 'New style', form);
    check();
    leaveWithEscape(form, leave);
    (name ? words : title).focus();
  }

  async save(style, { name, description }, button) {
    button.disabled = true;
    try {
      const saved = style ? await changeStyle(style.id, name, description) : await addStyle(name, description);
      if (style) this.changed();
      else { draft = { ...EMPTY }; await this.choose({ style: saved.id }, `Style: ${saved.name}`); }
      this.showStyles();
    } catch (err) {
      toast(`Couldn’t save the style: ${err.message}`);
      button.disabled = false;
    }
  }

  // This character gets the first style instead; others that have it keep it.
  async remove(style) {
    try {
      await removeStyle(style.id);
      if (this.has.style === style.id) await this.choose({ style: this.pack.styles[0].id }, `Style: ${this.pack.styles[0].label}`);
      this.showStyles();
      toast(`Deleted “${style.name}”. Other characters that have it keep it.`);
    } catch (err) { toast(`Couldn’t delete the style: ${err.message}`); }
  }
}

// Escape leaves the form, not the window. (On `window`: before the window's own listener.)
function leaveWithEscape(form, leave) {
  const onKey = (e) => {
    if (!form.isConnected) return window.removeEventListener('keydown', onKey, true);
    if (e.key === 'Escape' && !popover.current) { e.preventDefault(); leave(); }
  };
  window.addEventListener('keydown', onKey, true);
}
