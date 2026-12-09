import { createInterface } from 'node:readline';
import { join } from 'node:path';
import { actionLabel, skinLabel, SUPPORTED_LANGS } from './i18n-ko.mjs';
import { getPaths, readJson, writeJsonAtomic } from './paths.mjs';
import { createCompanionEngine } from './state.mjs';

/** @type {Required<Omit<import('./types.d.ts').OverlayConfig, 'scale'>>} */
export const OVERLAY_DEFAULTS = { size: 220, anchor: 'bottom-right', marginX: 24, marginY: 24, layer: 'top', showCharacter: true, showBubble: true, showCtx: true, showQuota: true, ctxRingDisplay: 'always', quotaRingDisplay: 'always', alwaysShow: false, ctxPos: null, quotaPos: null, ctxReadout: 'percent', shadow: 'medium' };
const LABEL_KEYS = ['ringDisplay.always','ringDisplay.click','ringDisplay.hidden','skin','skinAuto','skinDefault','bubble','ctx','quota','layer','top','overlay','size','pet','poke','feed','auto','next','hide','quit','show','alwaysShow','widgets','character','actions','poses','poseGroup.work','poseGroup.reaction','poseGroup.vibe','toy','toyFeather','toyYarn','toyNone','quotaPool','refreshQuota','ctxReadout','percent','tokens','anchor','anchor.bottom-right','anchor.bottom-left','anchor.top-right','anchor.top-left','resetPositions','language','ctxCardTitle','quotaCardTitle','cacheHit','noData','shadow','shadow.off','shadow.soft','shadow.medium','shadow.strong'];
const ACTIONS = new Set(['toggle_renderer','toggle_visibility','pet','poke','feed','pin_next','pin_prev','open_pose_picker','auto','edit_name','cycle_language','cycle_scale','scale_up','scale_down','toggle_mouse','set_scale_auto','set_scale_1x','set_scale_2x','set_scale_3x','set_scale_4x','set_scale_5x','set_scale_6x','toggle_bubbles','cycle_quota_pool','refresh_quota','cycle_toy','play_toy','toggle_help','quit']);

/** @param {unknown} raw @param {import('./types.d.ts').OverlayConfig} [current] @returns {import('./types.d.ts').OverlayConfig} */
export function validateOverlayPatch(raw, current = {}) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return {};
  const obj = /** @type {Record<string, unknown>} */ (raw);
  /** @type {import('./types.d.ts').OverlayConfig} */
  const patch = {};
  if (typeof obj.size === 'number' && Number.isFinite(obj.size)) patch.size = Math.round(Math.max(120, Math.min(480, obj.size)));
  if (typeof obj.marginX === 'number' && Number.isFinite(obj.marginX)) patch.marginX = Math.round(Math.max(-600, Math.min(10000, obj.marginX)));
  if (typeof obj.marginY === 'number' && Number.isFinite(obj.marginY)) patch.marginY = Math.round(Math.max(-600, Math.min(10000, obj.marginY)));
  if (obj.anchor === 'bottom-right' || obj.anchor === 'bottom-left' || obj.anchor === 'top-right' || obj.anchor === 'top-left') patch.anchor = obj.anchor;
  if (obj.layer === 'top' || obj.layer === 'overlay') patch.layer = obj.layer;
  if (obj.shadow === 'off' || obj.shadow === 'soft' || obj.shadow === 'medium' || obj.shadow === 'strong') patch.shadow = obj.shadow;
  if (obj.ctxReadout === 'percent' || obj.ctxReadout === 'tokens') patch.ctxReadout = obj.ctxReadout;
  for (const key of /** @type {const} */ (['ctxPos', 'quotaPos'])) {
    const value = obj[key];
    if (value === null) patch[key] = null;
    else if (value && typeof value === 'object' && !Array.isArray(value)) {
      const pos = /** @type {Record<string, unknown>} */ (value);
      if (typeof pos.marginX === 'number' && Number.isFinite(pos.marginX) && typeof pos.marginY === 'number' && Number.isFinite(pos.marginY)) {
        patch[key] = { marginX: Math.round(Math.max(-600, Math.min(10000, pos.marginX))), marginY: Math.round(Math.max(-600, Math.min(10000, pos.marginY))) };
      }
    }
  }
  for (const key of /** @type {const} */ (['showCharacter','showBubble','alwaysShow'])) if (typeof obj[key] === 'boolean') patch[key] = obj[key];
  for (const [modeKey, showKey] of /** @type {const} */ ([['ctxRingDisplay','showCtx'], ['quotaRingDisplay','showQuota']])) {
    const value = obj[modeKey];
    if (value === 'always' || value === 'click' || value === 'hidden') {
      patch[modeKey] = value;
      patch[showKey] = value !== 'hidden';
    } else if (typeof obj[showKey] === 'boolean') {
      patch[showKey] = obj[showKey];
      patch[modeKey] = obj[showKey] ? (current[modeKey] === 'click' ? 'click' : 'always') : 'hidden';
    }
  }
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
  let overrides = validateOverlayPatch(overlayOverrides, saved);
  const config = () => ({...saved, ...overrides});
  const engine = await createCompanionEngine({...engineOptions, edgePeekMode: engineOptions.edgePeekMode ?? 'docked-only', paths: allPaths, enableQuotaPolling: engineOptions.enableQuotaPolling ?? true, alwaysShow: config().alwaysShow, language: overlayOverrides.language ?? engineOptions.language, playerName: overlayOverrides.playerName ?? engineOptions.playerName});
  /** @type {import('./types.d.ts').CompanionSnapshot | null} */
  let snap = null;
  let last = '';
  let stopped = false;
  let grabbing = false;
  /** @type {import('./types.d.ts').SupportedLang | null} */
  let metadataLanguage = null;
  /** @type {Record<string, string>} */
  let labels = {};
  /** @type {{id: string, label: string, group: string, oneShot: boolean}[]} */
  let actions = [];
  const logoPath = join(allPaths.pluginDir, 'assets', 'logo.png');
  /** @type {ReturnType<typeof setInterval> | null} */
  let timer = null;
  /** @type {import('node:readline').Interface | null} */
  let reader = null;
  function emit() {
    if (stopped) return;
    if (grabbing) engine.refreshGrabBubble();
    snap = engine.tick();
    const {activeSkinId, availableSkins, framePath, pose, poseLabel, poseLayout, isAgentWorking, antigravityRunning, visibilityOverride, characterVisible, backgroundTasksActive, activeWorkCategory, bubble, context, quota, toy, modelName, tool} = snap;
    const {language, playerName, petCount, autoMode, pinned, showBubble, skin} = snap.config;
    if (language !== metadataLanguage) {
      metadataLanguage = language;
      const translate = snap.t;
      labels = Object.fromEntries(LABEL_KEYS.map(key => [key, translate(`overlay.${key}`)]));
      actions = engine.actions.map(action => ({id:action.id, label:actionLabel(language, action), group:action.group ?? 'vibe', oneShot:action.oneShot === true}));
    }
    const line = JSON.stringify({type:'snapshot', activeSkinId, availableSkins: availableSkins.map(entry => ({...entry, label: skinLabel(language, entry)})), framePath, pose, poseLabel, poseLayout, isAgentWorking, antigravityRunning, visibilityOverride, characterVisible, backgroundTasksActive, activeWorkCategory, bubble, context, quota, toy, modelName, tool, config:{language, playerName, petCount, autoMode, pinned, showBubble, skin}, overlayConfig:config(), labels, actions, logoPath});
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
    grabbing = false;
    if (timer) clearInterval(timer);
    reader?.close();
    engine.flushPersist?.(); engine.dispose?.();
  }
  /** @param {unknown} raw */
  function handleCommand(raw) {
    if (!raw || typeof raw !== 'object') return;
    const cmd = /** @type {Record<string, any>} */ (raw);
    if (cmd.type === 'action' && typeof cmd.name === 'string' && ACTIONS.has(cmd.name)) { engine.handleAction(/** @type {import('./types.d.ts').TuiActionName} */ (cmd.name)); emit(); }
    else if (cmd.type === 'grab_start') { engine.beginGrab(); grabbing = true; emit(); }
    else if (cmd.type === 'grab_end') { grabbing = false; engine.endGrab(); emit(); }
    else if (cmd.type === 'set_visibility' && ['toggle','show','hide'].includes(cmd.mode)) setVisibility(cmd.mode);
    else if (cmd.type === 'select_pose' && (cmd.poseId == null || typeof cmd.poseId === 'string')) { engine.selectPose(cmd.poseId ?? null); emit(); }
    else if (cmd.type === 'set_skin' && typeof cmd.skinId === 'string') { engine.setSkin(cmd.skinId); emit(); }
    else if (cmd.type === 'set_language' && SUPPORTED_LANGS.includes(cmd.language)) { engine.setLanguage(cmd.language); emit(); }
    else if (cmd.type === 'set_quota_pool' && (cmd.poolId == null || typeof cmd.poolId === 'string')) { engine.setQuotaSelection(cmd.poolId ?? null); emit(); }
    else if (cmd.type === 'cycle_quota_pool') { engine.cycleQuotaPool(cmd.delta === -1 ? -1 : 1); emit(); }
    else if (cmd.type === 'set_toy' && (cmd.kind == null || cmd.kind === 'feather' || cmd.kind === 'yarn')) { engine.setToy(cmd.kind ?? null); emit(); }
    else if (cmd.type === 'set_edge_docked' && typeof cmd.docked === 'boolean') { engine.setEdgeDocked(cmd.docked); emit(); }
    else if (cmd.type === 'pop_bubble') { engine.popBubble(); emit(); }
    else if (cmd.type === 'reset_positions') {
      saved = {...saved, marginX:OVERLAY_DEFAULTS.marginX, marginY:OVERLAY_DEFAULTS.marginY, ctxPos:null, quotaPos:null};
      for (const key of /** @type {const} */ (['marginX','marginY','ctxPos','quotaPos'])) delete overrides[key];
      writeJsonAtomic(allPaths.overlayConfigPath, saved);
      emit();
    }
    else if (cmd.type === 'set_config' || (cmd.type === 'set_always_show' && typeof cmd.enabled === 'boolean')) {
      const patch = validateOverlayPatch(cmd.type === 'set_config' ? cmd.patch : {alwaysShow:cmd.enabled}, config());
      saved = {...saved, ...patch};
      for (const key of Object.keys(patch)) delete overrides[/** @type {keyof typeof overrides} */ (key)];
      writeJsonAtomic(allPaths.overlayConfigPath, saved);
      if (typeof patch.alwaysShow === 'boolean') engine.setAlwaysShow(patch.alwaysShow);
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
