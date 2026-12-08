import { inflateSync } from 'node:zlib';

const PNG_SIGNATURE = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

/**
 * Paeth predictor used by PNG filter type 4.
 * @param {number} a
 * @param {number} b
 * @param {number} c
 * @returns {number}
 */
function paethPredictor(a, b, c) {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

/**
 * Decode an 8-bit non-interlaced PNG buffer into RGBA pixels.
 * Supports color types 0 (gray), 2 (RGB), 3 (indexed), 4 (gray+alpha), and 6 (RGBA).
 * @param {Buffer | Uint8Array} buffer
 * @returns {import('./types.d.ts').DecodedPng}
 */
export function decodePng(buffer) {
  const buf = Buffer.isBuffer(buffer) ? buffer : Buffer.from(buffer);
  if (buf.length < 8 || !buf.subarray(0, 8).equals(PNG_SIGNATURE)) {
    throw new Error('Invalid PNG signature');
  }

  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  let interlace = 0;
  /** @type {Buffer | null} */
  let palette = null;
  /** @type {Buffer | null} */
  let trns = null;
  /** @type {Buffer[]} */
  const idatChunks = [];

  let offset = 8;
  while (offset + 8 <= buf.length) {
    const length = buf.readUInt32BE(offset);
    const type = buf.toString('ascii', offset + 4, offset + 8);
    const dataStart = offset + 8;
    const dataEnd = dataStart + length;
    if (dataEnd + 4 > buf.length) {
      throw new Error(`Truncated PNG chunk: ${type}`);
    }
    const chunkData = buf.subarray(dataStart, dataEnd);

    if (type === 'IHDR') {
      width = chunkData.readUInt32BE(0);
      height = chunkData.readUInt32BE(4);
      bitDepth = chunkData[8];
      colorType = chunkData[9];
      interlace = chunkData[12];
    } else if (type === 'PLTE') {
      palette = chunkData;
    } else if (type === 'tRNS') {
      trns = chunkData;
    } else if (type === 'IDAT') {
      idatChunks.push(chunkData);
    } else if (type === 'IEND') {
      break;
    }
    offset = dataEnd + 4;
  }

  if (!width || !height) {
    throw new Error('Missing PNG IHDR');
  }
  if (bitDepth !== 8) {
    throw new Error(`Unsupported PNG bit depth: ${bitDepth}`);
  }
  if (interlace !== 0) {
    throw new Error(`Unsupported interlaced PNG: ${interlace}`);
  }

  /** @type {Record<number, number>} */
  const samplesMap = { 0: 1, 2: 3, 3: 1, 4: 2, 6: 4 };
  const samplesPerPixel = samplesMap[colorType];
  if (!samplesPerPixel) {
    throw new Error(`Unsupported PNG color type: ${colorType}`);
  }

  const raw = inflateSync(Buffer.concat(idatChunks));
  const stride = width * samplesPerPixel;
  const expectedLen = (stride + 1) * height;
  if (raw.length < expectedLen) {
    throw new Error(`PNG image data too short: ${raw.length} < ${expectedLen}`);
  }

  const unfiltered = new Uint8Array(width * height * samplesPerPixel);
  for (let y = 0; y < height; y++) {
    const srcRow = y * (stride + 1);
    const filterType = raw[srcRow];
    const dstRow = y * stride;

    for (let i = 0; i < stride; i++) {
      const x = raw[srcRow + 1 + i];
      const a = i >= samplesPerPixel ? unfiltered[dstRow + i - samplesPerPixel] : 0;
      const b = y > 0 ? unfiltered[dstRow - stride + i] : 0;
      const c = (y > 0 && i >= samplesPerPixel) ? unfiltered[dstRow - stride + i - samplesPerPixel] : 0;

      let val;
      switch (filterType) {
        case 0: val = x; break;
        case 1: val = (x + a) & 0xff; break;
        case 2: val = (x + b) & 0xff; break;
        case 3: val = (x + ((a + b) >> 1)) & 0xff; break;
        case 4: val = (x + paethPredictor(a, b, c)) & 0xff; break;
        default: throw new Error(`Unsupported PNG filter type: ${filterType}`);
      }
      unfiltered[dstRow + i] = val;
    }
  }

  const rgba = new Uint8Array(width * height * 4);
  if (colorType === 6) {
    rgba.set(unfiltered);
  } else if (colorType === 2) {
    for (let i = 0, j = 0; i < unfiltered.length; i += 3, j += 4) {
      rgba[j] = unfiltered[i];
      rgba[j + 1] = unfiltered[i + 1];
      rgba[j + 2] = unfiltered[i + 2];
      rgba[j + 3] = 255;
    }
  } else if (colorType === 0) {
    for (let i = 0, j = 0; i < unfiltered.length; i += 1, j += 4) {
      const g = unfiltered[i];
      rgba[j] = g;
      rgba[j + 1] = g;
      rgba[j + 2] = g;
      rgba[j + 3] = 255;
    }
  } else if (colorType === 4) {
    for (let i = 0, j = 0; i < unfiltered.length; i += 2, j += 4) {
      const g = unfiltered[i];
      rgba[j] = g;
      rgba[j + 1] = g;
      rgba[j + 2] = g;
      rgba[j + 3] = unfiltered[i + 1];
    }
  } else if (colorType === 3) {
    if (!palette) {
      throw new Error('Indexed PNG missing PLTE chunk');
    }
    for (let i = 0, j = 0; i < unfiltered.length; i += 1, j += 4) {
      const idx = unfiltered[i];
      const pIdx = idx * 3;
      rgba[j] = palette[pIdx] ?? 0;
      rgba[j + 1] = palette[pIdx + 1] ?? 0;
      rgba[j + 2] = palette[pIdx + 2] ?? 0;
      rgba[j + 3] = trns && idx < trns.length ? trns[idx] : 255;
    }
  }

  return { width, height, data: rgba };
}
