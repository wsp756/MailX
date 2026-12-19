// P5.2: package the GPUI native UI as a standalone Windows folder.
// Builds gpui-desktop --release, stages the exe + tray icon, writes a version
// stamp and prints sha256. Kept separate from the Tauri/WebView installer so
// the two front-ends can be A/B compared side by side.
//
// Usage:
//   node scripts/package-native.mjs            -> stage target/native/gpui-desktop
//   node scripts/package-native.mjs --no-build -> stage from an existing release binary
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join, resolve } from 'node:path'

const root = resolve(import.meta.dirname, '..')
const { version } = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'))
const isWindows = process.platform === 'win32'
const exeName = isWindows ? 'gpui-desktop.exe' : 'gpui-desktop'
const releaseExe = join(root, 'target', 'release', exeName)
const stageDir = join(root, 'target', 'native', 'gpui-desktop')
const stampPath = join(stageDir, 'native-version.json')
const noBuild = process.argv.includes('--no-build')

function ensureCargoOnPath() {
  const probe = spawnSync(isWindows ? 'where' : 'which', ['cargo'], { encoding: 'utf8' })
  if (probe.status === 0 && probe.stdout.trim()) return
  const toolchains = join(homedir(), '.rustup', 'toolchains')
  if (!existsSync(toolchains)) return
  const bins = readdirSync(toolchains)
    .filter((name) => name.includes(isWindows ? 'windows-msvc' : 'windows-gnu'))
    .map((name) => join(toolchains, name, 'bin'))
    .filter((dir) => existsSync(join(dir, isWindows ? 'cargo.exe' : 'cargo')))
    .sort()
  if (bins.length) {
    const sep = isWindows ? ';' : ':'
    process.env.PATH = `${bins.at(-1)}${sep}${process.env.PATH ?? ''}`
  }
}

function run(label, command, args) {
  const started = Date.now()
  const result = spawnSync(command, args, { cwd: root, stdio: 'inherit', shell: false })
  const seconds = ((Date.now() - started) / 1000).toFixed(1)
  if (result.status !== 0) {
    throw new Error(`${label} 失败（退出码 ${result.status}，${seconds}s）`)
  }
  console.log(`[${label}] 完成（${seconds}s）`)
}

function main() {
  ensureCargoOnPath()
  if (!noBuild) {
    run('cargo build', 'cargo', ['build', '-p', 'gpui-desktop', '--release', '--offline'])
  }
  if (!existsSync(releaseExe)) {
    throw new Error(`找不到原生可执行文件：${releaseExe}`)
  }

  mkdirSync(stageDir, { recursive: true })
  const stagedExe = join(stageDir, exeName)
  copyFileSync(releaseExe, stagedExe)

  // 托盘图标是编译期通过 CARGO_MANIFEST_DIR 嵌入的，这里额外附带一份便于打包核验。
  const icon = join(root, 'gpui-desktop', 'assets', 'icon.ico')
  if (existsSync(icon)) copyFileSync(icon, join(stageDir, 'icon.ico'))

  const hash = createHash('sha256').update(readFileSync(stagedExe)).digest('hex')
  writeFileSync(
    stampPath,
    JSON.stringify(
      { frontEnd: 'gpui-native', version, exe: exeName, sha256: hash, builtAt: new Date().toISOString() },
      null,
      2,
    ),
  )

  console.log(`原生可执行：${stagedExe}`)
  console.log(`大小：${(statSync(stagedExe).size / 1024 / 1024).toFixed(2)} MiB`)
  console.log(`SHA-256：${hash}`)
  console.log('提示：默认使用隔离数据副本；要切换真实目录请用 npm run desktop:native:dev:real（先备份 + 关闭 WebView 版）。')
}

try {
  main()
} catch (error) {
  console.error(`[package-native] ${error.message}`)
  process.exit(1)
}
