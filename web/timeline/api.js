const base = (id) => '/api/timelines/' + encodeURIComponent(id);

export const timelineUrl = base;
export const editUrl = (id) => base(id) + '/edit';
export const renderUrl = (id) => base(id) + '/render';
export const renderStatusUrl = (job) => '/api/renders/' + encodeURIComponent(job);

// `ask`: { part, t, client, width?, quality? }
export const liveUrl = (id, ask) => `${base(id)}/live?${new URLSearchParams(ask)}`;

export const frameUrl = (id, t, width, key) => `${base(id)}/frame?t=${t.toFixed(4)}&width=${width}&v=${key}`;
