// The items to choose from: one category's, with the colours of the chosen one, or what a search found.

import { el } from '../ui/dom.js';
import { thumbUrl } from './edit.js';

const FOUND = 120;   // search results shown

export function dot(pack, color) {
  const d = el('i', 'chr-dot' + (color === 'auto' ? ' auto' : ''));
  if (color !== 'auto') d.style.background = pack.hex.get(color);
  return d;
}

// `choose(traits, label)`: change these, as PATCH /api/characters/{id} takes them.
export class Items {
  constructor(pack, choose) {
    this.pack = pack;
    this.choose = choose;
    this.root = el('div', 'chr-main');
    this.category = null;    // the one shown; null: search results
    this.traits = {};        // what's chosen
    this.tiles = [];         // { node, category, item }; no item: None
    this.colors = el('div', 'chr-extra');
    this.collections = new Map(pack.collections.map((c) => [c.id, c.label]));
  }

  show(title, category, tiles) {
    const grid = el('div', 'chr-items');
    this.category = category;
    this.tiles = tiles;
    grid.append(...tiles.map((t) => t.node));
    this.root.replaceChildren(el('div', 'chr-m-title', title), this.colors, grid);
    this.root.scrollTop = 0;
  }

  showCategory(category) {
    const about = (item) => this.collections.get(item.collection);
    this.show(category.label, category, [this.none(category), ...category.items.map((item) => this.tile(category, item, about(item)))]);
  }

  showFound(words) {
    const fits = (category, item) => {
      const text = [category.label, item.label, item.prompt, this.collections.get(item.collection)].join(' ').toLowerCase();
      return words.every((w) => text.includes(w));
    };
    const found = this.pack.categories.flatMap((c) => c.items.filter((item) => fits(c, item)).map((item) => [c, item]));
    const title = !found.length ? 'Nothing found.' : found.length > FOUND ? `The first ${FOUND} of ${found.length}` : `${found.length} found`;
    this.show(title, null, found.slice(0, FOUND).map(([c, item]) => this.tile(c, item, c.label)));
  }

  none(category) {
    const node = el('button', 'chr-tile none', {
      type: 'button', onclick: () => this.choose({ [category.id]: null }, `${category.label}: none`),
    });
    node.append(el('span', 'chr-tile-pic'), el('span', 'chr-tile-name', 'None'));
    return { node, category, item: null };
  }

  tile(category, item, about) {
    const node = el('button', 'chr-tile', {
      type: 'button', title: item.prompt.replace(' Use the color field for the recolorable part.', ''),
      onclick: () => this.toggle(category, item),
    });
    const pic = el('span', 'chr-tile-pic');
    pic.append(el('img', '', { src: thumbUrl(this.pack, item.id), alt: '', loading: 'lazy' }));
    node.append(pic, el('span', 'chr-tile-name', item.label), el('small', '', about || ''));
    return { node, category, item };
  }

  toggle(category, item) {
    const off = this.traits[category.id]?.item === item.id;
    this.choose({ [category.id]: off ? null : item.id }, off ? `Remove ${item.label}` : `Choose ${item.label}`);
  }

  // Only marks what's chosen: the items keep their place while one chooses.
  mark(traits) {
    this.traits = traits;
    for (const { node, category, item } of this.tiles) {
      const on = (traits[category.id]?.item || null) === (item?.id || null);
      node.classList.toggle('on', on);
      node.ariaPressed = String(on);
    }
    const trait = this.category && traits[this.category.id], item = trait && this.category.byId.get(trait.item);
    this.colors.replaceChildren(...(item?.color ? [this.colorRow(item, trait.color)] : []));
  }

  colorRow(item, chosen) {
    const row = el('div', 'chr-colors', { role: 'group', ariaLabel: 'Colour' }), { id } = this.category;
    row.append(...['auto', ...this.pack.hex.keys()].map((color) => {
      const on = color === chosen, pictured = color === item.color.default ? ' (as pictured)' : '';
      const b = el('button', on ? 'on' : '', {
        type: 'button', title: color === 'auto' ? 'Auto: the model chooses' : color + pictured, ariaPressed: String(on),
        onclick: () => this.choose({ [id]: { color } }, 'Colour'),
      });
      b.append(dot(this.pack, color));
      return b;
    }));
    return row;
  }
}
