import { statSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { discoverSkins, isSkinSelection, loadActions, resolveActionFrames, resolveActiveSkinId } from './frames.mjs';
import {
  actionLabel,
  DEFAULT_LANG,
  formatCountdown,
  getSleepVariant,
  getIdleTimeSlot,
  mergeQuotesWithKo,
  normalizeLanguage,
  skinLabel,
  quotaName,
  SUPPORTED_LANGS,
  t,
  wrapPetPokes
} from './i18n-ko.mjs';
import { getPaths, readJson, writeJsonAtomic } from './paths.mjs';
import { formatPlayerDialogue, sanitizePlayerName } from './player-name.mjs';
import { createQuotaPoller } from './quota-poller.mjs';
import { normalizeScale, SCALE_MODES } from './sprite-geometry.mjs';
import { WORK_POOLS } from './tool-classifier.mjs';
import { createAntigravityDetector } from './antigravity-presence.mjs';
import { createBackgroundTaskMonitor } from './background-tasks.mjs';

export const EDGE_PEEK_CLIP_RATIO_WIDE = 0.25;
export const EDGE_PEEK_CLIP_RATIO_SQUARE = 0.20;
const LATCH_TTL_MS = 15_000;
const DEFAULT_BUBBLE_DURATION_MS = 6_200;
const EXPLICIT_IDLE_TELEMETRY_STATES = new Set(['idle', 'waiting', 'ready']);
const defaultRoutine = /** @type {import('./types.d.ts').PluginRoutineModule} */ (await import(pathToFileURL(join(getPaths().pluginDir, 'scripts/routine.mjs')).href));

/** @param {import('./types.d.ts').ActionDef[]} actions */
export function filterIdleAmbientActions(actions) {
  return actions.filter(action => action.idleAmbient === true && action.group !== 'work');
}

/**
 * Ambient idle cycle for surfaces where `edge_peek` only makes sense at the desktop's right edge.
 * Mirrors the plugin's createIdleCycle; `edge_peek` is skipped when undocked and weighted when docked.
 * @param {import('./types.d.ts').ActionDef[]} actions
 * @param {() => number} [random]
 * @param {{isEdgeDocked?: () => boolean, edgePeekWeight?: number, quietPeriod?: (random: () => number) => number, oneShotMs?: number, clipTimeoutMs?: number, routineModule?: import('./types.d.ts').PluginRoutineModule}} [opts]
 */
export function createDockedIdleCycle(actions, random = Math.random, opts = {}) {
  const { isEdgeDocked = () => false, edgePeekWeight = 0.55, routineModule = defaultRoutine } = opts;
  const quietPeriod = opts.quietPeriod ?? (rand => 6_000 + rand() * 5_000);
  const oneShotMs = opts.oneShotMs ?? 5500;
  const clipTimeoutMs = opts.clipTimeoutMs ?? 12_000;
  const napAfterMs = 5 * 60_000;
  const playsOnce = (/** @type {import('./types.d.ts').ActionDef | undefined} */ action) => Boolean(action?.video || action?.oneShot);
  const allVibes = actions.filter(action => action.idleAmbient);
  /** @type {number | undefined} */ let lastActivity;
  let nextVibe = 0;
  let vibeUntil = 0;
  /** @type {import('./types.d.ts').ActionDef | undefined} */ let vibe;
  let sequence = 0;
  /** @type {string | undefined} */ let previousVibe;
  /** @type {boolean | undefined} */ let wasLow;
  let warningCycles = 0;

  /** @param {number} now @param {number} activityAt @param {boolean} ambientChatter @param {boolean} lowQuota @param {{routine?: import('./types.d.ts').Routine, quotaTier?: import('./types.d.ts').QuotaTier}} [context] */
  function idleState(now, activityAt, ambientChatter, lowQuota, { routine = routineModule.evaluateRoutine(new Date(now)), quotaTier } = {}) {
    if (now - activityAt >= napAfterMs) return 'sleeping';
    const base = lowQuota ? 'low_quota' : 'idle';
    if (vibe?.id === 'quota_half' && quotaTier !== 'half') vibeUntil = now;
    const docked = Boolean(isEdgeDocked());
    const vibes = docked ? allVibes : allVibes.filter(action => action.id !== 'edge_peek');
    if (!ambientChatter || !vibes.length) return base;
    if (lastActivity !== activityAt || wasLow !== lowQuota) {
      lastActivity = activityAt;
      nextVibe = (lowQuota ? now : activityAt) + quietPeriod(random);
      vibeUntil = 0;
      warningCycles = 0;
      wasLow = lowQuota;
    }
    if (now >= nextVibe) {
      if (lowQuota && warningCycles < 2) {
        warningCycles++;
        nextVibe = now + quietPeriod(random);
        return base;
      }
      warningCycles = 0;
      const edge = vibes.find(action => action.id === 'edge_peek');
      if (docked && edge && previousVibe !== 'edge_peek' && random() < edgePeekWeight) vibe = edge;
      else {
        const rest = vibes.filter(action => action.id !== 'edge_peek');
        vibe = routineModule.pickRoutineAmbient(rest, { routine, quotaTier, lastActionId: previousVibe }, random) ?? undefined;
      }
      if (!vibe) { nextVibe = now + quietPeriod(random); return base; }
      previousVibe = vibe.id;
      sequence++;
      vibeUntil = now + (vibe.video ? clipTimeoutMs : vibe.oneShot ? oneShotMs : 8_000 + random() * 4_000);
      nextVibe = vibeUntil + quietPeriod(random);
    }
    if (now < vibeUntil && vibe && vibe.id === 'edge_peek' && !docked) { vibeUntil = now; return base; }
    return now < vibeUntil && vibe ? vibe.id : base;
  }

  idleState.clipKey = (/** @type {string} */ id) => vibe?.id === id && playsOnce(vibe) ? sequence : undefined;
  idleState.isVideo = (/** @type {string} */ id) => Boolean(vibe?.video && vibe.id === id);
  idleState.finish = (/** @type {string} */ id, /** @type {number} */ now, /** @type {number | undefined} */ key = sequence) => {
    if (key !== undefined && key === idleState.clipKey(id)) {
      vibeUntil = now;
      nextVibe = now + quietPeriod(random);
    }
  };
  /** Drop an in-progress ambient `edge_peek` (e.g. the window left the desktop edge). @param {number} now */
  idleState.cancelEdgePeek = (/** @type {number} */ now) => {
    if (vibe?.id !== 'edge_peek' || now >= vibeUntil) return false;
    vibeUntil = now;
    nextVibe = now + quietPeriod(random);
    return true;
  };
  return idleState;
}

/**
 * @param {import('./types.d.ts').HookSessionState | null} hook
 * @param {import('./types.d.ts').TelemetryPayload | null} telemetry
 */
export function isTelemetryCancellingHookWork(hook, telemetry) {
  if (!hook || !telemetry || typeof telemetry.agent_state !== 'string' ||
      !EXPLICIT_IDLE_TELEMETRY_STATES.has(telemetry.agent_state.trim().toLowerCase()) ||
      !Number.isFinite(hook.updatedAt) || !Number.isFinite(telemetry.updatedAt) ||
      /** @type {number} */ (telemetry.updatedAt) <= /** @type {number} */ (hook.updatedAt)) return false;
  const telConv = telemetry.conversation_id || telemetry.session_id || null;
  const hookConv = hook.conversationId || null;
  return !telConv || !hookConv || telConv === hookConv;
}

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

/**
 * Low-latency pose scheduler mirroring the plugin's work pools while defaulting
 * pose dwell and work-to-idle hold to 0ms for instant CLI transitions.
 *
 * @param {{ minPoseDwellMs?: number, workToIdleHoldMs?: number, workPoseMs?: number, random?: () => number }} [options]
 * @returns {((next: string, now: number, opts?: { work?: string | null, immediate?: boolean, recovering?: boolean }) => string) & { peek: (next: string, now: number, opts?: { work?: string | null, immediate?: boolean, recovering?: boolean }) => string }}
 */
export function createFastPoseScheduler({
  minPoseDwellMs = 0,
  workToIdleHoldMs = 0,
  workPoseMs = 5000,
  random: _random = Math.random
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

  /** @param {string} next @param {number} now @returns {string} */
  function show(next, now) {
    if (pose !== next) shownAt = now;
    pose = next;
    return pose;
  }

  /** @param {string} next @param {number} now @returns {string} */
  function enter(next, now) {
    phase = next;
    rotateAt = now + workPoseMs;
    return show(next, now);
  }

  /**
   * @param {string} next
   * @param {number} now
   * @param {{ work?: string | null, immediate?: boolean, recovering?: boolean }} [opts]
   * @returns {string}
   */
  const schedule = (next, now, { work = isPhase(next) ? next : null, immediate = false, recovering = false } = {}) => {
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
    if (recovering) {
      phase = undefined;
      return show('sweat', now);
    }
    if (!phase || work !== phase) {
      if (phase && minPoseDwellMs > 0 && now - shownAt < minPoseDwellMs) {
        return pose;
      }
      return enter(work, now);
    }

    if (rotateAt !== undefined && now + 50 >= rotateAt && now - shownAt >= minPoseDwellMs) {
      const nextPose = schedule.peek(next, now, { work, recovering });
      rotateAt = now + workPoseMs;
      return show(nextPose, now);
    }

    return pose;
  };
  /** @param {string} next @param {number} now @param {{work?: string | null, immediate?: boolean, recovering?: boolean}} [opts] @returns {string} */
  schedule.peek = (next, now, { work = isPhase(next) ? next : null, immediate = false, recovering = false } = {}) => {
    if (immediate || !work) return next;
    if (recovering) return 'sweat';
    if (!phase || phase !== work) {
      return phase && minPoseDwellMs > 0 && now - shownAt < minPoseDwellMs ? pose : work;
    }
    if (rotateAt !== undefined && now + 50 >= rotateAt && now - shownAt >= minPoseDwellMs) {
      const pool = WORK_POOLS[phase];
      return pool?.length ? pool[(pool.indexOf(pose) + 1) % pool.length] : work;
    }
    return pose;
  };
  return schedule;
}

/**
 * Track per-turn context token baseline and trigger `eat_tokens` once when a
 * non-error turn completes with at least 15,000 additional tokens in the same conversation.
 *
 * @returns {(input: {
 *   turnId?: string | null,
 *   completedTurnId?: string | null,
 *   conversationId?: string | null,
 *   context?: { conversationId?: string | null, usedTokens?: number } | null,
 *   state?: string | null
 * }) => boolean}
 */
export function createTokenReward() {
  /** @type {{ turnId: string, conversationId: string, tokens: number } | undefined} */
  let baseline;
  return ({ turnId, completedTurnId, conversationId, context, state }) => {
    if (baseline?.conversationId !== conversationId) baseline = undefined;
    if (!conversationId || context?.conversationId !== conversationId || !Number.isFinite(context.usedTokens)) {
      return false;
    }
    if (turnId && baseline?.turnId !== turnId) {
      baseline = { turnId, conversationId, tokens: /** @type {number} */ (context.usedTokens) };
    }
    if (!completedTurnId || baseline?.turnId !== completedTurnId || state === 'error' ||
        /** @type {number} */ (context.usedTokens) - baseline.tokens < 15_000) {
      return false;
    }
    baseline = undefined;
    return true;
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

/** @type {ReadonlyMap<string, string>} */
const TELEMETRY_BUCKET_TO_ID = new Map([
  ['gemini-weekly', 'gemini:weekly'],
  ['gemini-5h', 'gemini:5h'],
  ['3p-weekly', 'claude:weekly'],
  ['3p-5h', 'claude:5h']
]);

/**
 * @param {import('./types.d.ts').QuotaPoolInfo[]} pools
 * @param {string | null} selection
 * @returns {import('./types.d.ts').QuotaPoolInfo}
 */
function selectQuotaPool(pools, selection) {
  if (selection) {
    const matched = pools.find(pool => pool.id === selection);
    if (matched) return matched;
  }
  return pools[0];
}

/**
 * @param {import('./types.d.ts').PluginQuotaData | null | undefined} quotaData
 * @param {'agy' | 'snapshot'} source
 * @param {number | null} updatedAt
 * @param {boolean} stale
 * @param {number} now
 * @param {import('./types.d.ts').SupportedLang} language
 * @param {(resetTime: string, now?: number, language?: string) => string | null} formatCountdown
 * @param {import('./types.d.ts').PluginQuotaModule['quotaEntries']} quotaEntries
 * @param {import('./types.d.ts').PluginQuotaModule['quotaPool']} quotaPool
 * @param {string | null} selection
 * @returns {import('./types.d.ts').QuotaInfo | null}
 */
function parsePluginQuota(quotaData, source, updatedAt, stale, now, language, formatCountdown, quotaEntries, quotaPool, selection) {
  if (!quotaData?.available) return null;
  /** @type {import('./types.d.ts').QuotaPoolInfo[]} */
  const pools = [];
  for (const entry of quotaEntries) {
    const pool = quotaPool(quotaData, entry.id);
    if (!pool) continue;
    const fraction = Math.max(0, Math.min(1, pool.fraction));
    const resetTime = pool.resetTime ?? null;
    pools.push({
      id: entry.id,
      fraction,
      percent: Math.round(fraction * 100),
      resetTime,
      countdown: resetTime ? formatCountdown(resetTime, now, language) : null
    });
  }
  if (!pools.length) return null;
  pools.sort((a, b) => a.fraction - b.fraction);
  const selected = selectQuotaPool(pools, selection);
  return {
    available: true,
    selected,
    pools,
    lowQuota: Boolean(selected && selected.fraction < 0.25),
    resetTriggered: false,
    source,
    updatedAt,
    stale,
    selection
  };
}

/**
 * @param {Record<string, import('./types.d.ts').TelemetryQuotaEntry> | undefined} quotaObj
 * @param {number} now
 * @param {import('./types.d.ts').SupportedLang} language
 * @param {(resetTime: string, now?: number, language?: string) => string | null} formatCountdown
 * @param {string | null} [selection]
 * @param {number | null} [updatedAt]
 * @returns {import('./types.d.ts').QuotaInfo}
 */
function parseTelemetryQuota(quotaObj, now, language, formatCountdown, selection = null, updatedAt = null) {
  if (!quotaObj || typeof quotaObj !== 'object') {
    return {
      available: false,
      selected: null,
      pools: [],
      lowQuota: false,
      resetTriggered: false,
      source: null,
      updatedAt: null,
      stale: false,
      selection
    };
  }

  /** @type {import('./types.d.ts').QuotaPoolInfo[]} */
  const pools = [];
  for (const [rawId, entry] of Object.entries(quotaObj)) {
    if (!entry || entry.disabled) continue;
    if (typeof entry.remaining_fraction !== 'number' || !Number.isFinite(entry.remaining_fraction)) continue;
    const id = TELEMETRY_BUCKET_TO_ID.get(rawId) || rawId;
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
    return {
      available: false,
      selected: null,
      pools: [],
      lowQuota: false,
      resetTriggered: false,
      source: null,
      updatedAt: null,
      stale: false,
      selection
    };
  }

  pools.sort((a, b) => a.fraction - b.fraction);
  const selected = selectQuotaPool(pools, selection);
  return {
    available: true,
    selected,
    pools,
    lowQuota: Boolean(selected && selected.fraction < 0.25),
    resetTriggered: false,
    source: 'telemetry',
    updatedAt,
    stale: false,
    selection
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

  let pct = limit > 0 ? Math.max(0, Math.min(100, (used / limit) * 100)) : null;
  if (typeof cw.used_percentage === 'number' && Number.isFinite(cw.used_percentage)) {
    pct = Math.max(0, Math.min(100, cw.used_percentage));
  }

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
    percent: pct === null ? 0 : Math.round(pct),
    usedText: compactTokens(used),
    limitText: limit > 0 ? compactTokens(limit) : '?',
    cacheHitPct,
    conversationId: telemetry?.conversation_id || telemetry?.session_id || null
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
  const defaultPaths = getPaths();
  const paths = { ...defaultPaths, ...options.paths };
  if (options.paths?.runtimeDir && options.paths.runtimeDir !== defaultPaths.runtimeDir &&
      (!options.paths.routineGreetingsPath || options.paths.routineGreetingsPath === defaultPaths.routineGreetingsPath)) {
    paths.routineGreetingsPath = join(options.paths.runtimeDir, 'routine-greetings.json');
  }
  if (options.paths?.runtimeDir && options.paths.runtimeDir !== defaultPaths.runtimeDir &&
      (!options.paths.quotaSnapshotPath || options.paths.quotaSnapshotPath === defaultPaths.quotaSnapshotPath)) {
    paths.quotaSnapshotPath = join(options.paths.runtimeDir, 'quota-snapshot.json');
  }
  if (options.paths?.runtimeDir && options.paths.runtimeDir !== defaultPaths.runtimeDir &&
      (!options.paths.hookHintPath || options.paths.hookHintPath === defaultPaths.hookHintPath)) {
    paths.hookHintPath = join(options.paths.runtimeDir, 'tui-hook-hint.json');
  }
  if (options.paths?.runtimeDir && options.paths.runtimeDir !== defaultPaths.runtimeDir &&
      (!options.paths.skinPacksDir || options.paths.skinPacksDir === defaultPaths.skinPacksDir)) {
    paths.skinPacksDir = join(paths.runtimeDir, 'packs', 'skins');
  }
  const skinPacks = discoverSkins(paths);
  const availableSkins = [{ id: 'default', name: 'Default' }, ...[...skinPacks.values()].map(({ id, name, names }) => ({ id, name, ...(names && { names }) }))];
  /** @param {string} rel @returns {string} */
  const pluginUrl = rel => pathToFileURL(join(paths.pluginDir, rel)).href;

  const [
    routineModule,
    { leasedWork, isWorkRecovering: pluginIsWorkRecovering, workPoseMs: pluginWorkPoseMs },
    { readHookState, claimRoutineGreeting },
    { createClipPlayback, createHookOneShots, createIdleCycle, createSleepEdges, oneShotMs, quietPeriod: pluginQuietPeriod, clipTimeoutMs: pluginClipTimeoutMs },
    { bubbleDurationMs: interactionBubbleDurationMs, createEventBubbles, createDailyGreeting, createPetPokes, createSleepTaps, createToyPlay, isWorking, isPetting, toyCooldownMs, toyKinds },
    { createQuotePicker, mergeLocalizedQuotes, mergeQuotes },
    { createContextSource },
    { quotaEntries, quotaPool, quotaRefreshIntervalMs, isQuotaSelection, freshQuota },
    { fetchAgyQuota },
    quoteThrottleMod
  ] = await /** @type {Promise<[
    import('./types.d.ts').PluginRoutineModule,
    import('./types.d.ts').PluginPoseSchedulerModule,
    import('./types.d.ts').PluginRuntimePathsModule,
    import('./types.d.ts').PluginIdleModule,
    import('./types.d.ts').PluginInteractionsModule,
    import('./types.d.ts').PluginQuotesModule,
    import('./types.d.ts').PluginContextModule,
    import('./types.d.ts').PluginQuotaModule,
    import('./types.d.ts').PluginQuotaClientModule,
    import('./types.d.ts').PluginQuoteThrottleModule
  ]>} */ (Promise.all([
    import(pluginUrl('scripts/routine.mjs')),
    import(pluginUrl('scripts/pose-scheduler.mjs')),
    import(pluginUrl('scripts/runtime-paths.mjs')),
    import(pluginUrl('sidecars/gemini_chan/idle.mjs')),
    import(pluginUrl('sidecars/gemini_chan/interactions.mjs')),
    import(pluginUrl('sidecars/gemini_chan/quotes.mjs')),
    import(pluginUrl('sidecars/gemini_chan/context.mjs')),
    import(pluginUrl('sidecars/gemini_chan/quota.mjs')),
    import(pluginUrl('sidecars/gemini_chan/quota-client.mjs')),
    import(pluginUrl('desktop/quote-throttle.mjs')).catch(() => ({}))
  ]));

  /** @param {unknown} duration @returns {number} */
  function resolveBubbleDuration(duration) {
    return typeof duration === 'number' && Number.isFinite(duration) && duration > 0
      ? duration
      : DEFAULT_BUBBLE_DURATION_MS;
  }
  const bubbleDurationMs = resolveBubbleDuration(quoteThrottleMod?.bubbleDurationMs ?? interactionBubbleDurationMs);

  /** @param {import('./types.d.ts').BubbleState | null | undefined} bubble @param {number} now */
  function isBubbleExpired(bubble, now) {
    return !bubble || !Number.isFinite(bubble.expiresAt) || bubble.expiresAt <= now;
  }

  const actions = loadActions(paths.pluginDir);
  const actionsById = new Map(actions.map(action => [action.id, action]));
  const pinnableActions = actions.filter(action => action.oneShot !== true);
  const actionIds = actions.map(action => action.id);
  const availableActionIds = new Set(actionIds);

  const koQuotesPath = fileURLToPath(new URL('./quotes-ko.json', import.meta.url));
  const builtInQuotes = /** @type {Partial<import('./types.d.ts').QuoteBook>} */ (readJson(join(paths.pluginDir, 'sidecars/gemini_chan/quotes.json')) || { states: {}, ambient: [] });
  const localizedQuotes = {
    ko: /** @type {import('./types.d.ts').KoQuoteFile} */ (readJson(koQuotesPath) || { states: {}, ambient: [], pout: {}, workPoke: {}, system: {} }),
    zh: /** @type {Partial<import('./types.d.ts').QuoteBook>} */ (readJson(join(paths.pluginDir, 'sidecars/gemini_chan/quotes-zh.json')) || { states: {}, ambient: [] }),
    'zh-TW': /** @type {Partial<import('./types.d.ts').QuoteBook>} */ (readJson(join(paths.pluginDir, 'sidecars/gemini_chan/quotes-zh-TW.json')) || { states: {}, ambient: [] }),
    ja: /** @type {Partial<import('./types.d.ts').QuoteBook>} */ (readJson(join(paths.pluginDir, 'sidecars/gemini_chan/quotes-ja.json')) || { states: {}, ambient: [] })
  };

  const savedConfig = /** @type {Partial<import('./types.d.ts').TuiConfig>} */ (readJson(paths.tuiConfigPath) || {});
  const initialRenderer = normalizeRenderer(options.renderer)
    || normalizeRenderer(savedConfig.renderer)
    || detectDefaultRenderer();
  const hasSavedLang = typeof savedConfig.language === 'string' && savedConfig.language.length > 0;
  const isLegacyEnDefault = !savedConfig.configVersion && savedConfig.language === 'en';
  const rawInitialLang = options.language || (!isLegacyEnDefault && hasSavedLang ? savedConfig.language : DEFAULT_LANG);
  const initialLanguage = normalizeLanguage(rawInitialLang);
  const hasExplicitName = options.playerName !== undefined;
  const savedPlayerName = sanitizePlayerName(savedConfig.playerName ?? '');
  const initialPlayerName = hasExplicitName ? sanitizePlayerName(options.playerName) : savedPlayerName;

  let persistedScale = normalizeScale(savedConfig.scale);
  let persistedSkin = isSkinSelection(savedConfig.skin) ? /** @type {string} */ (savedConfig.skin) : 'auto';
  /** @type {import('./types.d.ts').TuiConfig} */
  const config = {
    configVersion: 2,
    skin: isSkinSelection(options.skin) ? /** @type {string} */ (options.skin) : persistedSkin,
    renderer: initialRenderer,
    transitionMode: options.transitionMode === 'immediate' ? 'immediate' : 'loop-end',
    scale: options.scale === undefined ? persistedScale : normalizeScale(options.scale),
    language: initialLanguage,
    playerName: initialPlayerName,
    petCount: typeof savedConfig.petCount === 'number' && Number.isSafeInteger(savedConfig.petCount) && savedConfig.petCount >= 0 ? savedConfig.petCount : 0,
    showBubble: typeof savedConfig.showBubble === 'boolean' ? savedConfig.showBubble : true,
    quietBubbles: typeof savedConfig.quietBubbles === 'boolean' ? savedConfig.quietBubbles : true,
    autoMode: typeof savedConfig.autoMode === 'boolean' ? savedConfig.autoMode : true,
    pinned: typeof savedConfig.pinned === 'string' && actionsById.has(savedConfig.pinned) ? savedConfig.pinned : null,
    quotaSelection: isQuotaSelection(savedConfig.quotaSelection) ? savedConfig.quotaSelection : null
  };

  /** @type {ReturnType<typeof setTimeout> | null} */
  let persistTimer = null;

  function persistConfig() {
    if (persistTimer) {
      clearTimeout(persistTimer);
      persistTimer = null;
    }
    try {
      const { transitionMode: _transitionMode, ...persisted } = config;
      writeJsonAtomic(paths.tuiConfigPath, { ...savedConfig, ...persisted, scale: persistedScale, skin: persistedSkin });
    } catch {
      // Never crash the TUI on transient disk errors.
    }
  }

  /** @param {number} [delayMs] */
  function schedulePersist(delayMs = 500) {
    if (persistTimer) clearTimeout(persistTimer);
    persistTimer = setTimeout(() => {
      persistTimer = null;
      persistConfig();
    }, delayMs);
    persistTimer.unref?.();
  }

  function flushPersist() {
    if (persistTimer) persistConfig();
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
    'zh-TW': createQuotePicker(quoteBooks['zh-TW']),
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
        'zh-TW': createQuotePicker(quoteBooks['zh-TW']),
        ja: createQuotePicker(quoteBooks.ja)
      };
    }
  }

  /** @type {Map<string, string>} */
  const lastSystemQuotes = new Map();
  /** @type {Map<string, string>} */
  const lastToyQuotes = new Map();
  /** @type {Map<string, string>} */
  const lastDragQuotes = new Map();

  /** @param {'grabbedIdle' | 'grabbedWork' | 'grabbedSleeping' | 'dropped' | 'droppedSleeping'} kind @returns {string} */
  function pickDragQuote(kind) {
    let fallback = kind;
    if (kind === 'grabbedSleeping') fallback = 'grabbedIdle';
    else if (kind === 'droppedSleeping') fallback = 'dropped';
    if (config.language !== 'ko') return t(config.language, `tui.drag.${fallback}`);
    const drag = localizedQuotes.ko.drag;
    let pool = drag?.dropped;
    if (kind === 'grabbedIdle') pool = drag?.grabbed?.idle;
    else if (kind === 'grabbedWork') pool = drag?.grabbed?.work;
    else if (kind === 'grabbedSleeping') pool = drag?.grabbed?.sleeping?.length ? drag.grabbed.sleeping : drag?.grabbed?.idle;
    else if (kind === 'droppedSleeping') pool = drag?.droppedSleeping?.length ? drag.droppedSleeping : drag?.dropped;
    if (!pool?.length) return t('ko', `tui.drag.${fallback}`);
    const candidates = pool.length > 1 ? pool.filter(line => line !== lastDragQuotes.get(kind)) : pool;
    const chosen = candidates[Math.floor(Math.random() * candidates.length)];
    lastDragQuotes.set(kind, chosen);
    return formatPlayerDialogue(chosen, config.playerName);
  }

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

  /** @param {'feather' | 'yarn' | 'selectFeather' | 'selectYarn' | 'putAway' | 'busy'} key @returns {string} */
  function pickToyQuote(key) {
    const pool = localizedQuotes.ko?.toy?.[key];
    if (!Array.isArray(pool) || pool.length === 0) return '';
    const prev = lastToyQuotes.get(key);
    const candidates = pool.length > 1 ? pool.filter(line => line !== prev) : pool;
    const chosen = (candidates.length ? candidates : pool)[Math.floor(Math.random() * (candidates.length || pool.length))];
    lastToyQuotes.set(key, chosen);
    return formatPlayerDialogue(chosen, config.playerName);
  }

  /** @type {Map<string, string>} */
  const lastTimeQuotes = new Map();
  /** @param {string} key @param {string[] | undefined} pool */
  function pickTimePool(key, pool) {
    if (!pool?.length) return '';
    const available = pool.filter(line => line !== lastTimeQuotes.get(key));
    const choices = available.length ? available : pool;
    const chosen = choices[Math.floor(Math.random() * choices.length)];
    lastTimeQuotes.set(key, chosen);
    return formatPlayerDialogue(chosen, config.playerName);
  }
  /** @param {'doze' | 'wakeNap' | 'wakeDoze' | 'startledWork'} kind @param {number} [now] */
  function pickSleepQuote(kind, now = Date.now()) {
    void now;
    const sleep = localizedQuotes.ko.sleep;
    const pools = { doze: sleep?.doze, wakeNap: sleep?.wake?.nap, wakeDoze: sleep?.wake?.doze, startledWork: sleep?.startledWork };
    return pickTimePool(kind, pools[kind]);
  }
  /** @param {number} now */
  function pickIdleTimeQuote(now) {
    const slot = getIdleTimeSlot(now);
    return pickTimePool(`idle:${slot}`, localizedQuotes.ko.idleByTime?.[slot]);
  }
  /** @param {string} id */
  function hasCustomKoState(id) {
    const pool = customQuotes?.languages?.ko?.states?.[id];
    return Array.isArray(pool) && pool.length > 0;
  }
  /** @param {string} pose @param {string} source */
  function isStopCompletionPose(pose, source) {
    return source === 'hook-oneshot' && (pose === 'proud' || pose === 'spin');
  }
  /** @param {string} pose */
  function pickWorkDoneQuote(pose) {
    const pool = pose === 'proud' || pose === 'spin' ? localizedQuotes.ko.workDone?.[pose] : undefined;
    return pickTimePool(`workDone:${pose}`, pool);
  }
  /** @param {string} actionId @param {boolean} [allowAmbient] @param {number} [now] @param {boolean} [workDone] @returns {string} */
  function pickQuote(actionId, allowAmbient = false, now = Date.now(), workDone = false) {
    reloadQuotesIfChanged();
    const picker = pickers[config.language] || pickers.en;
    if (config.language === 'ko') {
      const customPool = customQuotes?.languages?.ko?.states?.[actionId];
      if (customPool?.length) return pickTimePool(`custom:${actionId}`, customPool);
      if (workDone) {
        const text = pickWorkDoneQuote(actionId);
        if (text) return text;
      }
      if (actionId === 'sleeping' && getSleepVariant(now) === 'doze' && !hasCustomKoState('sleeping')) {
        const text = pickSleepQuote('doze', now);
        if (text) return text;
      }
      if (actionId === 'idle' && !hasCustomKoState('idle') && Math.random() < 0.4) {
        const text = pickIdleTimeQuote(now);
        if (text) return text;
      }
      const raw = picker(actionId, allowAmbient) || picker('idle', true) || '';
      return formatPlayerDialogue(raw, config.playerName);
    }
    return picker(actionId, allowAmbient) || actionsById.get(actionId)?.label || actionId;
  }

  const randomFn = typeof options.random === 'function' ? options.random : () => Math.random();
  const isWorkRecovering = pluginIsWorkRecovering
    ?? ((hook, now = Date.now()) => Boolean(typeof hook?.recoveryUntil === 'number' && hook.recoveryUntil > now && !(typeof hook?.errorUntil === 'number' && hook.errorUntil > now)));
  let edgeDocked = Boolean(options.initialEdgeDocked);
  const idleCycle = options.edgePeekMode === 'docked-only'
    ? createDockedIdleCycle(filterIdleAmbientActions(actions), randomFn, { isEdgeDocked: () => edgeDocked, quietPeriod: pluginQuietPeriod, oneShotMs, clipTimeoutMs: pluginClipTimeoutMs, routineModule })
    : createIdleCycle(filterIdleAmbientActions(actions), randomFn);
  const schedulePose = createFastPoseScheduler({
    minPoseDwellMs: options.minPoseDwellMs ?? 0,
    workToIdleHoldMs: options.workToIdleHoldMs ?? 0,
    workPoseMs: typeof pluginWorkPoseMs === 'number' ? pluginWorkPoseMs : 5000
  });
  const tokenReward = createTokenReward();
  const hookOneShots = createHookOneShots();
  const sleepEdges = createSleepEdges();
  const clips = createClipPlayback();
  const claimGreeting = options.claimGreeting ?? ((day, scene) => claimRoutineGreeting('desktop', day, scene, paths.routineGreetingsPath));
  const eventBubbles = createEventBubbles(randomFn, createDailyGreeting(claimGreeting));
  const sleepTaps = createSleepTaps();
  const petPokes = wrapPetPokes(createPetPokes(randomFn), localizedQuotes.ko, () => config.playerName, randomFn);
  const toy = createToyPlay(randomFn);
  const contextSource = createContextSource({ pollMs: 1200 });
  const quotaPoller = createQuotaPoller({
    fetchQuota: options.fetchQuota ?? (options.enableQuotaPolling ? () => fetchAgyQuota() : null),
    freshQuota,
    refreshIntervalMs: options.quotaPollIntervalMs ?? quotaRefreshIntervalMs,
    enabled: options.enableQuotaPolling === true,
    onUpdate: options.onQuotaUpdate
  });
  quotaPoller.start();

  /** @type {string | null} */
  let hookFp = null;
  /** @type {import('./types.d.ts').HookSessionState | null} */
  let hookState = null;
  /** @type {string | null} */
  let telemetryFp = null;
  /** @type {import('./types.d.ts').TelemetryPayload | null} */
  let telemetry = null;
  /** @type {import('./types.d.ts').HookHintFile | null} */
  let hintFile = null;
  /** @type {string | null} */
  let hintFp = null;
  /** @type {import('./types.d.ts').HookHintConversation | null} */
  let activeHint = null;
  const detectPresence = options.presenceDetector ?? createAntigravityDetector();
  const monitorBackground = options.backgroundTaskMonitor ?? createBackgroundTaskMonitor();
  let antigravityRunning = false;
  let backgroundTasksActive = false;
  /** @type {import('./types.d.ts').VisibilityOverride} */
  let visibilityOverride = options.alwaysShow ? 'shown' : 'auto';
  const isCharacterVisible = () => visibilityOverride === 'shown' || (visibilityOverride === 'auto' && antigravityRunning);
  /** @param {number} now */
  function resolveActiveHookWork(now) {
    const work = leasedWork(hookState, now);
    if (backgroundTasksActive) return 'running';
    if (!work || isTelemetryCancellingHookWork(hookState, telemetry)) return null;
    if (activeHint && activeHint.updatedAt >= (hookState?.updatedAt ?? 0) - 2000 && activeHint.phase && Object.hasOwn(WORK_POOLS, activeHint.phase)) return activeHint.phase;
    return work;
  }
  /** @type {string | null} */
  let quotaSnapshotFp = null;
  /** @type {import('./types.d.ts').QuotaSnapshotFile | null} */
  let quotaSnapshot = null;

  let lastActivity = Date.now();
  /** @type {string | null} */
  let lastHookEventId = null;
  /** @type {string | null} */
  let lastStopHookEventId = null;
  /** @type {Map<string, number>} */
  const prevPoolPercents = new Map();
  let resetUntil = 0;
  /** @type {{ id: string; until: number; onceClip?: boolean; token?: number } | null} */
  let manualOneShot = null;
  /** @type {{ id: string; token: number } | null} */
  let manualHold = null;
  let grabLastBubbleAt = 0;
  let grabWasWorking = false;
  let grabWasSleeping = false;
  /** @returns {'grabbedSleeping' | 'grabbedWork' | 'grabbedIdle'} */
  function currentGrabKind() {
    if (grabWasSleeping) return 'grabbedSleeping';
    return grabWasWorking ? 'grabbedWork' : 'grabbedIdle';
  }
  let manualOneShotSeq = 0;
  let activeOneShotToken = '';
  /** @type {import('./types.d.ts').BubbleState | null} */
  let manualBubble = null;
  /** @type {import('./types.d.ts').BubbleState | null} */
  let eventBubble = null;
  /** @type {import('./types.d.ts').PoseBubbleState | null} */
  let poseBubble = null;
  /** @type {{ pose: string, until: number } | null} */
  let poppedPoseBubble = null;
  let showHelp = false;

  // Frame animation cursor
  let currentPose = 'idle';
  let activeSkinId = 'default';
  let lastTickNow = Date.now();
  /** @param {import('./types.d.ts').ActionDef | undefined} action */
  function skinFrames(action) { return resolveActionFrames(action, paths, { skinPack: skinPacks.get(activeSkinId) }); }
  let currentFrameInfo = skinFrames(actionsById.get('idle'));
  let frameIndex = 0;
  let lastFrameAdvance = Date.now();
  let poseStartedAt = lastFrameAdvance;
  let hasTicked = false;
  let forceImmediateTransition = false;
  let currentSource = 'idle';
  let currentToken = '';
  /** @type {{ key: string, started: boolean, expiresAt: number } | null} */
  let latchedError = null;
  /** @type {{ started: boolean; expiresAt: number } | null} */
  let pendingSleepStartle = null;
  let immediateSleepStartleUntil = 0;
  /** @type {{ id: string; token: string; started: boolean; expiresAt: number } | null} */
  let pendingSleepEdge = null;
  let sleepEdgeSequence = 0;
  /** @type {{ state: string, token: string, started: boolean, expiresAt: number } | null} */
  let latchedHookOneShot = null;
  /** @type {{ started: boolean, expiresAt: number } | null} */
  let pendingQuotaReset = null;
  /** @type {{ started: boolean, expiresAt: number } | null} */
  let pendingTokenReward = null;
  let immediateTokenRewardPending = false;
  let immediateTokenRewardUntil = 0;
  /** @type {Map<string, number>} */
  const consumedErrorKeys = new Map();
  /** @type {Map<string, number>} */
  const consumedHookKeys = new Map();
  /** @type {string | null} */
  let pendingPose = null;
  /** @type {string[]} */
  let pendingFramePaths = [];
  /** @type {string | null} */
  let pendingFrameKey = null;
  /** @type {import('./types.d.ts').PokeReaction | null} */
  let manualPoke = null;
  /** @type {{ action: string; token: string; until: number } | null} */
  let activeToyBurst = null;
  let toyCooldownUntil = 0;
  let lastImmediateSource = 'idle';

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
   * @param {{ allowAmbient?: boolean, workDone?: boolean }} [opts]
   */
  function refreshPoseBubble(pose, now, { allowAmbient = false, workDone = false } = {}) {
    poseBubble = {
      id: pose,
      workDone,
      text: pickQuote(pose, allowAmbient, now, workDone),
      sleepVariant: pose === 'sleeping' ? getSleepVariant(now) : undefined,
      style: actionsById.get(pose)?.bubbleStyle || 'speech',
      updatedAt: now,
      nextRefreshAt: now + nextPoseRefreshDelay()
    };
  }

  if (config.language === 'ko') {
    refreshPoseBubble(currentPose, lastFrameAdvance, { allowAmbient: false });
  }

  /** @param {import('./types.d.ts').HookSessionState | null} hook */
  function maybeRefreshQuotaOnStop(hook) {
    if (hook?.event !== 'Stop') return;
    const stopKey = hook.eventId || (typeof hook.updatedAt === 'number' ? `stop:${hook.updatedAt}` : null);
    if (stopKey && stopKey !== lastStopHookEventId) {
      lastStopHookEventId = stopKey;
      void quotaPoller.refresh();
    }
  }

  /** @param {number} now */
  function refreshFiles(now) {
    const nextHookFp = statFingerprint(paths.hookStatePath);
    if (nextHookFp !== hookFp) {
      hookFp = nextHookFp;
      const telConv = telemetry?.conversation_id || telemetry?.session_id;
      const mismatchedIdle = typeof telemetry?.agent_state === 'string' && EXPLICIT_IDLE_TELEMETRY_STATES.has(telemetry.agent_state.trim().toLowerCase()) && hookState?.conversationId && telConv && hookState.conversationId !== telConv;
      const convHint = mismatchedIdle ? hookState?.conversationId : telConv;
      hookState = readHookState(paths.hookStatePath, join(paths.runtimeDir, 'active-conversation.json'), now, convHint || undefined);
      if (hookState?.eventId && hookState.eventId !== lastHookEventId) {
        lastHookEventId = hookState.eventId;
        lastActivity = Math.max(lastActivity, hookState.updatedAt || now);
      }
      maybeRefreshQuotaOnStop(hookState);
    }

    const nextSnapshotFp = paths.quotaSnapshotPath ? statFingerprint(paths.quotaSnapshotPath) : '';
    if (nextSnapshotFp !== quotaSnapshotFp) {
      quotaSnapshotFp = nextSnapshotFp;
      quotaSnapshot = /** @type {import('./types.d.ts').QuotaSnapshotFile | null} */ (
        paths.quotaSnapshotPath ? readJson(paths.quotaSnapshotPath) : null
      );
    }

    const nextTelFp = statFingerprint(paths.telemetryPath);
    if (nextTelFp !== telemetryFp) {
      telemetryFp = nextTelFp;
      telemetry = /** @type {import('./types.d.ts').TelemetryPayload | null} */ (readJson(paths.telemetryPath));
      if (telemetry?.updatedAt) {
        lastActivity = Math.max(lastActivity, telemetry.updatedAt);
      }
      // Re-resolve hook state for this conversation if hook file exists.
      const telConv = telemetry?.conversation_id || telemetry?.session_id;
      const mismatchedIdle = typeof telemetry?.agent_state === 'string' && EXPLICIT_IDLE_TELEMETRY_STATES.has(telemetry.agent_state.trim().toLowerCase()) && hookState?.conversationId && telConv && hookState.conversationId !== telConv;
      if (telConv && !mismatchedIdle) {
        hookState = readHookState(
          paths.hookStatePath,
          join(paths.runtimeDir, 'active-conversation.json'),
          now,
          telConv
        );
        maybeRefreshQuotaOnStop(hookState);
      }
    }
  }

  /** @param {number} now @returns {import('./types.d.ts').QuotaInfo} */
  function resolveQuotaInfo(now) {
    const agyCurrent = quotaPoller.getCurrent(now);
    const agyInfo = parsePluginQuota(
      agyCurrent.quota,
      'agy',
      agyCurrent.quotaUpdatedAt,
      agyCurrent.stale,
      now,
      config.language,
      formatCountdown,
      quotaEntries,
      quotaPool,
      config.quotaSelection ?? null
    );
    if (agyInfo) return agyInfo;

    if (quotaSnapshot?.quota) {
      const snapUpdatedAt = typeof quotaSnapshot.quotaUpdatedAt === 'number' ? quotaSnapshot.quotaUpdatedAt : null;
      const freshSnap = freshQuota(quotaSnapshot.quota, snapUpdatedAt, now);
      const snapStale = snapUpdatedAt !== null ? now - snapUpdatedAt >= quotaRefreshIntervalMs : false;
      const snapInfo = parsePluginQuota(
        freshSnap,
        'snapshot',
        snapUpdatedAt,
        snapStale,
        now,
        config.language,
        formatCountdown,
        quotaEntries,
        quotaPool,
        config.quotaSelection ?? null
      );
      if (snapInfo) return snapInfo;
    }

    return parseTelemetryQuota(
      telemetry?.quota,
      now,
      config.language,
      formatCountdown,
      config.quotaSelection ?? null,
      typeof telemetry?.updatedAt === 'number' ? telemetry.updatedAt : null
    );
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
    let resolvedText;
    if (text) resolvedText = config.language === 'ko' ? formatPlayerDialogue(text, config.playerName) : text;
    else resolvedText = pickQuote(id, false, now);
    manualBubble = {
      id,
      text: resolvedText,
      style: style || actionsById.get(id)?.bubbleStyle || 'speech',
      expiresAt: now + resolveBubbleDuration(duration)
    };
  }

  /** @returns {import('./types.d.ts').ContextInfo | null} */
  function resolveFallbackContext() {
    const convId = hookState?.conversationId || telemetry?.conversation_id || telemetry?.session_id;
    try {
      const selection = contextSource.select(convId, hookState);
      const ctx = contextSource.read(
        selection,
        hookState?.eventId ?? hookState?.updatedAt
      );
      if (!ctx?.available) return null;
      return {
        available: true,
        conversationId: ctx.conversationId || selection.id || null,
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

  /** @param {number} now @returns {string | null} */
  function resolveActiveTelemetryState(now) {
    const telState = resolveTelemetryState();
    if (!telState || !telemetry || typeof telemetry.updatedAt !== 'number' || !Number.isFinite(telemetry.updatedAt)) {
      return null;
    }
    return now - telemetry.updatedAt < 15_000 ? telState : null;
  }

  /**
   * @param {string | null} work
   * @param {string | null} telState
   * @returns {boolean}
   */
  function shouldFollowTask(work, telState) {
    return config.autoMode || (
      config.pinned === 'sleeping' && (Boolean(work) || Boolean(telState && telState !== 'error'))
    );
  }

  function clearPendingTokenReward() {
    pendingTokenReward = null;
    immediateTokenRewardPending = false;
    immediateTokenRewardUntil = 0;
  }

  /** @param {number} now */
  function clearToyBurst(now) {
    activeToyBurst = null;
    toy.resolve('busy', now);
  }

  /** @param {number} _now */
  function putAwayToy(_now) {
    toy.select(null);
    activeToyBurst = null;
    toyCooldownUntil = 0;
    if (currentSource === 'toy') forceImmediateTransition = true;
  }

  /** @param {number} now */
  function showTokenRewardBubble(now) {
    if (!config.showBubble) return;
    if (manualBubble && !isBubbleExpired(manualBubble, now)) return;
    eventBubble = {
      id: 'eat_tokens',
      text: pickQuote('eat_tokens', false, now),
      style: 'love',
      expiresAt: now + bubbleDurationMs
    };
  }

  /**
   * @param {number} now
   * @param {import('./types.d.ts').QuotaInfo} quotaInfo
   * @returns {{ pose: string, source: string, token?: string }}
   */
  function computeEffectivePose(now, quotaInfo) {
    if (manualHold) return { pose: manualHold.id, source: 'manual-hold', token: String(manualHold.token) };
    if (manualOneShot && manualOneShot.until > now) {
      return { pose: manualOneShot.id, source: 'manual-oneshot', token: manualOneShot.token === undefined ? undefined : String(manualOneShot.token) };
    }
    if (manualOneShot && manualOneShot.until <= now) {
      manualOneShot = null;
    }

    const activeWork = resolveActiveHookWork(now);
    const telState = resolveActiveTelemetryState(now);
    const followTask = shouldFollowTask(activeWork, telState);
    if (!followTask && config.pinned && actionsById.has(config.pinned)) {
      return { pose: config.pinned, source: 'pinned' };
    }

    const pokeReaction = petPokes.resolve(activeWork || currentPose, now);
    if (pokeReaction) {
      return { pose: pokeReaction.id, source: 'poke' };
    }

    if (typeof hookState?.errorUntil === 'number' && hookState.errorUntil > now) {
      clearPendingTokenReward();
      clearToyBurst(now);
      clips.cancel(now);
      return { pose: 'error', source: 'hook-error' };
    }

    if (immediateSleepStartleUntil > now) return { pose: 'error', source: 'sleep-startle' };

    if (activeWork) {
      // Preempt any previous turn's lingering one-shot clip immediately when new work starts.
      clearPendingTokenReward();
      clearToyBurst(now);
      clips.cancel(now);
      const recovering = isWorkRecovering(hookState, now);
      return { pose: schedulePose(activeWork, now, { work: activeWork, recovering }), source: 'hook-work' };
    }

    if (activeToyBurst) {
      if (activeToyBurst.until > now) {
        return { pose: activeToyBurst.action, source: 'toy', token: activeToyBurst.token };
      }
      toy.finish(activeToyBurst.token, now);
      toyCooldownUntil = Math.max(toyCooldownUntil, now + toyCooldownMs);
      activeToyBurst = null;
    }

    const hookOneShot = hookOneShots.resolve(hookState, now);
    if (hookOneShot && hookOneShot.state !== 'idle') {
      const clip = clips.resolve({ key: `hook:${hookOneShot.token}`, state: hookOneShot.state }, now);
      if (clip) {
        return { pose: clip.state, source: 'hook-oneshot', token: hookOneShot.token };
      }
    }

    if (immediateTokenRewardPending) {
      immediateTokenRewardPending = false;
      const frames = skinFrames(actionsById.get('eat_tokens'));
      const duration = Math.max(oneShotMs, frames.paths.length * frames.frameMs + 500);
      immediateTokenRewardUntil = now + duration;
    }
    if (immediateTokenRewardUntil > now) {
      return { pose: 'eat_tokens', source: 'token-reward' };
    }

    if (telState) {
      clearToyBurst(now);
      return { pose: schedulePose(telState, now, { work: telState === 'error' ? null : telState }), source: 'telemetry' };
    }

    if (resetUntil > now) {
      return { pose: schedulePose('reset_hype', now, { immediate: true }), source: 'quota-reset' };
    }

    const idleCandidate = idleCycle(now, lastActivity, !toy.kind, quotaInfo.lowQuota, { routine: routineModule.evaluateRoutine(new Date(now)), quotaTier: quotaInfo.tier });
    return { pose: schedulePose(idleCandidate, now, { work: null }), source: 'idle' };
  }

  /**
   * Advance the loop-boundary scheduler. Event observations are latched before
   * completing the current clip, so a short event survives the wait.
   * @param {number} now
   * @param {import('./types.d.ts').QuotaInfo} quotaInfo
   */
  function advanceLoopPose(now, quotaInfo) {
    const work = resolveActiveHookWork(now);
    const tel = resolveActiveTelemetryState(now);
    const followTask = shouldFollowTask(work, tel);
    const recovering = Boolean(work && isWorkRecovering(hookState, now));
    for (const [key, expiry] of consumedErrorKeys) if (expiry <= now) consumedErrorKeys.delete(key);
    for (const [key, expiry] of consumedHookKeys) if (expiry <= now) consumedHookKeys.delete(key);
    if (latchedError && !latchedError.started && latchedError.expiresAt <= now) {
      consumedErrorKeys.set(latchedError.key, Math.max(now + 60_000, hookState?.errorUntil || 0));
      latchedError = null;
    }
    if (latchedHookOneShot && !latchedHookOneShot.started && latchedHookOneShot.expiresAt <= now) {
      consumedHookKeys.set(latchedHookOneShot.token, now + 60_000);
      hookOneShots.finish(latchedHookOneShot.token);
      latchedHookOneShot = null;
    }
    if (pendingSleepStartle && !pendingSleepStartle.started && pendingSleepStartle.expiresAt <= now) pendingSleepStartle = null;
    if (pendingQuotaReset && !pendingQuotaReset.started && pendingQuotaReset.expiresAt <= now) pendingQuotaReset = null;
    if (pendingTokenReward && !pendingTokenReward.started && pendingTokenReward.expiresAt <= now) pendingTokenReward = null;
    if (typeof hookState?.errorUntil === 'number' && hookState.errorUntil > now) {
      const key = hookState.eventId || `err:${hookState.errorUntil}`;
      if (!consumedErrorKeys.has(key) && latchedError?.key !== key && !latchedError?.started) {
        latchedError = { key, started: false, expiresAt: now + LATCH_TTL_MS };
      }
    }
    if (work && latchedHookOneShot && !latchedHookOneShot.started) {
      hookOneShots.finish(latchedHookOneShot.token);
      consumedHookKeys.set(latchedHookOneShot.token, now + 60_000);
      latchedHookOneShot = null;
    } else if (!work) {
      const offered = hookOneShots.resolve(hookState, now);
      if (offered?.token && offered.state !== 'idle' && !consumedHookKeys.has(offered.token) &&
          !latchedHookOneShot?.started && latchedHookOneShot?.token !== offered.token) {
        latchedHookOneShot = { state: offered.state, token: offered.token, started: false, expiresAt: now + LATCH_TTL_MS };
      }
    }
    if (work && pendingTokenReward && !pendingTokenReward.started) {
      pendingTokenReward = null;
    }
    if (work || latchedError || tel) {
      clearToyBurst(now);
    }

    const elapsed = now - lastFrameAdvance;
    const count = currentFrameInfo.paths.length;
    const steps = hasTicked && count > 1 && elapsed >= currentFrameInfo.frameMs
      ? Math.max(1, Math.floor(elapsed / currentFrameInfo.frameMs)) : 0;
    const nextIndex = frameIndex + steps;
    const loopCompleted = hasTicked && (count > 1 ? nextIndex >= count : count === 0 || now - poseStartedAt >= Math.max(currentFrameInfo.frameMs, 450));
    if (loopCompleted) {
      if (currentSource === 'manual-oneshot' && String(manualOneShot?.token) === currentToken) manualOneShot = null;
      if (currentSource === 'poke' && currentToken) {
        petPokes.finish(currentToken);
        if (manualPoke?.token === currentToken) manualPoke = null;
      }
      if (currentSource === 'toy' && currentToken) {
        toy.finish(currentToken, now);
        toyCooldownUntil = Math.max(toyCooldownUntil, now + toyCooldownMs);
        if (activeToyBurst?.token === currentToken) activeToyBurst = null;
      }
      if (currentSource === 'hook-oneshot' && currentToken) {
        hookOneShots.finish(currentToken);
        consumedHookKeys.set(currentToken, now + 60_000);
        clips.cancel(now);
        if (latchedHookOneShot?.token === currentToken) latchedHookOneShot = null;
      }
      if (currentSource === 'hook-error' && latchedError?.started) {
        consumedErrorKeys.set(latchedError.key, now + 60_000);
        latchedError = null;
      }
      if (currentSource === 'sleep-startle') pendingSleepStartle = null;
      if (currentSource === 'sleep-edge') pendingSleepEdge = null;
      if (currentSource === 'token-reward' && pendingTokenReward?.started) pendingTokenReward = null;
      if (currentSource === 'quota-reset' && pendingQuotaReset?.started) pendingQuotaReset = null;
      if (currentSource === 'idle' && idleCycle.clipKey?.(currentPose) !== undefined) idleCycle.finish?.(currentPose, now);
    }
    if (manualOneShot && manualOneShot.until <= now && currentSource !== 'manual-oneshot') manualOneShot = null;
    if (manualPoke && manualPoke.until !== undefined && manualPoke.until <= now && currentSource !== 'poke') manualPoke = null;
    if (activeToyBurst && activeToyBurst.until <= now && currentSource !== 'toy') activeToyBurst = null;

    /** @type {{pose: string, source: string, token?: string} | null} */
    let manual = null;
    if (manualHold) manual = { pose: manualHold.id, source: 'manual-hold', token: String(manualHold.token) };
    else if (manualOneShot) manual = { pose: manualOneShot.id, source: 'manual-oneshot', token: String(manualOneShot.token) };
    else if (manualPoke) manual = { pose: manualPoke.id, source: 'poke', token: manualPoke.token };
    else if (activeToyBurst) manual = { pose: activeToyBurst.action, source: 'toy', token: activeToyBurst.token };
    else if (!followTask && config.pinned && actionsById.has(config.pinned)) manual = { pose: config.pinned, source: 'pinned' };

    if (!manual && !latchedError && !pendingSleepStartle && currentPose === 'sleeping' && followTask && (work || (tel && tel !== 'error'))) {
      pendingSleepStartle = { started: false, expiresAt: now + LATCH_TTL_MS };
      forceImmediateTransition = true;
    }
    if (currentSource === 'hook-work' && !work && isTelemetryCancellingHookWork(hookState, telemetry)) {
      forceImmediateTransition = true;
    }
    const canCommit = !hasTicked || loopCompleted || forceImmediateTransition;
    /** @param {boolean} commit @returns {{pose: string, source: string, token?: string}} */
    function autoTarget(commit) {
      if (latchedError) return { pose: 'error', source: 'hook-error', token: latchedError.key };
      if (pendingSleepStartle) return { pose: 'error', source: 'sleep-startle' };
      if (work) {
        return {
          pose: commit ? schedulePose(work, now, { work, recovering }) : schedulePose.peek(work, now, { work, recovering }),
          source: 'hook-work'
        };
      }
      if (latchedHookOneShot) return { pose: latchedHookOneShot.state, source: 'hook-oneshot', token: latchedHookOneShot.token };
      if (pendingTokenReward) return { pose: 'eat_tokens', source: 'token-reward' };
      if (tel) {
        const opts = { work: tel === 'error' ? null : tel };
        return { pose: commit ? schedulePose(tel, now, opts) : schedulePose.peek(tel, now, opts), source: 'telemetry' };
      }
      if (pendingQuotaReset) return { pose: 'reset_hype', source: 'quota-reset' };
      const candidate = idleCycle(now, lastActivity, !toy.kind, quotaInfo.lowQuota, { routine: routineModule.evaluateRoutine(new Date(now)), quotaTier: quotaInfo.tier });
      return { pose: commit ? schedulePose(candidate, now, { work: null }) : schedulePose.peek(candidate, now, { work: null }), source: 'idle' };
    }
    const interruptSleepEdge = Boolean(work || tel || latchedError || manual || recovering || latchedHookOneShot || pendingQuotaReset || pendingSleepStartle || pendingTokenReward || !config.autoMode);
    if (interruptSleepEdge && pendingSleepEdge) {
      pendingSleepEdge = null;
      if (currentSource === 'sleep-edge') forceImmediateTransition = true;
    }
    // Started specials finish their current cycle even when a new automatic target arrives.
    const playingSpecial = !loopCompleted && ['manual-hold', 'manual-oneshot', 'poke', 'toy', 'hook-oneshot', 'hook-error', 'sleep-startle', 'sleep-edge', 'token-reward', 'quota-reset'].includes(currentSource);
    if (!playingSpecial) applyActiveSkin(now);
    let target = manual || autoTarget(canCommit && !playingSpecial);
    const edge = sleepEdges(target.pose, {
      routine: routineModule.evaluateRoutine(new Date(now)), hasActiveWork: Boolean(work || tel), availableActionIds,
      eligible: !interruptSleepEdge && target.source === 'idle' && ['idle', 'low_quota', 'sleeping'].includes(target.pose)
    });
    if (edge && actionsById.has(edge) && !pendingSleepEdge) {
      pendingSleepEdge = { id: edge, token: `sleep-edge:${++sleepEdgeSequence}`, started: false, expiresAt: now + LATCH_TTL_MS };
    }
    if (pendingSleepEdge && !interruptSleepEdge) target = { pose: pendingSleepEdge.id, source: 'sleep-edge', token: pendingSleepEdge.token };
    const manualChanged = Boolean(manual && (manual.pose !== currentPose || manual.source !== currentSource || (manual.token && manual.token !== currentToken)));
    const commit = manualChanged || ((canCommit || forceImmediateTransition) && (!playingSpecial || forceImmediateTransition));
    pendingPose = !manual && !commit && target.pose !== currentPose ? target.pose : null;
    if (pendingPose) {
      const key = `${activeSkinId}:${pendingPose}`;
      if (key !== pendingFrameKey) {
        pendingFrameKey = key;
        pendingFramePaths = skinFrames(actionsById.get(pendingPose)).paths;
      }
    } else { pendingFrameKey = null; pendingFramePaths = []; }
    if (commit) {
      const nextPose = actionsById.has(target.pose) ? target.pose : 'idle';
      const changed = nextPose !== currentPose || target.source !== currentSource || Boolean(target.token && target.token !== currentToken);
      if (changed) {
        const preempting = manualChanged || forceImmediateTransition;
        if (preempting && currentSource === 'hook-error' && latchedError?.started) {
          consumedErrorKeys.set(latchedError.key, now + 60_000);
          latchedError = null;
        }
        if (preempting && currentSource === 'sleep-startle') pendingSleepStartle = null;
        if (preempting && currentSource === 'token-reward' && pendingTokenReward?.started) pendingTokenReward = null;
        if (preempting && currentSource === 'quota-reset' && pendingQuotaReset?.started) pendingQuotaReset = null;
        if (preempting && currentSource === 'idle' && idleCycle.clipKey?.(currentPose) !== undefined) idleCycle.finish?.(currentPose, now);
        if (preempting && currentSource === 'poke' && currentToken) petPokes.finish(currentToken);
        if (preempting && currentSource === 'toy' && currentToken) {
          toy.finish(currentToken, now);
          toyCooldownUntil = Math.max(toyCooldownUntil, now + toyCooldownMs);
          if (activeToyBurst?.token === currentToken) activeToyBurst = null;
        }
        if (currentSource === 'hook-oneshot' && latchedHookOneShot?.started && preempting) {
          hookOneShots.finish(currentToken);
          consumedHookKeys.set(currentToken, now + 60_000);
          clips.cancel(now);
          latchedHookOneShot = null;
        }
        const prevPose = currentPose;
        currentPose = nextPose;
        currentSource = target.source;
        currentToken = target.token || '';
        currentFrameInfo = skinFrames(actionsById.get(nextPose));
        frameIndex = 0;
        lastFrameAdvance = poseStartedAt = now;
        if (target.source === 'token-reward') {
          showTokenRewardBubble(now);
        } else if (config.language === 'ko' && target.source !== 'manual-hold') {
          if (nextPose !== prevPose && eventBubble && eventBubble.id !== currentPose && eventBubble.id !== 'sleep-startle') {
            eventBubble = null;
          }
          refreshPoseBubble(currentPose, now, { allowAmbient: false });
        }
      }
      if (changed && target.source === 'sleep-startle' && pendingSleepStartle) {
        pendingSleepStartle.started = true;
        showSleepStartleBubble(now);
      }
      if (target.source === 'hook-error' && latchedError) latchedError.started = true;
      if (target.source === 'hook-oneshot' && latchedHookOneShot) {
        latchedHookOneShot.started = true;
        clips.resolve({ key: `hook:${latchedHookOneShot.token}`, state: target.pose }, now);
      }
      if (target.source === 'sleep-edge' && pendingSleepEdge) pendingSleepEdge.started = true;
      if (target.source === 'token-reward' && pendingTokenReward) pendingTokenReward.started = true;
      if (target.source === 'quota-reset' && pendingQuotaReset) pendingQuotaReset.started = true;
      if (changed) { hasTicked = true; forceImmediateTransition = false; return; }
    }
    if (!hasTicked) lastFrameAdvance = poseStartedAt = now;
    if (steps > 0 && count > 1) {
      frameIndex = nextIndex % count;
      lastFrameAdvance = elapsed > 1000 ? now : lastFrameAdvance + steps * currentFrameInfo.frameMs;
    } else if (loopCompleted && count <= 1) poseStartedAt = now;
    hasTicked = true;
    forceImmediateTransition = false;
  }

  /** @param {number} now */
  function showSleepStartleBubble(now) {
    manualBubble = null;
    eventBubble = { id: 'sleep-startle', text: config.language === 'ko' ? pickSleepQuote('startledWork', now) : pickQuote('error', false, now), style: 'burst', expiresAt: now + bubbleDurationMs };
  }

  /** @param {number} now */
  function applyActiveSkin(now) {
    const next = resolveActiveSkinId(config.skin, routineModule.evaluateRoutine(new Date(now)), skinPacks);
    if (next === activeSkinId) return;
    activeSkinId = next;
    currentFrameInfo = skinFrames(actionsById.get(currentPose));
    frameIndex = Math.max(0, Math.min(frameIndex, currentFrameInfo.paths.length - 1));
    pendingFrameKey = null;
  }

  /** @param {string} selection @param {number} [now] */
  function setSkin(selection, now = lastTickNow) {
    if (!isSkinSelection(selection) || (selection !== 'auto' && selection !== 'default' && !skinPacks.has(selection))) return { skin: config.skin };
    config.skin = persistedSkin = selection;
    applyActiveSkin(now);
    if (pendingPose) {
      pendingFrameKey = `${activeSkinId}:${pendingPose}`;
      pendingFramePaths = skinFrames(actionsById.get(pendingPose)).paths;
    }
    persistConfig();
    return { skin: config.skin };
  }

  /** @param {number} [now] @returns {import('./types.d.ts').CompanionSnapshot} */
  function tick(now = Date.now()) {
    lastTickNow = now;
    if (config.transitionMode === 'immediate') applyActiveSkin(now);
    refreshFiles(now);
    const fingerprint = statFingerprint(paths.hookHintPath);
    if (fingerprint !== hintFp) {
      hintFp = fingerprint;
      hintFile = /** @type {import('./types.d.ts').HookHintFile | null} */ (readJson(paths.hookHintPath));
    }
    const id = hookState?.conversationId || hintFile?.activeConversationId;
    activeHint = id && hintFile?.conversations?.[id] ? hintFile.conversations[id] : null;
    if (activeHint && (!Number.isFinite(activeHint.updatedAt) || activeHint.updatedAt > now + 2000)) activeHint = null;
    const running = detectPresence(now, hookState, telemetry);
    if (running && !antigravityRunning && visibilityOverride === 'hidden') visibilityOverride = 'auto';
    antigravityRunning = running;
    const wasBackgroundActive = backgroundTasksActive;
    backgroundTasksActive = monitorBackground(activeHint, antigravityRunning, now);
    if (backgroundTasksActive && !wasBackgroundActive) {
      latchedHookOneShot = null;
      clips.cancel(now);
      clearPendingTokenReward();
      forceImmediateTransition = true;
      if (eventBubble && ['done', 'proud', 'spin'].includes(eventBubble.id)) eventBubble = null;
    }
    clips.expire(now);

    const quotaInfo = resolveQuotaInfo(now);
    if (quotaInfo.selected) {
      const fraction = quotaInfo.selected.fraction;
      if (fraction === 0) quotaInfo.tier = 'empty';
      else if (fraction < 0.1) quotaInfo.tier = 'critical';
      else if (fraction < 0.25) quotaInfo.tier = 'low';
      else if (fraction <= 0.5) quotaInfo.tier = 'half';
      else quotaInfo.tier = 'normal';
      quotaInfo.poolLabel = quotaEntries.find(entry => entry.id === quotaInfo.selected?.id)?.name ?? quotaInfo.selected.id;
    }
    if (quotaInfo.available) {
      let resetTriggered = false;
      for (const pool of quotaInfo.pools) {
        const prev = prevPoolPercents.get(pool.id);
        if (typeof prev === 'number' && prev < 25 && pool.percent >= 90) {
          resetTriggered = true;
        }
        prevPoolPercents.set(pool.id, pool.percent);
      }
      if (resetTriggered) {
        quotaInfo.resetTriggered = true;
        resetUntil = now + 8000;
        pendingQuotaReset = { started: false, expiresAt: now + LATCH_TTL_MS };
      }
    }

    const ctxTelemetry = parseTelemetryContext(telemetry);
    const ctxFallback = ctxTelemetry ? null : resolveFallbackContext();
    const context = ctxTelemetry || ctxFallback;

    const hookErrorActive = typeof hookState?.errorUntil === 'number' && hookState.errorUntil > now;
    const completedTurnId = typeof hookState?.until === 'number' && hookState.until <= now
      ? null
      : (hookState?.completedTurnId ?? null);
    const rewardTriggered = tokenReward({
      turnId: hookState?.turnId ?? null,
      completedTurnId,
      conversationId: hookState?.conversationId ?? null,
      context: context ? { conversationId: context.conversationId ?? null, usedTokens: context.used } : null,
      state: hookErrorActive ? 'error' : (hookState?.state ?? null)
    });
    if (hookErrorActive || hookState?.state === 'error') {
      clearPendingTokenReward();
    } else if (rewardTriggered && config.autoMode && !backgroundTasksActive) {
      pendingTokenReward = { started: false, expiresAt: now + LATCH_TTL_MS };
      immediateTokenRewardPending = true;
    }

    if (config.transitionMode === 'loop-end') {
      advanceLoopPose(now, quotaInfo);
    } else {
    const work = resolveActiveHookWork(now);
    const tel = resolveActiveTelemetryState(now);
    if (currentPose === 'sleeping' && !manualHold && !manualOneShot && shouldFollowTask(work, tel) && (work || (tel && tel !== 'error')) && !hookErrorActive && immediateSleepStartleUntil <= now) {
      const frames = skinFrames(actionsById.get('error'));
      immediateSleepStartleUntil = now + Math.max(800, frames.paths.length * frames.frameMs);
      showSleepStartleBubble(now);
    }
    let resolved = computeEffectivePose(now, quotaInfo);
    const interruptSleepEdge = resolved.source !== 'idle' || !config.autoMode || isWorkRecovering(hookState, now);
    if (interruptSleepEdge) pendingSleepEdge = null;
    if (pendingSleepEdge && lastImmediateSource === 'sleep-edge' && currentPose === pendingSleepEdge.id) {
      const count = currentFrameInfo.paths.length;
      const steps = Math.max(0, Math.floor((now - lastFrameAdvance) / currentFrameInfo.frameMs));
      if ((count > 1 && frameIndex + steps >= count) || (count <= 1 && now - poseStartedAt >= currentFrameInfo.frameMs)) pendingSleepEdge = null;
    }
    const edge = sleepEdges(resolved.pose, {
      routine: routineModule.evaluateRoutine(new Date(now)), hasActiveWork: Boolean(work || tel), availableActionIds,
      eligible: !interruptSleepEdge && ['idle', 'low_quota', 'sleeping'].includes(resolved.pose)
    });
    if (edge && actionsById.has(edge) && !pendingSleepEdge) {
      pendingSleepEdge = { id: edge, token: `sleep-edge:${++sleepEdgeSequence}`, started: true, expiresAt: now + LATCH_TTL_MS };
    }
    if (pendingSleepEdge) resolved = { pose: pendingSleepEdge.id, source: 'sleep-edge', token: pendingSleepEdge.token };
    if (resolved.source === 'manual-oneshot' && manualOneShot?.onceClip && currentPose === resolved.pose &&
        currentFrameInfo.paths.length > 1 && resolved.token === activeOneShotToken &&
        now - lastFrameAdvance >= currentFrameInfo.frameMs) {
      const steps = Math.max(1, Math.floor((now - lastFrameAdvance) / currentFrameInfo.frameMs));
      if (frameIndex + steps >= currentFrameInfo.paths.length) {
        manualOneShot = null;
        activeOneShotToken = '';
        resolved = computeEffectivePose(now, quotaInfo);
      }
    } else if (resolved.source === 'token-reward' && currentPose === 'eat_tokens' &&
        currentFrameInfo.paths.length > 1 && now - lastFrameAdvance >= currentFrameInfo.frameMs) {
      const steps = Math.max(1, Math.floor((now - lastFrameAdvance) / currentFrameInfo.frameMs));
      if (frameIndex + steps >= currentFrameInfo.paths.length) {
        immediateTokenRewardUntil = 0;
        resolved = computeEffectivePose(now, quotaInfo);
      }
    } else if (resolved.source === 'toy' && activeToyBurst && currentPose === resolved.pose &&
        currentFrameInfo.paths.length > 1 && now - lastFrameAdvance >= currentFrameInfo.frameMs) {
      const steps = Math.max(1, Math.floor((now - lastFrameAdvance) / currentFrameInfo.frameMs));
      if (frameIndex + steps >= currentFrameInfo.paths.length) {
        toy.finish(activeToyBurst.token, now);
        toyCooldownUntil = Math.max(toyCooldownUntil, now + toyCooldownMs);
        activeToyBurst = null;
        resolved = computeEffectivePose(now, quotaInfo);
      }
    }
    lastImmediateSource = resolved.source;
    const nextPose = actionsById.has(resolved.pose) ? resolved.pose : 'idle';
    const isNewOneShot = resolved.source === 'manual-oneshot' && Boolean(resolved.token) && resolved.token !== activeOneShotToken;
    if (resolved.source !== 'manual-oneshot') activeOneShotToken = '';

    if (nextPose !== currentPose || isNewOneShot) {
      const prevPose = currentPose;
      currentPose = nextPose;
      currentFrameInfo = skinFrames(actionsById.get(nextPose));
      frameIndex = 0;
      lastFrameAdvance = poseStartedAt = now;
      activeOneShotToken = isNewOneShot ? (resolved.token || '') : '';
      if (resolved.source === 'token-reward') {
        showTokenRewardBubble(now);
      } else if (config.language === 'ko' && resolved.source !== 'manual-hold') {
        if (nextPose !== prevPose && eventBubble && eventBubble.id !== currentPose && eventBubble.id !== 'sleep-startle') {
          eventBubble = null;
        }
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

    }

    if (currentPose !== 'sleeping') {
      sleepTaps.reset();
    }

    const activeSource = config.transitionMode === 'loop-end' ? currentSource : lastImmediateSource;
    const workDone = isStopCompletionPose(currentPose, activeSource);
    if (workDone && poseBubble && (poseBubble.id !== currentPose || !poseBubble.workDone)) {
      manualBubble = null;
      eventBubble = null;
    }

    // Event-driven bubbles
    if (!quotaInfo.lowQuota && eventBubble?.id === 'low_quota') {
      eventBubble = null;
    }
    const quotaAlert = config.language !== 'ko' && quotaInfo.lowQuota && quotaInfo.selected
      ? `${quotaInfo.selected.id}: ${quotaInfo.selected.percent}%`
      : null;

    const bubblePick = eventBubbles(
      {
        state: currentPose,
        eventId: hookState?.eventId,
        turnId: hookState?.turnId,
        bubbleEvents: backgroundTasksActive ? (hookState?.bubbleEvents ?? []).filter(event => !['done', 'proud', 'spin'].includes(event.id)) : (hookState?.bubbleEvents ?? []),
        quotaAlert,
        quotaLow: quotaInfo.lowQuota,
        quotaTier: quotaInfo.tier,
        quotaLabel: quotaInfo.poolLabel ? quotaName(config.language, quotaInfo.poolLabel) : null,
        availableActionIds,
        routine: routineModule.evaluateRoutine(new Date(now)),
        autoMode: config.autoMode,
        work: resolveActiveHookWork(now) || resolveActiveTelemetryState(now),
        recovering: isWorkRecovering(hookState, now),
        activityAt: lastActivity,
        idleEligible: config.autoMode && !manualOneShot && !manualHold && !manualPoke && !activeToyBurst && (currentPose === 'idle' || currentPose === 'low_quota')
      },
      now,
      config.quietBubbles,
      { enabled: config.showBubble, ready: isBubbleExpired(manualBubble, now) }
    );

    if (bubblePick && !(backgroundTasksActive && ['done', 'proud', 'spin'].includes(bubblePick.id)) && !(eventBubble && !isBubbleExpired(eventBubble, now) && (eventBubble.id === 'sleep-startle' || (eventBubble.id === 'eat_tokens' && currentPose === 'eat_tokens')))) {
      let resolvedText;
      if (bubblePick.text) {
        resolvedText = config.language === 'ko' ? formatPlayerDialogue(bubblePick.text, config.playerName) : bubblePick.text;
      } else {
        resolvedText = pickQuote(bubblePick.id, bubblePick.ambient === true, now, isStopCompletionPose(bubblePick.id, activeSource));
      }
      eventBubble = {
        id: bubblePick.id,
        text: bubblePick.prefix ? `[${bubblePick.prefix}] ${resolvedText}` : resolvedText,
        style: actionsById.get(bubblePick.id)?.bubbleStyle || 'speech',
        expiresAt: now + bubbleDurationMs
      };
    }

    if (manualHold && manualBubble && isBubbleExpired(manualBubble, now)) refreshGrabBubble(now);
    if (manualBubble && isBubbleExpired(manualBubble, now)) manualBubble = null;
    if (eventBubble && isBubbleExpired(eventBubble, now)) eventBubble = null;

    if (config.language === 'ko' && config.showBubble && !manualHold) {
      if (!poseBubble || poseBubble.id !== currentPose || Boolean(poseBubble.workDone) !== workDone || (currentPose === 'sleeping' && poseBubble.sleepVariant !== getSleepVariant(now))) {
        refreshPoseBubble(currentPose, now, { allowAmbient: false, workDone });
      } else if (!manualBubble && !eventBubble && now >= poseBubble.nextRefreshAt) {
        refreshPoseBubble(currentPose, now, { allowAmbient: currentPose === 'idle', workDone });
      }
    }

    if (poppedPoseBubble && (poppedPoseBubble.pose !== currentPose || now >= poppedPoseBubble.until)) poppedPoseBubble = null;
    const defaultBubble = config.language === 'ko' && !poppedPoseBubble ? poseBubble : null;
    const activeBubble = config.showBubble ? (manualBubble || eventBubble || defaultBubble) : null;
    frameIndex = Math.max(0, Math.min(frameIndex, currentFrameInfo.paths.length - 1));
    const action = actionsById.get(currentPose);
    const poseLabel = activeSource === 'sleep-startle' && config.language === 'ko' ? '화들짝 기상!' : actionLabel(config.language, action, now);
    const activeTelState = resolveActiveTelemetryState(now);
    const activeWork = resolveActiveHookWork(now);
    const isAgentWorking = Boolean(activeWork) || Boolean(activeTelState && activeTelState !== 'error');
    const modelName = telemetry?.model?.display_name
      || telemetry?.model?.id
      || ctxFallback?.modelName
      || t(config.language, 'Default model');

    return {
      activeSkinId,
      availableSkins,
      antigravityRunning,
      visibilityOverride,
      characterVisible: isCharacterVisible(),
      backgroundTasksActive,
      activeWorkCategory: backgroundTasksActive ? 'background-tasks' : (activeWork && activeHint?.phase === activeWork && activeHint.updatedAt >= (hookState?.updatedAt ?? 0) - 2000 ? activeHint.category : null),
      isAgentWorking,
      pose: currentPose,
      pendingPose,
      pendingFramePaths,
      poseLayout: { ...getPoseLayout(currentPose, currentFrameInfo), scale: config.scale },
      action,
      poseLabel,
      framePath: currentFrameInfo.paths[frameIndex] || currentFrameInfo.paths[0] || null,
      framePaths: currentFrameInfo.paths,
      frameIndex,
      frameCount: currentFrameInfo.paths.length,
      bubble: activeBubble,
      context,
      quota: quotaInfo,
      toy: {
        kind: toy.kind,
        playing: Boolean(activeToyBurst && (config.transitionMode === 'loop-end' ? currentSource === 'toy' : lastImmediateSource === 'toy')),
        cooldownRemainingMs: activeToyBurst ? 0 : Math.max(0, toyCooldownUntil - now)
      },
      modelName,
      tool: !resolveActiveHookWork(now) && isTelemetryCancellingHookWork(hookState, telemetry) ? null : (hookState?.tool || null),
      config: { ...config },
      showHelp,
      /** @type {(key: string, values?: Record<string, string | number>) => string} */
      t: (key, values) => t(config.language, key, values)
    };
  }

  /** @param {string} state @param {number} now */
  function captureManualPoke(state, now) {
    manualPoke = petPokes.resolve(state, now) || null;
    if (manualPoke && currentToken !== manualPoke.token) {
      const frames = skinFrames(actionsById.get(manualPoke.id));
      manualPoke.until = Math.max(manualPoke.until || 0, now + frames.paths.length * frames.frameMs + 500);
    }
    manualOneShot = null;
  }

  /**
   * @param {import('./types.d.ts').TuiActionName} name
   * @param {number} [now]
   * @returns {import('./types.d.ts').HandleActionResult}
   */
  function handleAction(name, now = Date.now()) {
    if (name === 'cycle_skin') {
      const choices = ['auto', 'default', ...skinPacks.keys()];
      const result = setSkin(choices[(choices.indexOf(config.skin) + 1) % choices.length], now);
      const selected = availableSkins.find(entry => entry.id === result.skin) || { id: result.skin, name: result.skin };
      showBubble('idle', skinLabel(config.language, selected), 'speech', now, 3000);
      return result;
    }
    lastActivity = now;

    switch (name) {
      case 'toggle_visibility': {
        visibilityOverride = isCharacterVisible() ? 'hidden' : 'shown';
        return { visibilityOverride, characterVisible: isCharacterVisible() };
      }
      case 'scale_up':
      case 'scale_down': {
        const index = SCALE_MODES.indexOf(config.scale);
        const next = Math.max(0, Math.min(SCALE_MODES.length - 1, index + (name === 'scale_up' ? 1 : -1)));
        if (next !== index) {
          config.scale = SCALE_MODES[next];
          persistedScale = config.scale;
          schedulePersist();
        }
        return { scale: config.scale };
      }
      case 'cycle_scale':
      case 'set_scale_auto':
      case 'set_scale_1x':
      case 'set_scale_2x':
      case 'set_scale_3x':
      case 'set_scale_4x':
      case 'set_scale_5x':
      case 'set_scale_6x': {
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
        clearToyBurst(now);
        if (currentPose === 'sleeping') {
          sleepTaps.reset();
          const frames = skinFrames(actionsById.get('wave'));
          const duration = config.transitionMode === 'loop-end' ? Math.max(oneShotMs, frames.paths.length * frames.frameMs + 500) : oneShotMs;
          manualOneShot = { id: 'wave', until: now + duration, onceClip: config.transitionMode === 'loop-end', token: ++manualOneShotSeq };
          forceImmediateTransition = true;
          let text = null;
          if (config.language === 'ko') text = pickSleepQuote(getSleepVariant(now) === 'doze' ? 'wakeDoze' : 'wakeNap', now);
          showBubble('wave', text, 'love', now);
          return { petted: true };
        }
        const res = petPokes.react(currentPose, now, config.language, availableActionIds);
        if (res && isPetting(res.id)) {
          config.petCount += 1;
          persistConfig();
        }
        if (res && config.transitionMode === 'loop-end') captureManualPoke(currentPose, now);
        if (res) {
          showBubble(res.id, res.text ?? null, actionsById.get(res.id)?.bubbleStyle, now);
        }
        return { petted: true };
      }
      case 'poke': {
        clearToyBurst(now);
        const reactionState = isWorking(currentPose) ? currentPose : 'coding';
        const res = petPokes.react(reactionState, now, config.language);
        if (res && config.transitionMode === 'loop-end') captureManualPoke(reactionState, now);
        if (res) {
          showBubble(res.id, res.text ?? null, actionsById.get(res.id)?.bubbleStyle, now);
        }
        return { poked: true };
      }
      case 'feed': {
        clearPendingTokenReward();
        clearToyBurst(now);
        manualPoke = null;
        const frames = skinFrames(actionsById.get('eat_tokens'));
        const duration = config.transitionMode === 'loop-end' ? Math.max(oneShotMs, frames.paths.length * frames.frameMs + 500) : oneShotMs;
        manualOneShot = { id: 'eat_tokens', until: now + duration, onceClip: config.transitionMode === 'loop-end', token: ++manualOneShotSeq };
        showBubble('eat_tokens', null, 'love', now);
        return { fed: true };
      }
      case 'pin_next':
      case 'pin_prev': {
        clearPendingTokenReward();
        putAwayToy(now);
        manualOneShot = null;
        manualPoke = null;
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
        putAwayToy(now);
        manualOneShot = null;
        manualPoke = null;
        forceImmediateTransition = true;
        config.autoMode = true;
        config.pinned = null;
        persistConfig();
        if (config.language === 'ko') {
          showBubble('idle', pickSystemQuote('autoResume') || pickQuote('idle', false, now), 'speech', now, 3500);
        } else {
          showBubble('idle', t(config.language, 'Auto · Follow Agent'), 'speech', now, 3000);
        }
        return { auto: true };
      }
      case 'cycle_language': {
        const idx = SUPPORTED_LANGS.indexOf(config.language);
        return setLanguage(SUPPORTED_LANGS[(idx + 1) % SUPPORTED_LANGS.length], now);
      }
      case 'toggle_bubbles': {
        config.showBubble = !config.showBubble;
        if (config.showBubble && manualHold) {
          showBubble('dangling', pickDragQuote(currentGrabKind()), 'burst', now, 60_000);
          grabLastBubbleAt = now;
        }
        persistConfig();
        return { showBubble: config.showBubble };
      }
      case 'cycle_quota_pool': {
        return cycleQuotaPool(1, now);
      }
      case 'refresh_quota': {
        void quotaPoller.refresh();
        return { quotaRefreshed: true };
      }
      case 'cycle_toy': {
        /** @type {(import('./types.d.ts').ToyKind | null)[]} */
        const cycle = [null, ...toyKinds];
        const nextKind = cycle[(cycle.indexOf(toy.kind) + 1) % cycle.length];
        return setToy(nextKind, now);
      }
      case 'play_toy': {
        refreshFiles(now);
        const activeWork = resolveActiveHookWork(now);
        const activeTel = resolveActiveTelemetryState(now);
        const isError = (typeof hookState?.errorUntil === 'number' && hookState.errorUntil > now) || activeTel === 'error';
        if (activeWork || activeTel || isError) {
          const text = config.language === 'ko'
            ? (pickToyQuote('busy') || t('ko', 'tui.toy.busy'))
            : t(config.language, 'tui.toy.busy');
          showBubble(currentPose, text, 'speech', now, 3000);
          return { toy: toy.kind, toyBusy: true };
        }
        if (!toy.kind) {
          toy.select('feather');
        }
        if (currentPose === 'sleeping') {
          lastActivity = now;
          sleepTaps.reset();
        }
        if (!config.autoMode) {
          config.autoMode = true;
          config.pinned = null;
          persistConfig();
        }
        const play = toy.approach('idle', now, true, config.language);
        if (!play) {
          return { toy: toy.kind };
        }
        clearPendingTokenReward();
        manualOneShot = null;
        manualPoke = null;
        const frames = skinFrames(actionsById.get(play.action));
        const clipMs = frames.paths.length * frames.frameMs;
        activeToyBurst = {
          action: play.action,
          token: toy.playbackToken || `toy:${toy.burst}`,
          until: now + Math.max(oneShotMs, clipMs + 500)
        };
        toyCooldownUntil = Math.max(toyCooldownUntil, now + (toy.kind === 'feather' ? toyCooldownMs : 6800));
        const text = config.language === 'ko'
          ? (pickToyQuote(/** @type {'feather' | 'yarn'} */ (toy.kind)) || pickQuote(play.action, false, now))
          : (play.text || pickQuote(play.action, false, now));
        showBubble(play.action, text, 'love', now, Math.max(bubbleDurationMs, Number.isFinite(clipMs) ? clipMs : 0));
        return { toy: toy.kind, toyAction: play.action };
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
      putAwayToy(now);
      manualOneShot = null;
      handleAction('auto', now);
      return { auto: true };
    }
    const chosen = actionsById.get(poseId);
    if (!chosen) return {};
    putAwayToy(now);
    const mode = chosen.oneShot === true && options.mode === 'once' ? 'once' : 'loop';
    if (mode === 'loop') {
      clearPendingTokenReward();
      manualOneShot = null;
      manualPoke = null;
      config.autoMode = false;
      config.pinned = chosen.id;
      persistConfig();
      showBubble(chosen.id, null, chosen.bubbleStyle, now, 3800);
      return { pinned: chosen.id, mode: 'loop' };
    }
    manualPoke = null;
    const frameInfo = skinFrames(chosen);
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
      const first = skinFrames(action).paths[0];
      if (first && !seen.has(first)) {
        seen.add(first);
        firsts.push(first);
      }
    }
    return firsts;
  }

  /** @param {number} [now] @returns {{ grabbing: boolean }} */
  function beginGrab(now = Date.now()) {
    if (manualHold) return { grabbing: true };
    refreshFiles(now);
    const tel = resolveActiveTelemetryState(now);
    grabWasSleeping = currentPose === 'sleeping';
    grabWasWorking = Boolean(resolveActiveHookWork(now) || (tel && tel !== 'error') || isWorking(currentPose));
    lastActivity = now;
    clearPendingTokenReward();
    clearToyBurst(now);
    manualPoke = null;
    manualOneShot = null;
    manualHold = { id: 'dangling', token: ++manualOneShotSeq };
    forceImmediateTransition = true;
    showBubble('dangling', pickDragQuote(currentGrabKind()), 'burst', now, 60_000);
    grabLastBubbleAt = now;
    return { grabbing: true };
  }

  /** @param {number} [now] @returns {boolean} */
  function refreshGrabBubble(now = Date.now()) {
    if (!manualHold || now - grabLastBubbleAt < 3000) return false;
    grabLastBubbleAt = now;
    showBubble('dangling', pickDragQuote(currentGrabKind()), 'burst', now, 60_000);
    return true;
  }

  /** @param {number} [now] @returns {{ dropped: boolean }} */
  function endGrab(now = Date.now()) {
    if (!manualHold) return { dropped: false };
    manualHold = null;
    lastActivity = now;
    const frames = skinFrames(actionsById.get('pout_turn'));
    const duration = config.transitionMode === 'loop-end' ? Math.max(oneShotMs, frames.paths.length * frames.frameMs + 500) : oneShotMs;
    manualOneShot = { id: 'pout_turn', until: now + duration, onceClip: config.transitionMode === 'loop-end', token: ++manualOneShotSeq };
    forceImmediateTransition = true;
    showBubble('pout_turn', pickDragQuote(grabWasSleeping ? 'droppedSleeping' : 'dropped'), actionsById.get('pout_turn')?.bubbleStyle || 'burst', now);
    grabWasSleeping = false;
    return { dropped: true };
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

  /**
   * @param {string} text
   * @param {import('./types.d.ts').BubbleStyle} [style]
   * @param {number} [now]
   * @param {number} [durationMs]
   */
  function showNotice(text, style = 'speech', now = Date.now(), durationMs = 3000) {
    showBubble(currentPose, text, style, now, durationMs);
  }

  /** @param {import('./types.d.ts').SupportedLang} lang @param {number} [now] */
  function setLanguage(lang, now = Date.now()) {
    if (!SUPPORTED_LANGS.includes(lang)) return { language: config.language };
    config.language = lang;
    persistConfig();
    poppedPoseBubble = null;
    if (lang === 'ko') refreshPoseBubble(currentPose, now, { allowAmbient: false });
    else poseBubble = null;
    if (manualBubble) {
      let text = pickQuote(manualBubble.id, false, now);
      if (manualHold) text = pickDragQuote(currentGrabKind());
      manualBubble = { ...manualBubble, text };
    }
    if (eventBubble) eventBubble = { ...eventBubble, text: pickQuote(eventBubble.id, false, now) };
    return { language: config.language };
  }

  /** @param {string | null} poolId @param {number} [now] */
  function setQuotaSelection(poolId, now = Date.now()) {
    refreshFiles(now);
    if (poolId === null || (typeof poolId === 'string' && (isQuotaSelection(poolId) || resolveQuotaInfo(now).pools.some(pool => pool.id === poolId)))) {
      config.quotaSelection = poolId;
      persistConfig();
    }
    return { quotaSelection: config.quotaSelection ?? null };
  }

  /** @param {1 | -1} [delta] @param {number} [now] */
  function cycleQuotaPool(delta = 1, now = Date.now()) {
    refreshFiles(now);
    const currentQuota = resolveQuotaInfo(now);
    const availableIds = new Set(currentQuota.pools.map(pool => pool.id));
    const canonicalIds = quotaEntries.map(entry => entry.id);
    const poolIds = availableIds.size > 0
      ? [...canonicalIds.filter(id => availableIds.has(id)), ...currentQuota.pools.map(pool => pool.id).filter(id => !canonicalIds.includes(id))]
      : canonicalIds;
    /** @type {(string | null)[]} */
    const cycle = [null, ...poolIds];
    const index = Math.max(0, cycle.indexOf(config.quotaSelection ?? null));
    return setQuotaSelection(cycle[(index + (delta === -1 ? -1 : 1) + cycle.length) % cycle.length], now);
  }

  /** @param {import('./types.d.ts').ToyKind | null} kind @param {number} [now] */
  function setToy(kind, now = Date.now()) {
    if (kind !== null && !toyKinds.includes(kind)) return { toy: toy.kind };
    activeToyBurst = null;
    toyCooldownUntil = 0;
    if (kind !== null) {
      if (currentPose === 'sleeping') { lastActivity = now; sleepTaps.reset(); }
      if (!config.autoMode) { config.autoMode = true; config.pinned = null; persistConfig(); }
      toy.select(kind);
      forceImmediateTransition = true;
      const selectKey = kind === 'feather' ? 'selectFeather' : 'selectYarn';
      const text = config.language === 'ko' ? (pickToyQuote(selectKey) || t('ko', `tui.toy.${selectKey}`)) : t(config.language, `tui.toy.${selectKey}`);
      showBubble(currentPose, text, 'love', now, 3500);
    } else {
      putAwayToy(now);
      const text = config.language === 'ko' ? (pickToyQuote('putAway') || t('ko', 'tui.toy.putAway')) : t(config.language, 'tui.toy.putAway');
      showBubble(currentPose, text, 'speech', now, 3000);
    }
    return { toy: toy.kind };
  }

  /** @param {boolean} enabled @param {number} [_now] */
  function setAlwaysShow(enabled, _now = Date.now()) {
    visibilityOverride = enabled ? 'shown' : 'auto';
    return { alwaysShow: Boolean(enabled), characterVisible: isCharacterVisible() };
  }

  /** Report whether the overlay's bubble box touches the desktop's right edge (docked-only `edge_peek`). @param {boolean} docked @param {number} [now] */
  function setEdgeDocked(docked, now = Date.now()) {
    docked = Boolean(docked);
    if (docked === edgeDocked) return { edgeDocked };
    edgeDocked = docked;
    if (!docked && currentSource === 'idle' && currentPose === 'edge_peek' && /** @type {any} */ (idleCycle).cancelEdgePeek?.(now)) forceImmediateTransition = true;
    return { edgeDocked };
  }

  /** @param {number} [now] */
  function popBubble(now = Date.now()) {
    const popped = Boolean(manualBubble || eventBubble || (poseBubble && (!poppedPoseBubble || poppedPoseBubble.pose !== currentPose || now >= poppedPoseBubble.until)));
    manualBubble = null;
    eventBubble = null;
    poseBubble = null;
    if (popped) poppedPoseBubble = { pose: currentPose, until: now + nextPoseRefreshDelay() };
    return { popped };
  }

  function dispose() {
    quotaPoller.dispose();
  }

  return {
    tick,
    handleAction,
    beginGrab,
    endGrab,
    refreshGrabBubble,
    flushPersist,
    showNotice,
    selectPose,
    setPlayerName,
    setLanguage,
    setSkin,
    setQuotaSelection,
    cycleQuotaPool,
    setToy,
    setAlwaysShow,
    setEdgeDocked,
    popBubble,
    getFirstFramePaths,
    dispose,
    get actions() { return actions.map(action => ({ ...action })); },
    get config() { return { ...config }; },
    get paths() { return paths; }
  };
}
