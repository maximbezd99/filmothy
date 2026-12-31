// Requests to the server (src/server/http), and the addresses of what's on the board that's shown.

import { state } from './state.js';

// An error the server answered with carries its `status`; one without never got an answer.
export async function request(method, path, body, { signal } = {}) {
  const opts = { method, headers: {}, signal };
  if (body instanceof Blob) {
    opts.body = body;
    opts.headers['Content-Type'] = body.type || 'application/octet-stream';
  } else if (body !== undefined) {
    opts.body = JSON.stringify(body);
    opts.headers['Content-Type'] = 'application/json';
  }
  const res = await fetch(path, opts);
  const data = await res.json().catch((err) => { if (res.ok) throw err; return {}; });
  if (!res.ok) throw Object.assign(new Error(data.error || `Something went wrong (${res.status})`), { status: res.status });
  return data;
}
export const api = request;

// 502–504 is a proxy whose server is away for a moment.
export const unreached = (err) => !err.status || err.status === 502 || err.status === 503 || err.status === 504;

// `request`, sent again while it doesn't get through (about 40 s in all). Only for what's safe to
// make twice. `onRetry(n, err)`: before the n-th time again.
export async function retried(method, path, body, { tries = 12, timeout = 20e3, onRetry } = {}) {
  for (let n = 0; ; n++) {
    try {
      return await request(method, path, body, { signal: AbortSignal.timeout?.(timeout) });
    } catch (err) {
      if (!unreached(err) || n + 1 >= tries) throw err;
      onRetry?.(n + 1, err);
      await sleep(Math.min(5000, 300 * 2 ** n) * (0.8 + Math.random() * 0.4));
    }
  }
}

// What the server says to a request for `url`, or 0 when it can't be reached. Asks for one byte only.
export async function reach(url) {
  try {
    const res = await fetch(url, { headers: { Range: 'bytes=0-0' }, cache: 'no-store', signal: AbortSignal.timeout?.(8000) });
    return res.status;
  } catch { return 0; }
}

export const dataBlob = async (url) => (await fetch(url)).blob();

export const boardUrl = (id) => '/api/boards/' + encodeURIComponent(id);
// `path`: '/items'
export const onBoard = (path) => boardUrl(state.boardId) + path;
export const itemUrl = (id) => onBoard('/items/' + encodeURIComponent(id));

const PART = 8e6;   // bytes: a proxy on the way may refuse more at once (Cloudflare: over 100 MB)
const PART_TAKES = 5 * 60e3;   // at most, on a slow line

// Sends a file in parts, whatever its size. -> the new item. `onPart(share)`: so much of it is there.
export async function sendFile(boardId, file, place, onPart) {
  const url = boardUrl(boardId) + '/images?';
  const upload = [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, '0')).join('');
  for (let from = 0; ; from += PART) {
    const part = file.slice(from, from + PART, file.type);
    const q = new URLSearchParams({ ...place, upload, from, size: file.size });
    const answer = await retried('POST', url + q, part, { timeout: PART_TAKES });
    if (from + PART >= file.size) return answer;
    onPart?.((from + PART) / file.size);
  }
}

export const fileOf = (boardId, file) => `/files/${boardId}/${file.split('/').map(encodeURIComponent).join('/')}`;
export const fileUrl = (file) => fileOf(state.boardId, file);
export const filesUrl = (rel, w) => fileUrl(rel) + (w ? '?w=' + w : '');

// `url` at a given width; it may carry the file's version already.
export const atWidth = (url, w) => url + (url.includes('?') ? '&' : '?') + 'w=' + w;

export const imageUrl = (it, w) => {
  const base = it.url || fileUrl(it.file);
  return w ? atWidth(base, w) : base;
};

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
