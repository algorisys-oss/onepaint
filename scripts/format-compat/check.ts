// Is a drawing the same after onepaint opens and saves it? happypaint's own
// writer makes a file with every feature, its own reader opens both copies,
// and every field and pixel is compared:
//   scripts/format-compat/run.sh
//
//   bun check.ts make DIR          write the every-feature file
//   bun check.ts compare A B       compare the files both folders hold
import { deflateSync, inflateSync } from 'node:zlib';
import { readdirSync } from 'node:fs';
import { join } from 'node:path';

const HP = join(import.meta.dir, '../../../happypaint/frontend/src');
const { decodeHappyPaint, encodeHappyPaint } = await import(`${HP}/storage/happypaint-file.ts`);
const { crc32 } = await import(`${HP}/storage/crc32.ts`);
const tileFloat = await import(`${HP}/storage/tile-float.ts`);
const { DEFAULT_COLOR_DEPTH } = await import(`${HP}/engine/renderer/gl-utils.ts`);
const { tileKeyToRect } = await import(`${HP}/engine/history/tile-grid.ts`);

type Any = any;
const APP = (await Bun.file(join(HP, '../package.json')).json()).version;

function png(w: number, h: number, f: (x: number, y: number) => number[]): Blob {
  const raw = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) raw.set(f(x, y), y * (w * 4 + 1) + 1 + x * 4);
  const chunk = (t: string, d: Uint8Array) => {
    const b = Buffer.alloc(d.length + 12);
    b.writeUInt32BE(d.length, 0); b.write(t, 4, 'latin1'); b.set(d, 8);
    b.writeUInt32BE(crc32(new Uint8Array(b.subarray(4, 8 + d.length))) >>> 0, 8 + d.length);
    return b;
  };
  const ihdr = Buffer.alloc(13); ihdr.writeUInt32BE(w, 0); ihdr.writeUInt32BE(h, 4); ihdr.set([8, 6, 0, 0, 0], 8);
  return new Blob([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', deflateSync(raw)), chunk('IEND', new Uint8Array())], { type: 'image/png' });
}

/** Any PNG these files hold, as RGBA bytes (16-bit samples keep the high byte). */
function unpng(b: Uint8Array): { w: number; h: number; px: Uint8Array } {
  const dv = new DataView(b.buffer, b.byteOffset, b.byteLength);
  const w = dv.getUint32(16), h = dv.getUint32(20), depth = b[24], type = b[25];
  const n = ({ 0: 1, 2: 3, 4: 2, 6: 4 } as Any)[type];
  if (!n || depth < 8 || b[28]) throw new Error(`png type ${type} depth ${depth}`);
  const idat: Uint8Array[] = [];
  for (let o = 8; o < b.length; ) {
    const len = dv.getUint32(o);
    if (String.fromCharCode(...b.subarray(o + 4, o + 8)) === 'IDAT') idat.push(b.subarray(o + 8, o + 8 + len));
    o += len + 12;
  }
  const raw = inflateSync(Buffer.concat(idat)), bpp = (n * depth) / 8, row = w * bpp, cur = Buffer.alloc(row * h);
  for (let y = 0; y < h; y++) {
    const ft = raw[y * (row + 1)];
    for (let i = 0; i < row; i++) {
      const a = i >= bpp ? cur[y * row + i - bpp] : 0, u = y ? cur[(y - 1) * row + i] : 0, c = i >= bpp && y ? cur[(y - 1) * row + i - bpp] : 0;
      const p = a + u - c, pa = Math.abs(p - a), pu = Math.abs(p - u), pc = Math.abs(p - c);
      const add = [0, a, u, (a + u) >> 1, pa <= pu && pa <= pc ? a : pu <= pc ? u : c][ft];
      cur[y * row + i] = raw[y * (row + 1) + 1 + i] + add;
    }
  }
  const px = new Uint8Array(w * h * 4), s = depth / 8;
  for (let i = 0; i < w * h; i++) {
    const at = (k: number) => cur[i * bpp + k * s];
    px.set(n < 3 ? [at(0), at(0), at(0), n === 2 ? at(1) : 255] : [at(0), at(1), at(2), n === 4 ? at(3) : 255], i * 4);
  }
  return { w, h, px };
}

const lin = (v: number) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);

type Part = { x: number; y: number; blob: Blob; fmt?: string };
type Kind = 'colour' | 'coverage' | 'relief';
type Image = { x: number; y: number; w: number; h: number; px: Float32Array };

/** The parts as one image over `area`. Colour is premultiplied, and linear for
 *  a float drawing, so that a PNG and a float tile of the same paint compare. */
async function paint(parts: Part[], area: Omit<Image, 'px'>, kind: Kind, float: boolean): Promise<Image> {
  const px = new Float32Array(area.w * area.h * 4);
  const curve = Float32Array.from({ length: 256 }, (_, i) => (float ? lin(i / 255) : i / 255));
  for (const p of parts) {
    const t = p.fmt ? await tileFloat.decodeFloatTile(p.blob) : unpng(new Uint8Array(await p.blob.arrayBuffer()));
    const [w, h, d] = p.fmt ? [t.width, t.height, t.pixels] : [t.w, t.h, t.px];
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const ox = p.x + x - area.x, oy = p.y + y - area.y;
        if (ox < 0 || oy < 0 || ox >= area.w || oy >= area.h) continue;
        const i = (y * w + x) * 4, o = (oy * area.w + ox) * 4;
        if (p.fmt) for (let c = 0; c < 4; c++) px[o + c] = d[i + c];
        else if (kind === 'coverage') px[o] = d[i];
        else if (kind === 'relief') px[o] = d[i] * 256 + d[i + 1];
        else {
          const alpha = d[i + 3] / 255;
          for (let c = 0; c < 3; c++) px[o + c] = curve[d[i + c]] * alpha;
          px[o + 3] = alpha;
        }
      }
    }
  }
  return { ...area, px };
}

/** 8-bit colour is stored straight: half a step of rounding is not a change. */
function pixelsDiffer(a: Image, b: Image, kind: Kind, float: boolean): string | null {
  // Both apps hold relief as half floats, good to one part in 2048.
  const allowed = (v: number) => (kind === 'coverage' ? 0 : kind === 'relief' ? v / 2048 : float ? 1e-3 : 0.51 / 255);
  let worst = 0, n = 0;
  for (let i = 0; i < a.px.length; i++) {
    const d = Math.abs(a.px[i] - b.px[i]);
    if (!(d <= allowed(a.px[i]))) n++;
    if (!(d <= worst)) worst = d;
  }
  return n ? `${n} of ${a.px.length} samples differ, by up to ${worst.toPrecision(3)}` : null;
}

/** Paths where two JSON values differ. Absent, null, false and "nothing in it"
 *  mean the same to the reader. */
function diff(a: Any, b: Any, at = ''): string[] {
  const none = (v: Any) => v == null || v === false;
  if (none(a) && none(b)) return [];
  if (typeof a === 'object' && typeof b === 'object' && a && b) {
    return [...new Set([...Object.keys(a), ...Object.keys(b)])].flatMap((k) => diff(a[k], b[k], `${at}.${k}`));
  }
  if (typeof a === 'number' && typeof b === 'number' && Math.abs(a - b) <= 1e-6 * Math.max(1, Math.abs(a))) return [];
  return a === b ? [] : [`${at}: ${JSON.stringify(a)?.slice(0, 80)} became ${JSON.stringify(b)?.slice(0, 80)}`];
}

async function manifest(f: Blob): Promise<Any> {
  const u = new Uint8Array(await f.arrayBuffer()), dv = new DataView(u.buffer);
  const [from, len] = dv.getUint16(4, true) > 11 ? [dv.getUint32(8, true), dv.getUint32(12, true)] : [12, dv.getUint32(8, true)];
  return JSON.parse(await new Response(new Blob([u.slice(from, from + len)]).stream().pipeThrough(new DecompressionStream('deflate-raw'))).text());
}

const PARTS = ['png', 'bbox', 'tiles', 'maskPng', 'maskTiles', 'heightPng', 'heightTiles', 'overflow', 'children', 'psd'];

async function compareNodes(a: Any[], b: Any[], A: Any, B: Any, at: string): Promise<string[]> {
  if (a.length !== b.length) return [`${at}: ${a.length} layers became ${b.length}`];
  const out: string[] = [];
  for (let i = 0; i < a.length; i++) {
    const [m, n] = [a[i], b[i]], here = `${at}/${m.name}`;
    const strip = (x: Any) => Object.fromEntries(Object.entries(x).filter(([k]) => !PARTS.includes(k)));
    out.push(...diff(strip(m), strip(n), here));
    const float = [A, B].some((d) => d.meta.depth && d.meta.depth.includes('float'));
    const tiles = (d: Any, t: Any[] | undefined) => (t ?? []).map((t) => ({ ...tileKeyToRect(t.key, d.width, d.height), blob: t.png, fmt: t.fmt }));
    const colour = (d: Any, x: Any) => [...tiles(d, x.tiles), ...(x.png ? [{ x: x.bbox.x, y: x.bbox.y, blob: x.png }] : [])];
    const whole = (d: Any, t: Any, p: Any) => [...tiles(d, t), ...(p ? [{ x: 0, y: 0, blob: p }] : [])];
    const off = (x: Any) => [
      ...(x.overflow?.tiles ?? []).map((t: Any) => ({ x: t.x * 256, y: t.y * 256, blob: t.png, fmt: x.overflow.fmt })),
      ...(x.overflow?.png ? [{ x: x.overflow.rect.x, y: x.overflow.rect.y, blob: x.overflow.png, fmt: x.overflow.fmt }] : []),
    ];
    const canvas = { x: 0, y: 0, w: A.width, h: A.height };
    const rects = [m, n].flatMap((x) => (x.overflow ? [x.overflow.rect] : []));
    const [l, t] = [Math.min(...rects.map((r) => r.x)), Math.min(...rects.map((r) => r.y))];
    const around = rects.length ? { x: l, y: t, w: Math.max(...rects.map((r) => r.x + r.width)) - l, h: Math.max(...rects.map((r) => r.y + r.height)) - t } : { x: 0, y: 0, w: 0, h: 0 };
    const pairs: [string, Kind, Omit<Image, 'px'>, Part[], Part[]][] = [
      ['pixels', 'colour', canvas, colour(A, m), colour(B, n)],
      ['mask', 'coverage', canvas, whole(A, m.maskTiles, m.maskPng), whole(B, n.maskTiles, n.maskPng)],
      ['relief', 'relief', canvas, whole(A, m.heightTiles, m.heightPng), whole(B, n.heightTiles, n.heightPng)],
      ['off-canvas pixels', 'colour', around, off(m), off(n)],
    ];
    if (!!(m.maskTiles ?? m.maskPng) !== !!(n.maskTiles ?? n.maskPng)) out.push(`${here}: mask came or went`);
    for (const [what, kind, area, p, q] of pairs) {
      if (!p.length && !q.length) continue;
      const d = pixelsDiffer(await paint(p, area, kind, float), await paint(q, area, kind, float), kind, float);
      if (d) out.push(`${here} ${what}: ${d}`);
    }
    if (m.psd || n.psd) {
      const raw = async (x: Any) => (x.psd ? Buffer.from(await x.psd.raw.arrayBuffer()).toString('hex') : null);
      if ((await raw(m)) !== (await raw(n))) out.push(`${here}: PSD record changed`);
    }
    if (m.children || n.children) out.push(...(await compareNodes(m.children ?? [], n.children ?? [], A, B, here)));
  }
  return out;
}

async function compare(dirA: string, dirB: string): Promise<void> {
  let bad = 0;
  for (const name of readdirSync(dirA).filter((f) => f.endsWith('.happypaint')).sort()) {
    const other = Bun.file(join(dirB, name));
    if (!(await other.exists())) { console.log(`FAIL ${name}: onepaint did not open it`); bad++; continue; }
    const [fa, fb] = [Bun.file(join(dirA, name)), other];
    let problems: string[];
    try {
      const [a, b] = [await decodeHappyPaint(fa), await decodeHappyPaint(fb)];
      const meta = async (d: Any) => {
        const { writtenBy: _w, brushAssets, psd, ...m } = d.meta;
        const hex = async (x: Blob) => Buffer.from(await x.arrayBuffer()).toString('hex');
        // happypaint opens a file that names no depth at its default.
        m.depth ??= DEFAULT_COLOR_DEPTH;
        return { ...m, assets: await Promise.all((brushAssets ?? []).map(async (x: Any) => ({ ...x, data: await hex(x.data) }))), ...(psd ? { psd: { ...psd, shell: await hex(psd.shell) } } : {}) };
      };
      problems = [...diff(await meta(a), await meta(b), 'document'), ...(await compareNodes(a.nodes, b.nodes, a, b, 'layers'))];
      // What this happypaint's reader does not know must survive too.
      const [ma, mb] = [await manifest(fa), await manifest(fb)];
      const unknown = (x: Any) => ({ doc: x.doc?.futureField, nodes: JSON.stringify(x.nodes).match(/"futureField":\w+/g)?.sort() });
      problems.push(...diff(unknown(ma), unknown(mb), 'unknown fields'));
    } catch (e) { problems = [`happypaint's reader: ${e}`]; }
    console.log(problems.length ? `FAIL ${name}` : `ok   ${name}`);
    for (const p of problems.slice(0, 12)) console.log(`     ${p}`);
    if (problems.length) bad++;
  }
  process.exit(bad ? 1 : 0);
}

/** Add fields that no version knows yet, as a later happypaint might. */
async function withUnknown(f: Blob): Promise<Blob> {
  const m = await manifest(f), u = new Uint8Array(await f.arrayBuffer()), old = new DataView(u.buffer);
  const chunks = u.slice(20 + old.getUint32(12, true));
  m.doc.futureField = { a: [1] };
  const mark = (n: Any) => { n.futureField = true; for (const p of n.paths ?? []) p.futureField = 7; (n.children ?? []).forEach(mark); };
  m.nodes.forEach(mark);
  const z = new Uint8Array(await new Response(new Blob([JSON.stringify(m)]).stream().pipeThrough(new CompressionStream('deflate-raw'))).arrayBuffer());
  const head = u.slice(0, 20), dv = new DataView(head.buffer);
  dv.setUint32(12, z.length, true); dv.setUint32(16, 0, true);
  const sealed = new Uint8Array(20 + z.length); sealed.set(head); sealed.set(z, 20);
  dv.setUint32(16, crc32(sealed), true);
  return new Blob([head, z, chunks]);
}

/** One drawing using every field the writer knows, on both kinds of node. */
async function make(dir: string): Promise<void> {
  const W = 300, H = 280;
  // Column in the high half, row in the low one.
  const KEYS = [0, 1, 65536, 65537];
  const hash = (s: string) => s.padEnd(16, '0');
  const tile = (key: number, seed: number) => ({ key, hash: hash(`t${key}${seed}`), png: png(key >>> 16 ? W - 256 : 256, key & 1 ? H - 256 : 256, (x, y) => [(x * seed) & 255, y & 255, (x ^ y) & 255, (x + y) % 5 ? 255 : (x * 3) & 255]) });
  const relief = (key: number) => ({ key, hash: hash(`h${key}`), png: png(key >>> 16 ? W - 256 : 256, key & 1 ? H - 256 : 256, (x, y) => [x & 31, y & 255, 0, 255]) });
  const cover = (key: number) => ({ key, hash: hash(`m${key}`), png: png(key >>> 16 ? W - 256 : 256, key & 1 ? H - 256 : 256, (x) => [x & 255, x & 255, x & 255, 255]) });
  const base = (id: string, more: Any = {}): Any => ({ id, name: id, visible: true, opacity: 1, blendMode: 'normal', ...more });
  const box = (x: number, id: string, more: Any = {}) => ({
    id, subpaths: [{ closed: true, anchors: [{ x, y: 10 }, { x: x + 40, y: 10, outX: 5, outY: 6 }, { x: x + 40, y: 60, inX: -3, inY: 2 }, { x, y: 60 }] }],
    fill: { color: '#336699', opacity: 0.5 }, stroke: { color: '#112233', width: 3, opacity: 1 }, ...more,
  });
  const brush = { id: 'b1', name: 'Fence', kind: 'scatter', w: 20, h: 10, colorize: 'tint', flip: true, spacing: 1.5, scatter: 0.5, sizeJitter: 0.25, turn: 30, upright: true,
    shapes: [{ subpaths: [{ closed: true, anchors: [{ x: 0, y: -5, kind: 'corner' }, { x: 20, y: 0, kind: 'corner' }, { x: 0, y: 5, kind: 'corner' }] }], fill: { color: [0, 0, 0], opacity: 1 } }] };
  const range = { src: [10, 40, 200, 255], dst: [0, 0, 128, 250] };
  const nodes = [
    base('paint', { opacity: 0.63, blendMode: 'multiply', clipped: true, locked: true, alphaLock: true, metallic: 0.4, inheritAlpha: true, holdFrames: 3, animStart: 2, animRole: 'background', colorLabel: 'red',
      maskEnabled: false, maskDensity: 0.7, maskFeather: 4, blendIf: [range, range, range, range], knockout: 'shallow',
      vectorMask: { paths: [{ closed: true, knots: [[1, 2, 1, 2, 3, 4], [30, 2, 30, 2, 31, 5], [9, 40, 9, 40, 9, 41]] }], invert: true, disabled: true, unlinked: true },
      tiles: KEYS.map((k) => tile(k, 3)), maskTiles: KEYS.map(cover), heightTiles: [0, 65537].map(relief),
      overflow: { rect: { x: -100, y: -20, width: 90, height: 60 }, tiles: [{ x: -1, y: -1, png: png(256, 256, (x, y) => (x > 156 && x < 246 && y > 236 ? [200, x & 255, 9, 255] : [0, 0, 0, 0])) }] },
      filters: [{ id: 'f1', kind: 'gaussian-blur', enabled: false, params: { radius: 3 } }], styles: { enabled: true, effects: [] } }),
    base('group', { opacity: 0.5, blendMode: 'pass-through', animTrack: true, collapsed: true, colorLabel: 'violet', holdFrames: 2,
      panel: { outline: [{ x: 0, y: 0 }, { x: 100, y: 0 }, { x: 100, y: 80 }], gutter: 16, border: 4, borderColor: '#010203' },
      children: [base('border', { panelBorder: true, paths: [box(5, 's0')] }), base('hidden child', { visible: false, tiles: [tile(0, 7)] })] }),
    base('shapes', { paths: [box(10, 's1', { fillRule: 'evenodd', hidden: true, locked: true, opacity: 0.4, blend: 'multiply' }), box(70, 's2', { labelFor: 's1', symbol: { id: 'sym1', version: 1 } }), box(130, 's3'), box(190, 's4', { stroke: { kind: 'plain', brushId: 'p', size: 9, color: [1, 0, 0], opacity: 0.5, seed: 7, art: brush } })],
      vectorTree: [{ kind: 'group', group: { id: 'g1', name: 'Pair', clip: true, hidden: true, locked: true }, children: [{ kind: 'shape', id: 's1' }, { kind: 'shape', id: 's2' }] }, { kind: 'shape', id: 's3' }, { kind: 'shape', id: 's4' }] }),
    base('adjust', { adjustmentKind: 'hue-saturation', adjustmentParams: { hue: 20, saturation: -0.3, lightness: 0.1 } }),
  ];
  const meta: Any = {
    id: 'every', name: 'Every field ✓', width: W, height: H, dpi: 144, depth: '8-bit', colorSpace: 'display-p3', paper: { grainId: 'canvas', scale: 1.5, strength: 0.6 }, wetModel: 2, pigmentModel: 2,
    animation: { enabled: true, fps: 12, mode: 'loop' }, guides: { grid: { enabled: true, size: 32, subdivisions: 4, snap: true, color: '#123456' }, lines: [{ id: 'l1', x: 5, y: 6, angle: 0.5, locked: true }], rulers: true, units: 'mm', lineColor: '#00ffff' },
    savedSelections: [{ id: 'sel', name: 'Sky', w: W, h: H, rle: `0,${W * H}` }], artboards: [{ id: 'a1', name: 'One', x: 0, y: 0, width: 100, height: 90 }],
    symbols: [{ id: 'sym1', name: 'Leaf', version: 1, paths: [box(0, 'q')] }], swatches: [{ id: 'w1', name: 'Brand', color: '#abcdef' }], artBrushes: [brush],
    brushAssets: [{ kind: 'tip', id: 'custom-tip', name: 'Tip', data: new Blob([new Uint8Array(64 * 64).map((_, i) => i & 255)]) }],
    fontLinks: [{ family: 'Foo', label: 'Foo', url: 'https://example.com/foo.css' }], embedFonts: false, createdWith: '0.200.0', createdAt: 1000, updatedAt: 2000,
  };
  await Bun.write(join(dir, 'every-field.happypaint'), await withUnknown(await encodeHappyPaint(meta, nodes, null, APP)));
  await Bun.write(join(dir, 'every-field-16f.happypaint'), await encodeHappyPaint({ ...meta, id: 'f', depth: '16-bit-float', colorSpace: 'srgb' }, nodes, null, APP));
}

const [cmd, a, b] = process.argv.slice(2);
if (cmd === 'make') await make(a);
else if (cmd === 'compare') await compare(a, b);
else throw new Error('make DIR | compare A B');
