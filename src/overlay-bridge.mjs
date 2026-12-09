import { createInterface } from 'node:readline';
import { getPaths, readJson, writeJsonAtomic } from './paths.mjs';
import { createCompanionEngine } from './state.mjs';

/** @type {Required<Omit<import('./types.d.ts').OverlayConfig, 'scale'>>} */
export const OVERLAY_DEFAULTS = { size: 220, anchor: 'bottom-right', marginX: 24, marginY: 24, layer: 'top', showCharacter: true, showBubble: true, showCtx: true, showQuota: true, alwaysShow: false };
const ACTIONS = new Set(['toggle_renderer','toggle_visibility','pet','poke','feed','pin_next','pin_prev','open_pose_picker','auto','edit_name','cycle_language','cycle_scale','scale_up','scale_down','toggle_mouse','set_scale_auto','set_scale_1x','set_scale_2x','set_scale_3x','set_scale_4x','set_scale_5x','set_scale_6x','toggle_bubbles','cycle_quota_pool','refresh_quota','cycle_toy','play_toy','toggle_help','quit']);

/** @param {unknown} raw @returns {import('./types.d.ts').OverlayConfig} */
export function validateOverlayPatch(raw) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {};
  const obj = /** @type {Record<string, unknown>} */ (raw);
  /** @type {import('./types.d.ts').OverlayConfig} */
  const patch = {};
  if (typeof obj.size === 'number' && Number.isFinite(obj.size)) patch.size = Math.round(Math.max(120, Math.min(480, obj.size)));
  if (typeof obj.marginX === 'number' && Number.isFinite(obj.marginX)) patch.marginX = Math.round(Math.max(0, obj.marginX));
  if (typeof obj.marginY === 'number' && Number.isFinite(obj.marginY)) patch.marginY = Math.round(Math.max(0, obj.marginY));
  if (obj.anchor === 'bottom-right' || obj.anchor === 'bottom-left' || obj.anchor === 'top-right' || obj.anchor === 'top-left') patch.anchor = obj.anchor;
  if (obj.layer === 'top' || obj.layer === 'overlay') patch.layer = obj.layer;
  for (const key of /** @type {const} */ (['showCharacter','showBubble','showCtx','showQuota','alwaysShow'])) if (typeof obj[key] === 'boolean') patch[key] = obj[key];
  return patch;
}

/**
 * @param {{input: import('node:stream').Readable, output: import('node:stream').Writable, paths?: Partial<import('./types.d.ts').CompanionPaths>, engineOptions?: import('./types.d.ts').CompanionEngineOptions, overlayOverrides?: import('./types.d.ts').OverlayConfig & {language?: string, playerName?: string}, onQuit?: () => void}} options
 */
export async function createOverlayBridge({input, output, paths = {}, engineOptions = {}, overlayOverrides = {}, onQuit = () => {}}) {
  const allPaths = {...getPaths(), ...paths};
  const rawSaved = readJson(allPaths.overlayConfigPath);
  const preserved = rawSaved && typeof rawSaved === 'object' && !Array.isArray(rawSaved) ? rawSaved : {};
  let saved = {...preserved, ...OVERLAY_DEFAULTS, ...validateOverlayPatch(rawSaved)};
  let overrides = validateOverlayPatch(overlayOverrides);
  const config = () => ({...saved, ...overrides});
  const engine = await createCompanionEngine({...engineOptions, paths: allPaths, enableQuotaPolling: engineOptions.enableQuotaPolling ?? true, alwaysShow: config().alwaysShow, language: overlayOverrides.language ?? engineOptions.language, playerName: overlayOverrides.playerName ?? engineOptions.playerName});
  /** @type {import('./types.d.ts').CompanionSnapshot | null} */
  let snap = null;
  let last = '';
  let stopped = false;
  /** @type {ReturnType<typeof setInterval> | null} */
  let timer = null;
  /** @type {import('node:readline').Interface | null} */
  let reader = null;
  function emit() {
    if (stopped) return;
    snap = engine.tick();
    const {framePath, pose, poseLabel, poseLayout, isAgentWorking, antigravityRunning, visibilityOverride, characterVisible, backgroundTasksActive, activeWorkCategory, bubble, context, quota, toy, modelName, tool} = snap;
    const {language, playerName, petCount, autoMode, pinned, showBubble} = snap.config;
    const labels = Object.fromEntries(['bubble','ctx','quota','layer','top','overlay','size','pet','poke','feed','auto','next','hide','quit'].map(key => [key, snap?.t(`overlay.${key}`)]));
    const line = JSON.stringify({type:'snapshot', framePath, pose, poseLabel, poseLayout, isAgentWorking, antigravityRunning, visibilityOverride, characterVisible, backgroundTasksActive, activeWorkCategory, bubble, context, quota, toy, modelName, tool, config:{language, playerName, petCount, autoMode, pinned, showBubble}, overlayConfig:config(), labels});
    if (line !== last) { output.write(line + '\n'); last = line; }
  }
  /** @param {'toggle'|'show'|'hide'} mode */
  function setVisibility(mode) {
    snap = engine.tick();
    if (mode === 'toggle' || (mode === 'show' && !snap.characterVisible) || (mode === 'hide' && snap.characterVisible)) engine.handleAction('toggle_visibility');
    emit();
  }
  function stop() {
    if (stopped) return;
    stopped = true;
    if (timer) clearInterval(timer);
    reader?.close();
    engine.flushPersist?.(); engine.dispose?.();
  }
  /** @param {unknown} raw */
  function handleCommand(raw) {
    if (!raw || typeof raw !== 'object') return;
    const cmd = /** @type {Record<string, any>} */ (raw);
    if (cmd.type === 'action' && typeof cmd.name === 'string' && ACTIONS.has(cmd.name)) { engine.handleAction(/** @type {import('./types.d.ts').TuiActionName} */ (cmd.name)); emit(); }
    else if (cmd.type === 'set_visibility' && ['toggle','show','hide'].includes(cmd.mode)) setVisibility(cmd.mode);
    else if (cmd.type === 'set_config') {
      const patch = validateOverlayPatch(cmd.patch);
      saved = {...saved, ...patch};
      for (const key of Object.keys(patch)) delete overrides[/** @type {keyof typeof overrides} */ (key)];
      writeJsonAtomic(allPaths.overlayConfigPath, saved);
      emit();
    } else if (cmd.type === 'quit') { stop(); onQuit(); }
    else if (cmd.type === 'ping') emit();
  }
  function start() {
    if (stopped || reader) return;
    reader = createInterface({input, crlfDelay:Infinity});
    reader.on('line', line => { try { handleCommand(JSON.parse(line)); } catch {} });
    reader.on('close', () => { if (!stopped) { stop(); onQuit(); } });
    emit(); timer = setInterval(emit, 42);
  }
  return {start, stop, handleCommand, setVisibility, getOverlayConfig: config};
}
