import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'

export default function App() {
  const [version, setVersion] = useState<string | null>(null)

  // Round trip to the Rust side, so a broken bridge shows up immediately.
  useEffect(() => {
    invoke<string>('version')
      .then(setVersion)
      .catch(() => setVersion(null))
  }, [])

  return (
    <main className="shell">
      <h1>Kite</h1>
      <p className="tagline">Many Telegram accounts in one desktop app.</p>
      <p className="version">{version ? `v${version}` : 'not connected to the core'}</p>
    </main>
  )
}
