import { statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { loadActions, resolveActionFrames } from './frames.mjs';
import {
  actionLabel,
  DEFAULT_LANG,
  formatCountdown,
  mergeQuotesWithKo,
  normalizeLanguage,
  SUPPORTED_LANGS,
  t,
  wrapPetPokes
} from './i18n-ko.mjs';
import { getPaths, readJson, writeJsonAtomic } from './paths.mjs';
import { formatPlayerDialogue, sanitizePlayerName } from './player-name.mjs';
import { normalizeScale, SCALE_MODES } from './sprite-geometry.mjs';

export const EDGE_PEEK_CLIP_RATIO_WIDE = 0.25;
export const EDGE_PEEK_CLIP_RATIO_SQUARE = 0.20;

/**
 * @param {string} pose
 * @param {{width: number, height: number, cropKind: import('./types.d.ts').CropKind}} [frameMeta]
 * @returns {import('./types.d.ts').PoseLayout}
 */
export function getPoseLayout(pose, frameMeta = { width: 256, height: 256, cropKind: 'square' }) {
  let clipRightRatio = 0;
  if (pose === 'edge_peek') {
    clipRightRatio = frameMeta.cropKind === 'wide' ? EDGE_PEEK_CLIP_RATIO_WIDE : EDGE_PEEK_CLIP_RATIO_SQUARE;
  }
  return {
    align: pose === 'edge_peek' ? 'right' : 'center',
    clipRightRatio,
    srcWidth: frameMeta.width,
    srcHeight: frameMeta.height
  };
}

const IMMEDIATE_POSES = new Set(['error', 'done', 'proud', 'spin', 'wave', 'reset_hype']);
/** @type {Record<string, string[]>} */
const WORK_POOLS = {
  thinking: ['thinking', 'brainstorm', 'notes', 'holo_panels'],
  coding: ['coding', 'holo_desk', 'holo_panels'],
  wrench: ['wrench', 'holo_panels', 'coding', 'sweat'],
  reading: ['reading', 'notes', 'searching'],
  searching: ['searching', 'notes', 'reading', 'holo_panels'],
  sweat: ['sweat'],
  holo_desk: ['holo_desk'],
  holo_panels: ['holo_panels']
};

/**
 * Low-latency pose scheduler mirroring the plugin's work pools while defaulting
 * pose dwell and work-to-idle hold to 0ms for instant CLI transitions.
 *
 * @param {{ minPoseDwellMs?: number, workToIdleHoldMs?: number, random?: () => number }} [options]
 * @returns {(next: string, now: number, opts?: { work?: string | null, immediate?: boolean }) => string}
 */
export function createFastPoseScheduler({
  minPoseDwellMs = 0,
  workToIdleHoldMs = 0,
  random = Math.random
} = {}) {
  let pose = 'idle';
  /** @type {string | undefined} */
  let phase;
  let shownAt = -Infinity;
  /** @type {number | undefined} */
  let rotateAt;
  /** @type {number | undefined} */
  let idleAt;

  /** @param {string} id @returns {boolean} */
  const isPhase = id => Object.hasOwn(WORK_POOLS, id);
  const rotationPeriod = () => (random() < 0.65 ? 5000 : 10000);

  /** @param {string} next @param {number} now @returns {string} */
  function show(next, now) {
    if (pose !== next) shownAt = now;
    pose = next;
    return pose;
  }

  /** @param {string} next @param {number} now @returns {string} */
  function enter(next, now) {
    phase = next;
    rotateAt = now + rotationPeriod();
    return show(next, now);
  }

  /**
   * @param {string} next
   * @param {number} now
   * @param {{ work?: string | null, immediate?: boolean }} [opts]
   * @returns {string}
   */
  return (next, now, { work = isPhase(next) ? next : null, immediate = false } = {}) => {
    if (immediate || (!work && IMMEDIATE_POSES.has(next))) {
      phase = idleAt = undefined;
      return show(next, now);
    }
    if (!work) {
      if (phase) {
        if (workToIdleHoldMs > 0) {
          idleAt ??= now;
          if (now - idleAt < workToIdleHoldMs) return pose;
        }
        phase = idleAt = undefined;
      }
      return show(next, now);
    }

    idleAt = undefined;
    if (!phase || work !== phase) {
      if (phase && minPoseDwellMs > 0 && now - shownAt < minPoseDwellMs) {
        return pose;
      }
      return enter(work, now);
    }

    if (rotateAt !== undefined && now >= rotateAt && now - shownAt >= minPoseDwellMs) {
      const choices = WORK_POOLS[phase].filter(id => id !== pose);
      const nextPose = choices.length ? choices[Math.floor(random() * choices.length)] : pose;
      rotateAt = now + rotationPeriod();
      return show(nextPose, now);
    }

    return pose;
  };
}

/** @param {string} filePath @returns {string} */
function statFingerprint(filePath) {
  const info = statSync(filePath, { throwIfNoEntry: false });
  return info ? `${info.ino}:${info.mtimeMs}:${info.size}` : '';
}

/** @param {unknown} value @returns {import('./types.d.ts').RendererKind | null} */
function normalizeRenderer(value) {
  return value === 'kitty' || value === 'halfblock' ? value : null;
}

/** @param {NodeJS.ProcessEnv} [env] @returns {import('./types.d.ts').RendererKind} */
export function detectDefaultRenderer(env = process.env) {
  if (env.HERDR_ENV === '1') return 'kitty';
  if (env.KITTY_WINDOW_ID) return 'kitty';
  if (/ghostty|herdr|kitty|wezterm/i.test(env.TERM_PROGRAM || '')) return 'kitty';
  return 'halfblock';
}

/** @param {number} n @returns {string} */
function compactTokens(n) {
  if (!Number.isFinite(n) || n < 0) return '0';
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(n >= 100_000 ? 0 : 1)}k`;
  return String(Math.round(n));
}

/**
 * @param {Record<string, import('./types.d.ts').TelemetryQuotaEntry> | undefined} quotaObj
 * @param {number} now
 * @param {import('./types.d.ts').SupportedLang} language
 * @param {(resetTime: string, now?: number, language?: string) => string | null} formatCountdown
 * @returns {import('./types.d.ts').QuotaInfo}
 */
function parseTelemetryQuota(quotaObj, now, language, formatCountdown) {
  if (!quotaObj || typeof quotaObj !== 'object') {
    return { available: false, selected: null, pools: [], lowQuota: false, resetTriggered: false };
  }

  /** @type {import('./types.d.ts').QuotaPoolInfo[]} */
  const pools = [];
  for (const [id, entry] of Object.entries(quotaObj)) {
    if (!entry || entry.disabled) continue;
    if (typeof entry.remaining_fraction !== 'number' || !Number.isFinite(entry.remaining_fraction)) continue;
    const fraction = Math.max(0, Math.min(1, entry.remaining_fraction));
    const resetTime = entry.reset_time || (
      typeof entry.reset_in_seconds === 'number' && Number.isFinite(entry.reset_in_seconds)
        ? new Date(now + entry.reset_in_seconds * 1000).toISOString()
        : null
    );
    pools.push({
      id,
      fraction,
      percent: Math.round(fraction * 100),
      resetTime,
      countdown: resetTime ? formatCountdown(resetTime, now, language) : null
    });
  }

  if (!pools.length) {
    return { available: false, selected: null, pools: [], lowQuota: false, resetTriggered: false };
  }

  pools.sort((a, b) => a.fraction - b.fraction);
  const selected = pools[0];
  return {
    available: true,
    selected,
    pools,
    lowQuota: selected.fraction < 0.25
  };
}

/**
 * @param {import('./types.d.ts').TelemetryPayload | null} telemetry
 * @returns {import('./types.d.ts').ContextInfo | null}
 */
function parseTelemetryContext(telemetry) {
  const cw = telemetry?.context_window;
  if (!cw || typeof cw !== 'object') return null;

  const limit = typeof cw.context_window_size === 'number' && Number.isFinite(cw.context_window_size) && cw.context_window_size > 0
    ? cw.context_window_size
    : 0;

  let used = 0;
  if (cw.current_usage && typeof cw.current_usage.input_tokens === 'number' && Number.isFinite(cw.current_usage.input_tokens)) {
    used = (cw.current_usage.input_tokens || 0)
      + (cw.current_usage.cache_read_input_tokens || 0)
      + (cw.current_usage.cache_creation_input_tokens || 0)
      + (cw.current_usage.output_tokens || 0);
  } else if (typeof cw.total_input_tokens === 'number' && Number.isFinite(cw.total_input_tokens)) {
    used = cw.total_input_tokens + (typeof cw.total_output_tokens === 'number' && Number.isFinite(cw.total_output_tokens) ? cw.total_output_tokens : 0);
  } else if (typeof cw.used_percentage === 'number' && Number.isFinite(cw.used_percentage) && limit > 0) {
    used = Math.round((cw.used_percentage / 100) * limit);
  }

  const pct = typeof cw.used_percentage === 'number' && Number.isFinite(cw.used_percentage)
    ? Math.max(0, Math.min(100, cw.used_percentage))
    : limit > 0
      ? Math.max(0, Math.min(100, (used / limit) * 100))
      : null;

  /** @type {number | null} */
  let cacheHitPct = null;
  if (cw.current_usage && typeof cw.current_usage.cache_read_input_tokens === 'number' && Number.isFinite(cw.current_usage.cache_read_input_tokens)) {
    const promptTotal = (cw.current_usage.input_tokens || 0) + (cw.current_usage.cache_read_input_tokens || 0);
    if (promptTotal > 0) {
      cacheHitPct = Math.round((cw.current_usage.cache_read_input_tokens / promptTotal) * 100);
    }
  }

  return {
    available: pct !== null || used > 0,
    used,
    limit,
    percent: pct !== null ? Math.round(pct) : 0,
    usedText: compactTokens(used),
    limitText: limit > 0 ? compactTokens(limit) : '?',
    cacheHitPct
  };
}

/**
 * Create the Gemini-chan TUI state engine reusing the plugin's scheduling,
 * quote, interaction, and transcript context modules.
 *
 * @param {import('./types.d.ts').CompanionEngineOptions} [options]
 * @returns {Promise<import('./types.d.ts').CompanionEngine>}
 */
export async function createCompanionEngine(options = {}) {
  const paths = { ...getPaths(), ...options.paths };
  /** @param {string} rel @returns {string} */
  const pluginUrl = rel => pathToFileURL(join(paths.pluginDir, rel)).href;

  const [
    { leasedWork },
    { readHookState },
    { createClipPlayback, createHookOneShots, createIdleCycle, oneShotMs },
    { bubbleDurationMs, createEventBubbles, createPetPokes, createSleepTaps, isWorking },
    { createQuotePicker, mergeLocalizedQuotes, mergeQuotes },
    { createContextSource }
  ] = await /** @type {Promise<[
    import('./types.d.ts').PluginPoseSchedulerModule,
    import('./types.d.ts').PluginRuntimePathsModule,
    import('./types.d.ts').PluginIdleModule,
    import('./types.d.ts').PluginInteractionsModule,
    import('./types.d.ts').PluginQuotesModule,
    import('./types.d.ts').PluginContextModule
  ]>} */ (Promise.all([
    import(pluginUrl('scripts/pose-scheduler.mjs')),
    import(pluginUrl('scripts/runtime-paths.mjs')),
    import(pluginUrl('sidecars/gemini_chan/idle.mjs')),
    import(pluginUrl('sidecars/gemini_chan/interactions.mjs')),
    import(pluginUrl('sidecars/gemini_chan/quotes.mjs')),
    import(pluginUrl('sidecars/gemini_chan/context.mjs'))
  ]));

  const actions = loadActions(paths.pluginDir);
  const actionsById = new Map(actions.map(action => [action.id, action]));
  const pinnableActions = actions.filter(action => action.oneShot !== true);
  const actionIds = actions.map(action => action.id);

  const koQuotesPath = fileURLToPath(new URL('./quotes-ko.json', import.meta.url));
  const builtInQuotes = /** @type {Partial<import('./types.d.ts').QuoteBook>} */ (readJson(join(paths.pluginDir, 'sidecars/gemini_chan/quotes.json')) || { states: {}, ambient: [] });
  const localizedQuotes = {
    ko: /** @type {import('./types.d.ts').KoQuoteFile} */ (readJson(koQuotesPath) || { states: {}, ambient: [], pout: {}, workPoke: {}, system: {} }),
    zh: /** @type {Partial<import('./types.d.ts').QuoteBook>} */ (readJson(join(paths.pluginDir, 'sidecars/gemini_chan/quotes-zh.json')) || { states: {}, ambient: [] }),
    ja: /** @type {Partial<import('./types.d.ts').QuoteBook>} */ (readJson(join(paths.pluginDir, 'sidecars/gemini_chan/quotes-ja.json')) || { states: {}, ambient: [] })
  };

  const savedConfig = /** @type {Partial<import('./types.d.ts').TuiConfig>} */ (readJson(paths.tuiConfigPath) || {});
  const initialRenderer = normalizeRenderer(options.renderer)
    || normalizeRenderer(savedConfig.renderer)
    || detectDefaultRenderer();
  const hasSavedLang = typeof savedConfig.language === 'string' && savedConfig.language.length > 0;
  const isLegacyEnDefault = !savedConfig.configVersion && savedConfig.language === 'en';
  const rawInitialLang = options.language
    || (isLegacyEnDefault ? DEFAULT_LANG : (hasSavedLang ? savedConfig.language : DEFAULT_LANG));
  const initialLanguage = normalizeLanguage(rawInitialLang);
  const hasExplicitName = options.playerName !== undefined;
  const savedPlayerName = sanitizePlayerName(savedConfig.playerName ?? '');
  const initialPlayerName = hasExplicitName ? sanitizePlayerName(options.playerName) : savedPlayerName;

  let persistedScale = normalizeScale(savedConfig.scale);
  /** @type {import('./types.d.ts').TuiConfig} */
  const config = {
    configVersion: 2,
    renderer: initialRenderer,
    scale: options.scale === undefined ? persistedScale : normalizeScale(options.scale),
    language: initialLanguage,
    playerName: initialPlayerName,
    petCount: typeof savedConfig.petCount === 'number' && Number.isSafeInteger(savedConfig.petCount) && savedConfig.petCount >= 0 ? savedConfig.petCount : 0,
    showBubble: typeof savedConfig.showBubble === 'boolean' ? savedConfig.showBubble : true,
    quietBubbles: typeof savedConfig.quietBubbles === 'boolean' ? savedConfig.quietBubbles : true,
    autoMode: typeof savedConfig.autoMode === 'boolean' ? savedConfig.autoMode : true,
    pinned: typeof savedConfig.pinned === 'string' && actionsById.has(savedConfig.pinned) ? savedConfig.pinned : null
  };

  function persistConfig() {
    try {
      writeJsonAtomic(paths.tuiConfigPath, { ...config, scale: persistedScale });
    } catch {
      // Never crash the TUI on transient disk errors.
    }
  }

  if ((isLegacyEnDefault && !options.language) || (hasExplicitName && initialPlayerName !== savedPlayerName)) {
    persistConfig();
  }

  let customQuotes = /** @type {import('./types.d.ts').CustomQuotesFile | null} */ (readJson(paths.customQuotesPath));
  let customQuotesFp = statFingerprint(paths.customQuotesPath);
  let quoteBooks = mergeQuotesWithKo(actionIds, builtInQuotes, localizedQuotes, customQuotes, mergeQuotes, mergeLocalizedQuotes);
  let pickers = {
    ko: createQuotePicker(quoteBooks.ko),
    en: createQuotePicker(quoteBooks.en),
    zh: createQuotePicker(quoteBooks.zh),
    ja: createQuotePicker(quoteBooks.ja)
  };

  function reloadQuotesIfChanged() {
    const fp = statFingerprint(paths.customQuotesPath);
    if (fp !== customQuotesFp) {
      customQuotesFp = fp;
      customQuotes = /** @type {import('./types.d.ts').CustomQuotesFile | null} */ (readJson(paths.customQuotesPath));
      quoteBooks = mergeQuotesWithKo(actionIds, builtInQuotes, localizedQuotes, customQuotes, mergeQuotes, mergeLocalizedQuotes);
      pickers = {
        ko: createQuotePicker(quoteBooks.ko),
        en: createQuotePicker(quoteBooks.en),
        zh: createQuotePicker(quoteBooks.zh),
        ja: createQuotePicker(quoteBooks.ja)
      };
    }
  }

  /** @type {Map<string, string>} */
  const lastSystemQuotes = new Map();

  /** @param {string} key @returns {string} */
  function pickSystemQuote(key) {
    const pool = localizedQuotes.ko?.system?.[key];
    if (!Array.isArray(pool) || pool.length === 0) return '';
    const prev = lastSystemQuotes.get(key);
    const candidates = pool.length > 1 ? pool.filter(line => line !== prev) : pool;
    const chosen = (candidates.length ? candidates : pool)[Math.floor(Math.random() * (candidates.length || pool.length))];
    lastSystemQuotes.set(key, chosen);
    return formatPlayerDialogue(chosen, config.playerName);
  }

  /** @param {string} actionId @param {boolean} [allowAmbient] @returns {string} */
  function pickQuote(actionId, allowAmbient = false) {
    reloadQuotesIfChanged();
    const picker = pickers[config.language] || pickers.en;
    if (config.language === 'ko') {
      const raw = picker(actionId, allowAmbient) || picker('idle', true) || '';
      return formatPlayerDialogue(raw, config.playerName);
    }
    return picker(actionId, allowAmbient) || actionsById.get(actionId)?.label || actionId;
  }

  const idleCycle = createIdleCycle(actions);
  const schedulePose = createFastPoseScheduler({
    minPoseDwellMs: options.minPoseDwellMs ?? 0,
    workToIdleHoldMs: options.workToIdleHoldMs ?? 0
  });
  const hookOneShots = createHookOneShots();
  const clips = createClipPlayback();
  const eventBubbles = createEventBubbles();
  const sleepTaps = createSleepTaps();
  const petPokes = wrapPetPokes(createPetPokes(), localizedQuotes.ko, () => config.playerName);
  const contextSource = createContextSource({ pollMs: 1200 });

  /** @type {string | null} */
  let hookFp = null;
  /** @type {import('./types.d.ts').HookSessionState | null} */
  let hookState = null;
  /** @type {string | null} */
  let telemetryFp = null;
  /** @type {import('./types.d.ts').TelemetryPayload | null} */
  let telemetry = null;

  let lastActivity = Date.now();
  /** @type {string | null} */
  let lastHookEventId = null;
  let lastLowQuota = false;
  let resetUntil = 0;
  /** @type {{ id: string; until: number; onceClip?: boolean; token?: number } | null} */
  let manualOneShot = null;
  let manualOneShotSeq = 0;
  let activeOneShotToken = '';
  /** @type {import('./types.d.ts').BubbleState | null} */
  let manualBubble = null;
  /** @type {import('./types.d.ts').BubbleState | null} */
  let eventBubble = null;
  /** @type {import('./types.d.ts').PoseBubbleState | null} */
  let poseBubble = null;
  let showHelp = false;

  // Frame animation cursor
  let currentPose = 'idle';
  let currentFrameInfo = resolveActionFrames(actionsById.get('idle'), paths);
  let frameIndex = 0;
  let lastFrameAdvance = Date.now();

  /** @returns {number} */
  function nextPoseRefreshDelay() {
    if (typeof options.poseBubbleRefreshMs === 'number' && Number.isFinite(options.poseBubbleRefreshMs) && options.poseBubbleRefreshMs > 0) {
      return options.poseBubbleRefreshMs;
    }
    return 12_000 + Math.floor(Math.random() * 6_001);
  }

  /**
   * @param {string} pose
   * @param {number} now
   * @param {{ allowAmbient?: boolean }} [opts]
   */
  function refreshPoseBubble(pose, now, { allowAmbient = false } = {}) {
    poseBubble = {
      id: pose,
      text: pickQuote(pose, allowAmbient),
      style: actionsById.get(pose)?.bubbleStyle || 'speech',
      updatedAt: now,
      nextRefreshAt: now + nextPoseRefreshDelay()
    };
  }

  if (config.language === 'ko') {
    refreshPoseBubble(currentPose, lastFrameAdvance, { allowAmbient: false });
  }

  /** @param {number} now */
  function refreshFiles(now) {
    const nextHookFp = statFingerprint(paths.hookStatePath);
    if (nextHookFp !== hookFp) {
      hookFp = nextHookFp;
      const convHint = telemetry?.conversation_id || telemetry?.session_id;
      hookState = readHookState(paths.hookStatePath, join(paths.runtimeDir, 'active-conversation.json'), now, convHint || undefined);
      if (hookState?.eventId && hookState.eventId !== lastHookEventId) {
        lastHookEventId = hookState.eventId;
        lastActivity = Math.max(lastActivity, hookState.updatedAt || now);
      }
    }

    const nextTelFp = statFingerprint(paths.telemetryPath);
    if (nextTelFp !== telemetryFp) {
      telemetryFp = nextTelFp;
      telemetry = /** @type {import('./types.d.ts').TelemetryPayload | null} */ (readJson(paths.telemetryPath));
      if (telemetry?.updatedAt) {
        lastActivity = Math.max(lastActivity, telemetry.updatedAt);
      }
      // Re-resolve hook state for this conversation if hook file exists.
      if (telemetry?.conversation_id || telemetry?.session_id) {
        hookState = readHookState(
          paths.hookStatePath,
          join(paths.runtimeDir, 'active-conversation.json'),
          now,
          telemetry.conversation_id || telemetry.session_id
        );
      }
    }
  }

  /**
   * @param {string} id
   * @param {string | null} text
   * @param {string | undefined} style
   * @param {number} now
   * @param {number} [duration]
   */
  function showBubble(id, text, style, now, duration = bubbleDurationMs) {
    if (!config.showBubble) return;
    const resolvedText = text
      ? (config.language === 'ko' ? formatPlayerDialogue(text, config.playerName) : text)
      : pickQuote(id, false);
    manualBubble = {
      id,
      text: resolvedText,
      style: style || actionsById.get(id)?.bubbleStyle || 'speech',
      expiresAt: now + duration
    };
  }

  /** @returns {import('./types.d.ts').ContextInfo | null} */
  function resolveFallbackContext() {
    const convId = hookState?.conversationId || telemetry?.conversation_id || telemetry?.session_id;
    try {
      const ctx = contextSource.read(
        contextSource.select(convId, hookState),
        hookState?.eventId ?? hookState?.updatedAt
      );
      if (!ctx?.available) return null;
      return {
        available: true,
        used: ctx.usedTokens || 0,
        limit: ctx.limit || 0,
        percent: Math.round(ctx.percent || 0),
        usedText: ctx.usedLabel || compactTokens(ctx.usedTokens || 0),
        limitText: ctx.limitLabel || (ctx.limit ? compactTokens(ctx.limit) : '?'),
        cacheHitPct: typeof ctx.cacheHitPercent === 'number' && Number.isFinite(ctx.cacheHitPercent) ? Math.round(ctx.cacheHitPercent) : null,
        modelName: ctx.modelLabel || null
      };
    } catch {
      return null;
    }
  }

  /** @returns {string | null} */
  function resolveTelemetryState() {
    if (!telemetry) return null;
    if (telemetry.agent_state === 'tool_use' || telemetry.agent_state === 'working') return 'thinking';
    if (telemetry.agent_state === 'error') return 'error';
    if (telemetry.agent_state === 'reviewing') return 'reading';
    return null;
  }

  /**
   * @param {number} now
   * @param {import('./types.d.ts').QuotaInfo} quotaInfo
   * @returns {{ pose: string, source: string, token?: string }}
   */
  function computeEffectivePose(now, quotaInfo) {
    if (manualOneShot && manualOneShot.until > now) {
      return { pose: manualOneShot.id, source: 'manual-oneshot', token: manualOneShot.token !== undefined ? String(manualOneShot.token) : undefined };
    }
    if (manualOneShot && manualOneShot.until <= now) {
      manualOneShot = null;
    }
    if (!config.autoMode && config.pinned && actionsById.has(config.pinned)) {
      return { pose: config.pinned, source: 'pinned' };
    }

    const activeWork = leasedWork(hookState, now);
    const pokeReaction = petPokes.resolve(activeWork || currentPose, now);
    if (pokeReaction) {
      return { pose: pokeReaction.id, source: 'poke' };
    }

    if (typeof hookState?.errorUntil === 'number' && hookState.errorUntil > now) {
      clips.cancel(now);
      return { pose: 'error', source: 'hook-error' };
    }

    if (activeWork) {
      // Preempt any previous turn's lingering one-shot clip immediately when new work starts.
      clips.cancel(now);
      return { pose: schedulePose(activeWork, now, { work: activeWork }), source: 'hook-work' };
    }

    const hookOneShot = hookOneShots.resolve(hookState, now);
    if (hookOneShot && hookOneShot.state !== 'idle') {
      const clip = clips.resolve({ key: `hook:${hookOneShot.token}`, state: hookOneShot.state }, now);
      if (clip) {
        return { pose: clip.state, source: 'hook-oneshot', token: hookOneShot.token };
      }
    }

    const telState = resolveTelemetryState();
    if (telState && telemetry && typeof telemetry.updatedAt === 'number' && Number.isFinite(telemetry.updatedAt) && now - telemetry.updatedAt < 15_000) {
      return { pose: schedulePose(telState, now, { work: telState === 'error' ? null : telState }), source: 'telemetry' };
    }

    if (resetUntil > now) {
      return { pose: schedulePose('reset_hype', now, { immediate: true }), source: 'quota-reset' };
    }

    const idleCandidate = idleCycle(now, lastActivity, true, quotaInfo.lowQuota);
    return { pose: schedulePose(idleCandidate, now, { work: null }), source: 'idle' };
  }

  /** @param {number} [now] @returns {import('./types.d.ts').CompanionSnapshot} */
  function tick(now = Date.now()) {
    refreshFiles(now);
    clips.expire(now);

    const quotaInfo = parseTelemetryQuota(telemetry?.quota, now, config.language, formatCountdown);
    if (quotaInfo.available && quotaInfo.selected) {
      const maxFrac = Math.max(...quotaInfo.pools.map(p => p.fraction));
      if (lastLowQuota && maxFrac >= 0.9) {
        resetUntil = now + 8000;
      }
      lastLowQuota = quotaInfo.lowQuota;
    }

    let resolved = computeEffectivePose(now, quotaInfo);
    if (resolved.source === 'manual-oneshot' && manualOneShot?.onceClip && currentPose === resolved.pose &&
        currentFrameInfo.paths.length > 1 && resolved.token === activeOneShotToken &&
        now - lastFrameAdvance >= currentFrameInfo.frameMs) {
      const steps = Math.max(1, Math.floor((now - lastFrameAdvance) / currentFrameInfo.frameMs));
      if (frameIndex + steps >= currentFrameInfo.paths.length) {
        manualOneShot = null;
        activeOneShotToken = '';
        resolved = computeEffectivePose(now, quotaInfo);
      }
    }
    const nextPose = actionsById.has(resolved.pose) ? resolved.pose : 'idle';
    const isNewOneShot = resolved.source === 'manual-oneshot' && Boolean(resolved.token) && resolved.token !== activeOneShotToken;
    if (resolved.source !== 'manual-oneshot') activeOneShotToken = '';

    if (nextPose !== currentPose || isNewOneShot) {
      currentPose = nextPose;
      currentFrameInfo = resolveActionFrames(actionsById.get(nextPose), paths);
      frameIndex = 0;
      lastFrameAdvance = now;
      activeOneShotToken = isNewOneShot ? (resolved.token || '') : '';
      if (config.language === 'ko') {
        refreshPoseBubble(currentPose, now, { allowAmbient: false });
      }
    } else if (currentFrameInfo.paths.length > 1 && now - lastFrameAdvance >= currentFrameInfo.frameMs) {
      const elapsed = now - lastFrameAdvance;
      const steps = Math.max(1, Math.floor(elapsed / currentFrameInfo.frameMs));
      const nextIdx = frameIndex + steps;
      if (resolved.source === 'hook-oneshot' && resolved.token && nextIdx >= currentFrameInfo.paths.length) {
        hookOneShots.finish(resolved.token);
        clips.cancel(now);
      }
      frameIndex = nextIdx % currentFrameInfo.paths.length;
      lastFrameAdvance = elapsed > 1000 ? now : lastFrameAdvance + steps * currentFrameInfo.frameMs;
    }

    // Event-driven bubbles
    const quotaAlert = quotaInfo.lowQuota && quotaInfo.selected
      ? `${quotaInfo.selected.id}: ${quotaInfo.selected.percent}%`
      : null;

    const bubblePick = eventBubbles(
      {
        state: currentPose,
        eventId: hookState?.eventId,
        turnId: hookState?.turnId,
        bubbleEvents: hookState?.bubbleEvents ?? [],
        quotaAlert,
        quotaLow: quotaInfo.lowQuota,
        activityAt: lastActivity,
        idleEligible: currentPose === 'idle' || currentPose === 'low_quota'
      },
      now,
      config.quietBubbles,
      { enabled: config.showBubble, ready: !manualBubble || manualBubble.expiresAt <= now }
    );

    if (bubblePick) {
      const resolvedText = bubblePick.text
        ? (config.language === 'ko' ? formatPlayerDialogue(bubblePick.text, config.playerName) : bubblePick.text)
        : pickQuote(bubblePick.id, bubblePick.ambient === true);
      eventBubble = {
        id: bubblePick.id,
        text: resolvedText,
        style: actionsById.get(bubblePick.id)?.bubbleStyle || 'speech',
        expiresAt: now + bubbleDurationMs
      };
    }

    if (manualBubble && manualBubble.expiresAt <= now) manualBubble = null;
    if (eventBubble && eventBubble.expiresAt <= now) eventBubble = null;

    if (config.language === 'ko' && config.showBubble) {
      if (!poseBubble || poseBubble.id !== currentPose) {
        refreshPoseBubble(currentPose, now, { allowAmbient: false });
      } else if (!manualBubble && !eventBubble && now >= poseBubble.nextRefreshAt) {
        refreshPoseBubble(currentPose, now, { allowAmbient: currentPose === 'idle' });
      }
    }

    const activeBubble = config.showBubble
      ? (manualBubble || eventBubble || (config.language === 'ko' ? poseBubble : null))
      : null;
    const action = actionsById.get(currentPose);
    const ctxTelemetry = parseTelemetryContext(telemetry);
    const ctxFallback = ctxTelemetry ? null : resolveFallbackContext();
    const context = ctxTelemetry || ctxFallback;

    const modelName = telemetry?.model?.display_name
      || telemetry?.model?.id
      || ctxFallback?.modelName
      || t(config.language, 'Default model');

    return {
      pose: currentPose,
      poseLayout: { ...getPoseLayout(currentPose, currentFrameInfo), scale: config.scale },
      action,
      poseLabel: actionLabel(config.language, action),
      framePath: currentFrameInfo.paths[frameIndex] || currentFrameInfo.paths[0] || null,
      framePaths: currentFrameInfo.paths,
      frameIndex,
      frameCount: currentFrameInfo.paths.length,
      bubble: activeBubble,
      context,
      quota: quotaInfo,
      modelName,
      tool: hookState?.tool || null,
      config: { ...config },
      showHelp,
      /** @type {(key: string, values?: Record<string, string | number>) => string} */
      t: (key, values) => t(config.language, key, values)
    };
  }

  /**
   * @param {import('./types.d.ts').TuiActionName} name
   * @param {number} [now]
   * @returns {import('./types.d.ts').HandleActionResult}
   */
  function handleAction(name, now = Date.now()) {
    lastActivity = now;

    switch (name) {
      case 'cycle_scale':
      case 'set_scale_auto':
      case 'set_scale_1x':
      case 'set_scale_2x':
      case 'set_scale_3x':
      case 'set_scale_4x': {
        config.scale = name === 'cycle_scale'
          ? SCALE_MODES[(SCALE_MODES.indexOf(config.scale) + 1) % SCALE_MODES.length]
          : normalizeScale(name.slice('set_scale_'.length));
        persistedScale = config.scale;
        persistConfig();
        return { scale: config.scale };
      }
      case 'toggle_renderer': {
        config.renderer = config.renderer === 'kitty' ? 'halfblock' : 'kitty';
        persistConfig();
        return { rendererChanged: true, renderer: config.renderer };
      }
      case 'pet': {
        if (currentPose === 'sleeping') {
          const woke = sleepTaps.tap(now);
          if (woke) {
            manualOneShot = { id: 'wave', until: now + oneShotMs, token: ++manualOneShotSeq };
            showBubble('wave', null, 'love', now);
          } else {
            showBubble('sleeping', null, 'thought', now, 3000);
          }
          return { petted: true };
        }
        config.petCount += 1;
        persistConfig();
        const res = petPokes.react(currentPose, now, config.language);
        if (res) {
          showBubble(res.id, res.text ?? null, actionsById.get(res.id)?.bubbleStyle, now);
        }
        return { petted: true };
      }
      case 'poke': {
        const res = petPokes.react(isWorking(currentPose) ? currentPose : 'coding', now, config.language);
        if (res) {
          showBubble(res.id, res.text ?? null, actionsById.get(res.id)?.bubbleStyle, now);
        }
        return { poked: true };
      }
      case 'feed': {
        manualOneShot = { id: 'eat_tokens', until: now + oneShotMs, token: ++manualOneShotSeq };
        showBubble('eat_tokens', null, 'love', now);
        return { fed: true };
      }
      case 'pin_next':
      case 'pin_prev': {
        manualOneShot = null;
        const step = name === 'pin_next' ? 1 : -1;
        const currentIdx = pinnableActions.findIndex(a => a.id === (config.pinned || currentPose));
        const nextIdx = (Math.max(0, currentIdx) + step + pinnableActions.length) % pinnableActions.length;
        const chosen = pinnableActions[nextIdx];
        config.autoMode = false;
        config.pinned = chosen.id;
        persistConfig();
        showBubble(chosen.id, null, chosen.bubbleStyle, now, 3800);
        return { pinned: chosen.id };
      }
      case 'auto': {
        manualOneShot = null;
        config.autoMode = true;
        config.pinned = null;
        persistConfig();
        if (config.language === 'ko') {
          showBubble('idle', pickSystemQuote('autoResume') || pickQuote('idle', false), 'speech', now, 3500);
        } else {
          showBubble('idle', t(config.language, 'Auto · Follow Agent'), 'speech', now, 3000);
        }
        return { auto: true };
      }
      case 'cycle_language': {
        const idx = SUPPORTED_LANGS.indexOf(config.language);
        config.language = SUPPORTED_LANGS[(idx + 1) % SUPPORTED_LANGS.length];
        persistConfig();
        if (config.language === 'ko') {
          refreshPoseBubble(currentPose, now, { allowAmbient: false });
        } else {
          poseBubble = null;
        }
        if (manualBubble) {
          manualBubble = { ...manualBubble, text: pickQuote(manualBubble.id, false) };
        }
        if (eventBubble) {
          eventBubble = { ...eventBubble, text: pickQuote(eventBubble.id, false) };
        }
        return { language: config.language };
      }
      case 'toggle_bubbles': {
        config.showBubble = !config.showBubble;
        persistConfig();
        return { showBubble: config.showBubble };
      }
      case 'toggle_help': {
        showHelp = !showHelp;
        return { showHelp };
      }
      default:
        return {};
    }
  }

  /**
   * @param {string | null} poseId
   * @param {import('./types.d.ts').PoseSelectionOptions} [options]
   * @param {number} [now]
   * @returns {import('./types.d.ts').PoseSelectionResult}
   */
  function selectPose(poseId, options = {}, now = Date.now()) {
    lastActivity = now;
    if (!poseId || poseId === 'auto') {
      manualOneShot = null;
      handleAction('auto', now);
      return { auto: true };
    }
    const chosen = actionsById.get(poseId);
    if (!chosen) return {};
    const mode = chosen.oneShot === true && options.mode === 'once' ? 'once' : 'loop';
    if (mode === 'loop') {
      manualOneShot = null;
      config.autoMode = false;
      config.pinned = chosen.id;
      persistConfig();
      showBubble(chosen.id, null, chosen.bubbleStyle, now, 3800);
      return { pinned: chosen.id, mode: 'loop' };
    }
    const frameInfo = resolveActionFrames(chosen, paths);
    const clipMs = frameInfo.paths.length * frameInfo.frameMs;
    const durationMs = Math.max(oneShotMs, clipMs + 500);
    manualOneShot = { id: chosen.id, until: now + durationMs, onceClip: true, token: ++manualOneShotSeq };
    showBubble(chosen.id, null, chosen.bubbleStyle, now, Math.max(3800, clipMs));
    return { oneShot: chosen.id, mode: 'once' };
  }

  /** @returns {string[]} */
  function getFirstFramePaths() {
    /** @type {string[]} */
    const firsts = [];
    /** @type {Set<string>} */
    const seen = new Set();
    for (const action of actions) {
      const first = resolveActionFrames(action, paths).paths[0];
      if (first && !seen.has(first)) {
        seen.add(first);
        firsts.push(first);
      }
    }
    return firsts;
  }

  /**
   * @param {string} rawName
   * @param {number} [now]
   * @returns {{ playerName: string }}
   */
  function setPlayerName(rawName, now = Date.now()) {
    lastActivity = now;
    const nextName = sanitizePlayerName(rawName);
    config.playerName = nextName;
    persistConfig();
    if (config.language === 'ko') {
      const line = pickSystemQuote(nextName ? 'nameSet' : 'nameCleared');
      if (line) {
        showBubble('wave', line, 'love', now, 4500);
      }
      refreshPoseBubble(currentPose, now, { allowAmbient: false });
    }
    return { playerName: nextName };
  }

  return {
    tick,
    handleAction,
    selectPose,
    setPlayerName,
    getFirstFramePaths,
    get actions() { return actions.map(action => ({ ...action })); },
    get config() { return { ...config }; },
    get paths() { return paths; }
  };
}
