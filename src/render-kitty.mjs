import { readFileSync } from 'node:fs';
import { computeSpritePlacement, normalizeScale } from './sprite-geometry.mjs';

const CHUNK_SIZE = 4096;
// 392x252 RGBA frames at 128 images consume about 48 MiB.
export const DEFAULT_MAX_IMAGES = 128;
const MIN_BUDGET_IMAGES = 48;

/**
 * Encode a Base64 PNG payload into 4096-byte Kitty Graphics APC chunks.
 * @param {string} base64
 * @param {number} imageId
 * @returns {string}
 */
function encodeChunks(base64, imageId) {
  let out = '';
  for (let offset = 0; offset < base64.length; offset += CHUNK_SIZE) {
    const chunk = base64.slice(offset, offset + CHUNK_SIZE);
    const more = offset + CHUNK_SIZE < base64.length ? 1 : 0;
    if (offset === 0) {
      // q=1 keeps OK silent while reporting ENOMEM/format errors back on stdin.
      out += `\x1b_Ga=t,f=100,i=${imageId},q=1,m=${more};${chunk}\x1b\\`;
    } else {
      out += `\x1b_Gm=${more};${chunk}\x1b\\`;
    }
  }
  return out;
}

/**
 * Stateful Kitty Graphics protocol renderer with LRU image caching.
 * Returns raw escape sequences to write inside a synchronized frame update.
 * @param {{ readFile?: (filePath: string) => Buffer; maxImages?: number }} [options]
 * @returns {import('./types.d.ts').KittyRenderer}
 */
export function createKittyRenderer({ readFile = readFileSync, maxImages = DEFAULT_MAX_IMAGES } = {}) {
  let nextId = 1;
  /** @type {number | null} */
  let activeId = null;
  /** @type {string | null} */
  let lastBoxKey = null;
  let budget = Math.max(2, Math.floor(Number(maxImages) || DEFAULT_MAX_IMAGES));
  /** @type {Map<string, number>} */
  const pathToId = new Map();
  /** @type {Set<string>} */
  const pinnedPaths = new Set();

  /**
   * @param {boolean} allowPinned
   * @returns {string}
   */
  function evictOne(allowPinned) {
    for (const [key, id] of pathToId) {
      if (id === activeId) continue;
      if (!allowPinned && pinnedPaths.has(key)) continue;
      pathToId.delete(key);
      // Uppercase d=I deletes placement AND frees stored image memory in terminal RAM.
      return `\x1b_Ga=d,d=I,i=${id},q=2\x1b\\`;
    }
    return '';
  }

  /**
   * @param {number} [targetCount]
   * @returns {string}
   */
  function evictIfNeeded(targetCount = budget) {
    let seq = '';
    while (pathToId.size >= targetCount) {
      const freed = evictOne(false) || evictOne(true);
      if (!freed) break;
      seq += freed;
    }
    return seq;
  }

  /**
   * @param {string} framePath
   * @returns {{ imageId: number; seq: string }}
   */
  function uploadImage(framePath) {
    let seq = evictIfNeeded();
    const imageId = nextId++;
    const base64 = readFile(framePath).toString('base64');
    seq += encodeChunks(base64, imageId);
    pathToId.set(framePath, imageId);
    return { imageId, seq };
  }

  function clearPlacements() {
    activeId = null;
    lastBoxKey = null;
    // Lowercase d=a hides visible placements while keeping uploaded image data cached.
    return '\x1b_Ga=d,d=a,q=2\x1b\\';
  }

  return {
    /**
     * Upload a frame image without displaying it so later transitions are instant.
     * Returns raw upload escape sequence (or empty string if already cached).
     * @param {string} framePath
     * @param {{ pin?: boolean }} [options]
     * @returns {string}
     */
    preloadFrame(framePath, { pin = false } = {}) {
      if (pin) pinnedPaths.add(framePath);
      if (pathToId.has(framePath)) return '';
      return uploadImage(framePath).seq;
    },

    /**
     * @param {string} framePath
     * @returns {boolean}
     */
    isCached(framePath) {
      return pathToId.has(framePath);
    },

    /**
     * Render `framePath` inside the 1-based terminal box `{ row, col, cols, rows }`.
     * Returns `{ sequence, imgCols, imgRows, topRow, leftCol }`.
     * @param {string} framePath
     * @param {import('./types.d.ts').KittyBox} box
     * @param {import('./types.d.ts').KittyRenderOptions} [options]
     * @returns {import('./types.d.ts').KittyRenderResult}
     */
    renderFrame(framePath, { row, col, cols, rows }, options = {}) {
      const { forcePlace = false, layout = null } = options || {};
      const availCols = Math.max(1, Math.floor(cols));
      const availRows = Math.max(1, Math.floor(rows));
      const clipRightRatio = Math.max(0, Math.min(0.8, Number(layout?.clipRightRatio) || 0));
      const srcWidth = Math.max(1, Number(layout?.srcWidth) || 256);
      const srcHeight = Math.max(1, Number(layout?.srcHeight) || 256);
      const scale = normalizeScale(layout?.scale);
      const fixedScale = Boolean(layout?.fixedScale);
      const { imgRows, imgCols, topRow, leftCol, srcX, srcY, srcW, srcH } = computeSpritePlacement({
        row, col, availCols, availRows, srcWidth, srcHeight, clipRightRatio,
        align: layout?.align === 'right' ? 'right' : 'center', scale, fixedScale, anchor: layout?.anchor ?? null
      });
      if (imgCols <= 0 || imgRows <= 0) {
        return { sequence: activeId === null ? '' : clearPlacements(), imgCols: 0, imgRows: 0, topRow, leftCol };
      }
      const cropParams = srcX > 0 || srcY > 0 || srcW < srcWidth || srcH < srcHeight ? `,x=${srcX},y=${srcY},w=${srcW},h=${srcH}` : '';
      const boxKey = `${scale}:${fixedScale}:${topRow}:${leftCol}:${imgCols}:${imgRows}:${srcX}:${srcY}:${srcW}:${srcH}`;

      let seq = '';
      let imageId = pathToId.get(framePath);
      if (imageId !== undefined) {
        // Touch LRU entry.
        pathToId.delete(framePath);
        pathToId.set(framePath, imageId);
      } else {
        const uploaded = uploadImage(framePath);
        seq += uploaded.seq;
        imageId = uploaded.imageId;
      }

      if (activeId !== imageId || lastBoxKey !== boxKey || forcePlace) {
        const prevId = activeId;
        if (prevId === imageId && lastBoxKey !== null && lastBoxKey !== boxKey) {
          seq += `\x1b_Ga=d,d=i,i=${prevId},p=1,q=2\x1b\\`;
        }
        seq += `\x1b[${topRow};${leftCol}H`;
        seq += `\x1b_Ga=p,i=${imageId},p=1${cropParams},c=${imgCols},r=${imgRows},C=1,q=1\x1b\\`;
        if (prevId !== null && prevId !== imageId) {
          // Lowercase d=i deletes only the placement, preserving cached image data for loops.
          seq += `\x1b_Ga=d,d=i,i=${prevId},p=1,q=2\x1b\\`;
        }
        activeId = imageId;
        lastBoxKey = boxKey;
      }

      return { sequence: seq, imgCols, imgRows, topRow, leftCol };
    },

    /**
     * Hide visible placements without freeing cached image data in terminal memory.
     */
    clearPlacements,

    /**
     * Compatibility alias for hiding visible Kitty graphics placements.
     */
    clearAll: clearPlacements,

    /**
     * Clear screen placements AND free all stored terminal image memory.
     */
    resetCache() {
      pathToId.clear();
      pinnedPaths.clear();
      activeId = null;
      lastBoxKey = null;
      return '\x1b_Ga=d,d=A,q=2\x1b\\';
    },

    /**
     * Invalidate a cached frame by terminal image ID.
     * @param {number} targetId
     * @returns {boolean}
     */
    invalidateImageId(targetId) {
      const numId = Number(targetId);
      if (!Number.isFinite(numId)) return false;
      let removed = false;
      for (const [key, id] of pathToId.entries()) {
        if (id === numId) {
          pathToId.delete(key);
          removed = true;
        }
      }
      if (activeId === numId) {
        activeId = null;
        lastBoxKey = null;
      }
      return removed;
    },

    shrinkBudget() {
      budget = Math.max(MIN_BUDGET_IMAGES, Math.floor(budget * 0.75));
      return evictIfNeeded(budget);
    },

    get activeId() {
      return activeId;
    },

    get maxImages() {
      return budget;
    },

    get cachedCount() {
      return pathToId.size;
    }
  };
}
