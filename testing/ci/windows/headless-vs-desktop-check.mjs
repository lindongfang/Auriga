// DESK-001：无头 auri 与桌面 auri-desktop 分离构建依赖树及只读 PE 导入表比对脚本。
// 严格只读解析 PE 文件头与导入目录表，绝不加载或运行待核二进制。
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import assert from 'node:assert/strict'

const root = fileURLToPath(new URL('../../../', import.meta.url))
const targetDef = process.env.AURIGA_HEADLESS_TARGET_DIR || process.env.CARGO_TARGET_DIR || join(root, 'target')
const targetDesk = process.env.AURIGA_DESKTOP_TARGET_DIR || targetDef

function runCargo(args, targetDir) {
  const res = spawnSync('cargo', args, {
    cwd: root,
    encoding: 'utf8',
    timeout: 600000,
    env: { ...process.env, CARGO_TARGET_DIR: targetDir },
  })
  if (res.error) throw res.error
  assert.equal(res.status, 0, `cargo ${args.join(' ')} failed:\n${res.stderr}`)
  return res.stdout
}

function rvaToOffset(sections, rva) {
  for (const s of sections) {
    const size = Math.max(s.virtualSize, s.rawSize)
    if (rva >= s.virtualAddr && rva < s.virtualAddr + size) {
      return s.rawPtr + (rva - s.virtualAddr)
    }
  }
  throw new Error(`unmapped RVA 0x${rva.toString(16)}`)
}

function readCString(buf, offset) {
  let end = offset
  while (end < buf.length && buf[end] !== 0) end += 1
  return buf.subarray(offset, end).toString('ascii')
}

function parsePeReadOnly(filePath) {
  assert.ok(existsSync(filePath), `binary not found: ${filePath}`)
  const buf = readFileSync(filePath)
  assert.ok(buf.length > 0x100 && buf.toString('ascii', 0, 2) === 'MZ', 'invalid MZ header')
  const pe = buf.readUInt32LE(0x3c)
  assert.equal(buf.readUInt32LE(pe), 0x4550, 'invalid PE signature')
  const machine = buf.readUInt16LE(pe + 4)
  assert.equal(machine, 0x8664, 'expected x64 PE')
  const numSections = buf.readUInt16LE(pe + 6)
  const optHeaderSize = buf.readUInt16LE(pe + 20)
  const optOffset = pe + 24
  const magic = buf.readUInt16LE(optOffset)
  assert.equal(magic, 0x20b, 'expected PE32+ (64-bit)')
  const subsystem = buf.readUInt16LE(optOffset + 68)

  const sectionsOffset = optOffset + optHeaderSize
  const sections = []
  for (let i = 0; i < numSections; i += 1) {
    const off = sectionsOffset + i * 40
    sections.push({
      virtualSize: buf.readUInt32LE(off + 8),
      virtualAddr: buf.readUInt32LE(off + 12),
      rawSize: buf.readUInt32LE(off + 16),
      rawPtr: buf.readUInt32LE(off + 20),
    })
  }

  // PE32+ DataDirectory[1] = Import Table (offset 112 + 8 = 120)
  const importRva = buf.readUInt32LE(optOffset + 120)
  const importSize = buf.readUInt32LE(optOffset + 124)
  assert.ok(importRva > 0 && importSize > 0, 'missing PE import directory')

  const imports = new Set()
  let descOff = rvaToOffset(sections, importRva)
  while (descOff + 20 <= buf.length) {
    const origFirstThunk = buf.readUInt32LE(descOff)
    const nameRva = buf.readUInt32LE(descOff + 12)
    const firstThunk = buf.readUInt32LE(descOff + 16)
    if (origFirstThunk === 0 && nameRva === 0 && firstThunk === 0) break
    const nameOff = rvaToOffset(sections, nameRva)
    imports.add(readCString(buf, nameOff).toLowerCase())
    descOff += 20
  }

  const sortedImports = [...imports].sort()
  assert.ok(sortedImports.includes('kernel32.dll'), 'imports must include kernel32.dll')
  return { filePath, machine: 'x64', subsystem, imports: sortedImports }
}

// 1) 核验无头 auri 零 GUI 依赖树
const headlessTree = runCargo(
  ['tree', '-p', 'auriga-node', '--edges', 'normal', '--locked', '--offline'],
  targetDef,
)
for (const forbidden of [/\btauri\b/i, /\bwry\b/i, /\btao\b/i, /\bgtk\b/i, /\bwebkit\b/i]) {
  assert.doesNotMatch(headlessTree, forbidden, `headless auri tree leaked GUI dep: ${forbidden}`)
}

// 2) 核验桌面 auri-desktop 独立依赖树
const desktopTree = runCargo(
  ['tree', '-p', 'auriga-desktop', '--edges', 'normal', '--locked', '--offline'],
  targetDesk,
)
assert.match(desktopTree, /\btauri\b/i, 'desktop tree must include tauri')

const isRelease = process.argv.includes('--release')
const profileDir = isRelease ? 'release' : 'debug'
const buildArgs = isRelease ? ['build', '--release'] : ['build']

// 3) 独立构建两个二进制（复用隔离目标目录）
runCargo([...buildArgs, '-p', 'auriga-node', '--bin', 'auri', '--locked', '--offline'], targetDef)
runCargo([...buildArgs, '-p', 'auriga-desktop', '--bin', 'auri-desktop', '--locked', '--offline'], targetDesk)

const auriExe = join(targetDef, profileDir, 'auri.exe')
const desktopExe = join(targetDesk, profileDir, 'auri-desktop.exe')

// 4) 纯只读 PE 头与导入表比对
const headlessPe = parsePeReadOnly(auriExe)
const desktopPe = parsePeReadOnly(desktopExe)

assert.equal(headlessPe.subsystem, 3, 'headless auri.exe must be Windows CUI (Subsystem=3)')
// auri_desktop.rs 仅在 not(debug_assertions) (Release) 启用 windows_subsystem = "windows" (Subsystem=2)
const expectedDesktopSubsystem = isRelease ? 2 : 3
assert.equal(
  desktopPe.subsystem,
  expectedDesktopSubsystem,
  `auri-desktop.exe (${profileDir}) expected Subsystem=${expectedDesktopSubsystem}`,
)

const forbiddenGuiDlls = ['dwmapi.dll', 'gdi32.dll', 'comctl32.dll', 'imm32.dll', 'msimg32.dll', 'webview2loader.dll']
for (const dll of forbiddenGuiDlls) {
  assert.ok(!headlessPe.imports.includes(dll), `headless auri.exe must not import GUI DLL: ${dll}`)
}
const desktopOnlyDlls = desktopPe.imports.filter(dll => !headlessPe.imports.includes(dll))
assert.ok(
  desktopOnlyDlls.some(dll => ['gdi32.dll', 'dwmapi.dll', 'comctl32.dll', 'ole32.dll', 'shell32.dll'].includes(dll)),
  `desktop binary expected desktop GUI DLL imports beyond headless: ${JSON.stringify(desktopOnlyDlls)}`,
)

console.log(JSON.stringify({
  check: 'DESK-001',
  profile: profileDir,
  headless: { subsystem: headlessPe.subsystem, importCount: headlessPe.imports.length, imports: headlessPe.imports },
  desktop: { subsystem: desktopPe.subsystem, importCount: desktopPe.imports.length, desktopOnlyDlls },
  status: 'passed',
}, null, 2))
