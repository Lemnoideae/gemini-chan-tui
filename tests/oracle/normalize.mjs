import { relative, sep } from 'node:path';

/** Normalize one known frame path without exposing the temporary root.
 * @param {string} path @param {{plugin: string, cache: string}} roots */
export function normalizeFramePath(path, roots) {
  for (const [name, root] of Object.entries(roots)) {
    const rel = relative(root, path);
    if (rel && !rel.startsWith('..') && !rel.startsWith(sep)) return `${name}/${rel.split(sep).join('/')}`;
  }
  throw new Error(`Unexpected frame path: ${path}`);
}

/** Full P3 contract; legacy normalize output remains unchanged.
 * @param {import('../../src/types.d.ts').CompanionSnapshot} snapshot
 * @param {{plugin: string, cache: string}} roots */
export function normalizeFull(snapshot, roots) {
  return {
    ...normalize(snapshot, roots),
    activeSkinId: snapshot.activeSkinId, availableSkins: snapshot.availableSkins,
    antigravityRunning: snapshot.antigravityRunning, visibilityOverride: snapshot.visibilityOverride,
    characterVisible: snapshot.characterVisible, backgroundTasksActive: snapshot.backgroundTasksActive,
    activeWorkCategory: snapshot.activeWorkCategory, isAgentWorking: snapshot.isAgentWorking,
    pendingFramePaths: snapshot.pendingFramePaths.map(path => normalizeFramePath(path, roots)),
    poseLayout: snapshot.poseLayout, action: snapshot.action ?? null, poseLabel: snapshot.poseLabel,
    framePath: snapshot.framePath ? normalizeFramePath(snapshot.framePath, roots) : null,
    framePaths: snapshot.framePaths.map(path => normalizeFramePath(path, roots)),
    bubbleFull: snapshot.bubble, contextFull: snapshot.context, quotaFull: snapshot.quota,
    toy: snapshot.toy, modelName: snapshot.modelName, tool: snapshot.tool,
    config: snapshot.config, showHelp: snapshot.showHelp
  };
}

/** @param {import('../../src/types.d.ts').CompanionSnapshot} snapshot
 * @param {{plugin: string, cache: string}} roots */
export function normalize(snapshot, roots) {
  const path = snapshot.framePath;
  let frame = null;
  if (path) {
    for (const [name, root] of Object.entries(roots)) {
      const rel = relative(root, path);
      if (rel && !rel.startsWith('..') && !rel.startsWith(sep)) {
        frame = `${name}/${rel.split(sep).join('/')}`;
        break;
      }
    }
    if (!frame) throw new Error(`Unexpected frame path: ${path}`);
  }
  const { bubble, context, quota } = snapshot;
  return {
    pose: snapshot.pose, frameIndex: snapshot.frameIndex, frameCount: snapshot.frameCount,
    frame, pendingPose: snapshot.pendingPose ?? null,
    bubble: bubble ? { id: bubble.id, text: bubble.text, style: bubble.style } : null,
    context: context ? { used: context.used, limit: context.limit, percent: context.percent, usedText: context.usedText, limitText: context.limitText, cacheHitPct: context.cacheHitPct } : null,
    quota: { available: quota.available, selected: quota.selected, pools: quota.pools, lowQuota: quota.lowQuota, tier: quota.tier ?? null, source: quota.source ?? null, resetTriggered: quota.resetTriggered ?? false, stale: quota.stale ?? false },
    mode: snapshot.config.transitionMode, skin: snapshot.activeSkinId, working: snapshot.isAgentWorking
  };
}
