// P5.1: launch the GPUI native UI with an explicit data directory.
// Usage:
//   node scripts/native-data.mjs copy        -> isolated verify-data copy (default)
//   node scripts/native-data.mjs real        -> real %APPDATA%/MailX (explicit opt-in)
//   node scripts/native-data.mjs <path>      -> arbitrary data directory
// Extra arguments after the mode are forwarded to gpui-desktop.

import { spawn } from 'node:child_process'
import path from 'node:path'

const [, , mode = 'copy', ...extra] = process.argv

let dataDir
if (mode === 'copy') {
  dataDir = process.env.MAILX_VERIFY_DATA_DIR || 'F:/GitHub/mailx-gpui-poc/verify-data'
} else if (mode === 'real') {
  const base = process.env.APPDATA || path.join(process.env.HOME || '', '.config')
  dataDir = path.join(base, 'MailX')
  console.warn(`[native-data] WARNING: using the real MailX data directory: ${dataDir}`)
  console.warn('[native-data] Close the WebView MailX first and keep a backup. Writes will affect your live profile.')
} else {
  dataDir = path.resolve(mode)
}

const child = spawn('cargo', ['run', '-p', 'gpui-desktop', '--', ...extra], {
  stdio: 'inherit',
  env: { ...process.env, MAILX_NATIVE_DATA_DIR: dataDir },
})

child.on('error', (error) => {
  console.error(`[native-data] failed to start cargo: ${error.message}`)
  process.exit(1)
})
child.on('exit', (code, signal) => {
  if (signal) process.kill(process.pid, signal)
  else process.exit(code ?? 0)
})
