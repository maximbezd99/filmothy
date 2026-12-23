import { request } from '../core/api.js';
import { gen } from '../core/state.js';
import { nameParts, splitName } from '../lib/models.js';

const ASPECTS = ['1:1', '4:3', '3:4', '16:9', '9:16'];
const VIDEO_ASPECTS = ['16:9', '9:16', '1:1', '4:3', '3:4', '21:9'];
const PREFERRED = ['google/gemini-3.1-flash-image', 'openai/gpt-image-2', 'bytedance-seed/seedream-5-0-lite'];

export const modelInfo = (id) => gen.models?.find((m) => m.id === id) || gen.videoModels?.find((m) => m.id === id);
export const modeModels = () => (gen.mode === 'video' ? gen.videoModels : gen.models);
export const isKnown = () => modeModels().some((m) => m.id === gen.model);

export async function loadModels(mode) {
  if (mode === 'image') gen.models = await request('GET', '/api/images/models');
  else gen.videoModels = (await request('GET', '/api/videos/models')).map((m) => ({ ...m, video: true, min_references: 0 }));
}

export const bestOf = (models) => PREFERRED.map((id) => models.find((m) => m.id === id)).find(Boolean) || models[0];

export function defaultModel() {
  const best = gen.mode === 'video' ? gen.videoModels[0] : bestOf(gen.models || []);   // the server puts its pick of videos first
  return best?.id || null;
}

export const modelLabel = (id) => {
  const m = modelInfo(id);
  return m ? nameParts(splitName(m)[0])[0] : (id || '').split('/').pop();
};

// A generation's: "Google: Nano Banana 2 (Gemini 3.1 Flash Image)" -> ["Nano Banana 2", "Google", full name]
export function modelOf(g) {
  const m = g.model_name ? { name: g.model_name, id: g.model } : modelInfo(g.model);
  if (!m) return [modelLabel(g.model), (g.model || '').split('/')[0], ''];
  const [full, by] = splitName(m);
  return [nameParts(full)[0], by, full];
}

// The shapes a model makes (all of ours, if it doesn't say).
export function aspectsFor(id) {
  const m = modelInfo(id), ours = gen.mode === 'video' ? VIDEO_ASPECTS : ASPECTS;
  return m ? ours.filter((a) => m.aspect_ratios.includes(a)) : ours;
}
