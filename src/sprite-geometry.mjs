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
 * @param {{row: number, col: number, availCols: number, availRows: number, srcWidth: number, srcHeight: number, clipRightRatio?: number, align?: 'center' | 'right', scale?: ScaleMode, fixedScale?: boolean, anchor?: import('./types.d.ts').SpriteAnchor | null}} options
 * @returns {import('./types.d.ts').SpritePlacement}
 */
export function computeSpritePlacement({ row, col, availCols, availRows, srcWidth, srcHeight, clipRightRatio = 0, align = 'center', scale = 'auto', fixedScale = false, anchor = null }) {
  scale = normalizeScale(scale);
  const fullAspect = srcWidth / srcHeight;
  const srcCropW = clipRightRatio > 0 ? Math.max(1, Math.round(srcWidth * (1 - clipRightRatio))) : srcWidth;
  const visibleAspect = srcCropW / srcHeight;
  const targetRows = scale === 'auto' ? availRows : SCALE_ROWS[scale];
  if (fixedScale && scale !== 'auto') {
    const fullRows = targetRows;
    const fullCols = Math.max(2, Math.round(fullRows * 2 * visibleAspect));
    const vTop = anchor ? Math.round(anchor.row) : row + Math.floor((availRows - fullRows) / 2);
    let vLeft = align === 'right' ? col + availCols - fullCols : col + Math.floor((availCols - fullCols) / 2);
    if (anchor) vLeft = Math.round(anchor.col) - Math.floor(fullCols / 2);
    const left = Math.max(col, vLeft);
    const top = Math.max(row, vTop);
    const cols = Math.max(0, Math.min(col + availCols, vLeft + fullCols) - left);
    const rows = Math.max(0, Math.min(row + availRows, vTop + fullRows) - top);
    const clipped = left > vLeft || top > vTop || cols < fullCols || rows < fullRows;
    if (!cols || !rows) return { srcCropW, srcX: 0, srcY: 0, srcW: 0, srcH: 0, imgRows: 0, imgCols: 0, topRow: row, leftCol: col, clamped: false, clipped: true };
    const srcX = Math.round((left - vLeft) / fullCols * srcCropW);
    const srcY = Math.round((top - vTop) / fullRows * srcHeight);
    const srcW = Math.max(1, Math.min(srcCropW - srcX, Math.round(cols / fullCols * srcCropW)));
    const srcH = Math.max(1, Math.min(srcHeight - srcY, Math.round(rows / fullRows * srcHeight)));
    return { srcCropW: srcW, srcX, srcY, srcW, srcH, imgRows: rows, imgCols: cols, topRow: top, leftCol: left, clamped: false, clipped };
  }
  const maxWidthFitRows = Math.max(1, Math.floor(availCols / (2 * fullAspect)));
  const imgRows = Math.max(1, Math.min(targetRows, availRows, maxWidthFitRows));
  const clamped = scale !== 'auto' && imgRows < targetRows;
  const imgCols = Math.min(availCols, Math.max(Math.min(2, availCols), Math.round(imgRows * 2 * visibleAspect)));
  const topRow = anchor ? Math.max(row, Math.min(row + availRows - imgRows, Math.round(anchor.row))) : row + Math.floor((availRows - imgRows) / 2);
  let leftCol = align === 'right' ? col + Math.max(0, availCols - imgCols) : col + Math.floor((availCols - imgCols) / 2);
  if (anchor) leftCol = Math.max(col, Math.min(col + availCols - imgCols, Math.round(anchor.col) - Math.floor(imgCols / 2)));
  return { srcCropW, srcX: 0, srcY: 0, srcW: srcCropW, srcH: srcHeight, imgRows, imgCols, topRow, leftCol, clamped, clipped: false };
}
