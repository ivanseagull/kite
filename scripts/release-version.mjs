// npm run release:version 0.2.0
//
// Four files carry the version. The release workflow reads it back out of
// src-tauri/Cargo.toml, so they are not allowed to drift apart.

import { readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const NAME = 'kite'

const version = process.argv[2]
if (!/^\d+\.\d+\.\d+$/.test(version ?? '')) {
  console.error('usage: npm run release:version <major.minor.patch>')
  process.exit(1)
}

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const read = (name) => readFileSync(join(root, name), 'utf8')

const current = JSON.parse(read('package.json')).version
if (current === version) {
  console.error(`already at ${version}`)
  process.exit(1)
}

const pending = []

// The npm files are edited as data. The lock keeps the version twice and the
// second one sits deep enough that a regular expression tends to miss it.
for (const name of ['package.json', 'package-lock.json']) {
  const data = JSON.parse(read(name))
  data.version = version
  if (data.packages?.['']) data.packages[''].version = version
  // npm writes these with two spaces and a closing newline.
  pending.push([name, JSON.stringify(data, null, 2) + '\n'])
}

// The Cargo files belong to Cargo, so these are single replacements rather
// than a reformat. Only this crate: kite-core keeps its own version.
const cargo = [
  ['src-tauri/Cargo.toml', /^(version = )"[^"]*"/m],
  ['Cargo.lock', new RegExp(`(name = "${NAME}"\\nversion = )"[^"]*"`)],
]

for (const [name, pattern] of cargo) {
  const before = read(name)
  if (!pattern.test(before)) {
    console.error(`${name} has no version to set`)
    process.exit(1)
  }
  pending.push([name, before.replace(pattern, (_, head) => `${head}"${version}"`)])
}

// Nothing is written until all four are known to be good, so a failure
// halfway cannot leave the files disagreeing.
for (const [name, text] of pending) writeFileSync(join(root, name), text)

console.log(`${current} -> ${version}`)
