#!/usr/bin/env node
// Draws the app mark into src-tauri/icons/source.png and hands it to the Tauri
// CLI, which writes every size and format the bundler needs.
//
// The mark is drawn in code rather than committed as a binary so it stays
// reviewable in a diff and needs no image library.
//
// Usage: npm run icons

import { execFileSync } from 'node:child_process'
import { deflateSync } from 'node:zlib'
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const SIZE = 1024
const SAMPLES = 3 // per axis, so 9 samples a pixel

const root = join(dirname(fileURLToPath(import.meta.url)), '..')
const iconsDir = join(root, 'src-tauri', 'icons')
const source = join(iconsDir, 'source.png')

// The mark: a kite seen head on, drawn as two triangles meeting at the spine.
const KITE = [
  [0.5, 0.17], // nose
  [0.25, 0.45], // left corner
  [0.5, 0.85], // tail end
  [0.75, 0.45], // right corner
]

const BACKDROP_TOP = [0x4f, 0x7d, 0xf3]
const BACKDROP_BOTTOM = [0x2b, 0x45, 0xc4]
const CORNER_RADIUS = 0.22

function insidePolygon(x, y, points) {
  let inside = false
  for (let i = 0, j = points.length - 1; i < points.length; j = i++) {
    const [xi, yi] = points[i]
    const [xj, yj] = points[j]
    const straddles = yi > y !== yj > y
    if (straddles && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside
  }
  return inside
}

// A rounded square, so the mark keeps its shape on platforms that do not mask.
function insideBackdrop(x, y) {
  const r = CORNER_RADIUS
  const cx = Math.min(Math.max(x, r), 1 - r)
  const cy = Math.min(Math.max(y, r), 1 - r)
  const dx = x - cx
  const dy = y - cy
  return dx * dx + dy * dy <= r * r
}

// The spine and spar, left as gaps in the white so the mark reads at 32px.
function onStruts(x, y) {
  const width = 0.012
  const spine = Math.abs(x - 0.5) < width && y > 0.17 && y < 0.85
  const spar = Math.abs(y - 0.45) < width && x > 0.25 && x < 0.75
  return spine || spar
}

function sample(x, y) {
  if (!insideBackdrop(x, y)) return [0, 0, 0, 0]

  const t = y
  const backdrop = [
    Math.round(BACKDROP_TOP[0] + (BACKDROP_BOTTOM[0] - BACKDROP_TOP[0]) * t),
    Math.round(BACKDROP_TOP[1] + (BACKDROP_BOTTOM[1] - BACKDROP_TOP[1]) * t),
    Math.round(BACKDROP_TOP[2] + (BACKDROP_BOTTOM[2] - BACKDROP_TOP[2]) * t),
    255,
  ]

  if (!insidePolygon(x, y, KITE)) return backdrop
  if (onStruts(x, y)) return backdrop
  return [255, 255, 255, 255]
}

function render() {
  const pixels = Buffer.alloc(SIZE * SIZE * 4)
  const step = 1 / (SIZE * SAMPLES)

  for (let py = 0; py < SIZE; py++) {
    for (let px = 0; px < SIZE; px++) {
      let r = 0
      let g = 0
      let b = 0
      let a = 0
      for (let sy = 0; sy < SAMPLES; sy++) {
        for (let sx = 0; sx < SAMPLES; sx++) {
          const x = (px + (sx + 0.5) / SAMPLES) / SIZE
          const y = (py + (sy + 0.5) / SAMPLES) / SIZE
          const [sr, sg, sb, sa] = sample(x, y)
          // Weight colour by coverage, so transparent samples do not darken edges.
          r += sr * sa
          g += sg * sa
          b += sb * sa
          a += sa
        }
      }
      const offset = (py * SIZE + px) * 4
      if (a > 0) {
        pixels[offset] = Math.round(r / a)
        pixels[offset + 1] = Math.round(g / a)
        pixels[offset + 2] = Math.round(b / a)
      }
      pixels[offset + 3] = Math.round(a / (SAMPLES * SAMPLES))
    }
  }
  void step
  return pixels
}

const CRC_TABLE = (() => {
  const table = new Int32Array(256)
  for (let n = 0; n < 256; n++) {
    let c = n
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
    table[n] = c
  }
  return table
})()

function crc32(buffer) {
  let c = -1
  for (const byte of buffer) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8)
  return (c ^ -1) >>> 0
}

function chunk(type, body) {
  const length = Buffer.alloc(4)
  length.writeUInt32BE(body.length)
  const typed = Buffer.concat([Buffer.from(type, 'ascii'), body])
  const crc = Buffer.alloc(4)
  crc.writeUInt32BE(crc32(typed))
  return Buffer.concat([length, typed, crc])
}

function encodePng(pixels) {
  const header = Buffer.alloc(13)
  header.writeUInt32BE(SIZE, 0)
  header.writeUInt32BE(SIZE, 4)
  header[8] = 8 // bit depth
  header[9] = 6 // truecolour with alpha
  // compression, filter and interlace methods: the only ones PNG defines

  // Every scanline is prefixed with its filter type; 0 means store as is.
  const raw = Buffer.alloc(SIZE * (SIZE * 4 + 1))
  for (let y = 0; y < SIZE; y++) {
    raw[y * (SIZE * 4 + 1)] = 0
    pixels.copy(raw, y * (SIZE * 4 + 1) + 1, y * SIZE * 4, (y + 1) * SIZE * 4)
  }

  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ])
}

mkdirSync(iconsDir, { recursive: true })
writeFileSync(source, encodePng(render()))
console.log(`wrote ${source}`)

execFileSync('npx', ['tauri', 'icon', source], { cwd: root, stdio: 'inherit' })
