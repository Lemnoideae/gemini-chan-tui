/** @typedef {import('./types.d.ts').ScaleMode} ScaleMode */

/** @type {ScaleMode[]} */
export const SCALE_MODES = ['auto', '1x', '2x', '3x', '4x'];
/** @type {Record<Exclude<ScaleMode, 'auto'>, number>} */
export const SCALE_ROWS = { '1x': 6, '2x': 12, '3x': 18, '4x': 24 };

/** @param {unknown} value @returns {ScaleMode} */
export function normalizeScale(value) {
  const text = String(value ?? '').trim().toLowerCase();
  const normalized = /^[1-4]$/.test(text) ? `${text}x` : text;
  return /** @type {ScaleMode} */ (SCALE_MODES.includes(/** @type {ScaleMode} */ (normalized)) ? normalized : 'auto');
}

/**
 * Compute placement in terminal cells. The pane must have at least one column
 * and one row, and source dimensions must be positive.
 * @param {{row: number, col: number, availCols: number, availRows: number, srcWidth: number, srcHeight: number, clipRightRatio?: number, align?: 'center' | 'right', scale?: ScaleMode, anchor?: import('./types.d.ts').SpriteAnchor | null}} options
 */
export function computeSpritePlacement({ row, col, availCols, availRows, srcWidth, srcHeight, clipRightRatio = 0, align = 'center', scale = 'auto', anchor = null }) {
  scale = normalizeScale(scale);
  const fullAspect = srcWidth / srcHeight;
  const srcCropW = clipRightRatio > 0 ? Math.max(1, Math.round(srcWidth * (1 - clipRightRatio))) : srcWidth;
  const visibleAspect = srcCropW / srcHeight;
  const targetRows = scale === 'auto' ? availRows : SCALE_ROWS[scale];
  const maxWidthFitRows = Math.max(1, Math.floor(availCols / (2 * fullAspect)));
  const imgRows = Math.max(1, Math.min(targetRows, availRows, maxWidthFitRows));
  const clamped = scale !== 'auto' && imgRows < targetRows;
  const imgCols = Math.min(availCols, Math.max(Math.min(2, availCols), Math.round(imgRows * 2 * visibleAspect)));
  const topRow = anchor ? Math.max(row, Math.min(row + availRows - imgRows, Math.round(anchor.row))) : row + Math.floor((availRows - imgRows) / 2);
  let leftCol = align === 'right' ? col + Math.max(0, availCols - imgCols) : col + Math.floor((availCols - imgCols) / 2);
  if (anchor) leftCol = Math.max(col, Math.min(col + availCols - imgCols, Math.round(anchor.col) - Math.floor(imgCols / 2)));
  return { srcCropW, imgRows, imgCols, topRow, leftCol, clamped };
}
