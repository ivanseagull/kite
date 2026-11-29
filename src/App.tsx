import { useEffect, useState } from 'react'

import Accounts from './Accounts'
import Chats from './Chats'
import Credentials from './Credentials'
import Unlock from './Unlock'
import { type Account, type VaultState, api } from './api'

export default function App() {
  const [vault, setVault] = useState<VaultState | null>(null)
  const [credentials, setCredentials] = useState<boolean | null>(null)
  const [open, setOpen] = useState<Account | null>(null)

  // The vault decides the whole screen: ask for a new password, ask for the
  // existing one, or go on to the accounts.
  useEffect(() => {
    api
      .vaultState()
      .then(setVault)
      .catch(() => setVault(null))
  }, [])

  // Asking takes an unlocked vault, so this waits for one.
  useEffect(() => {
    if (vault !== 'unlocked') return
    api
      .credentialsReady()
      .then(setCredentials)
      .catch(() => setCredentials(false))
  }, [vault])

  function lock() {
    setVault('locked')
    setCredentials(null)
    setOpen(null)
  }

  if (vault === null) return <Starting />

  if (vault !== 'unlocked') {
    return <Unlock creating={vault === 'missing'} onUnlocked={() => setVault('unlocked')} />
  }

  if (credentials === null) return <Starting />
  if (!credentials) return <Credentials onReady={() => setCredentials(true)} />

  if (open) return <Chats account={open} onBack={() => setOpen(null)} />

  return <Accounts onLocked={lock} onOpen={setOpen} />
}

function Starting() {
  return (
    <main className="gate">
      <p className="muted">Starting</p>
    </main>
  )
}
