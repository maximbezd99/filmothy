export const words = (it) => (it.kind === 'text' ? it.text : it.caption) || '';

export const isDisabled = (it) => it?.priority === 'disabled';

export const fileStem = (file) => (file || '').split('/').pop().replace(/\.[^.]+$/, '');
