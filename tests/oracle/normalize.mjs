import { relative, sep } from 'node:path';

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
