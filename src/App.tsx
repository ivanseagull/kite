import { useEffect, useState } from 'react'

import Accounts from './Accounts'
import Batches from './Batches'
import Chats from './Chats'
import Credentials from './Credentials'
import Groups from './Groups'
import Tasks from './Tasks'
import Unlock from './Unlock'
import { type Account, type VaultState, api } from './api'

// An account is looked at one screen at a time.
type Open = { account: Account; screen: 'chats' | 'tasks' }

export default function App() {
  const [vault, setVault] = useState<VaultState | null>(null)
  const [credentials, setCredentials] = useState<boolean | null>(null)
  const [open, setOpen] = useState<Open | null>(null)
  const [groups, setGroups] = useState(false)
  const [batches, setBatches] = useState(false)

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
    setGroups(false)
    setBatches(false)
  }

  if (vault === null) return <Starting />

  if (vault !== 'unlocked') {
    return <Unlock creating={vault === 'missing'} onUnlocked={() => setVault('unlocked')} />
  }

  if (credentials === null) return <Starting />
  if (!credentials) return <Credentials onReady={() => setCredentials(true)} />

  if (groups) return <Groups onBack={() => setGroups(false)} />
  if (batches) return <Batches onBack={() => setBatches(false)} />

  if (open?.screen === 'chats') {
    return <Chats account={open.account} onBack={() => setOpen(null)} />
  }

  if (open?.screen === 'tasks') {
    return <Tasks account={open.account} onBack={() => setOpen(null)} />
  }

  return (
    <Accounts
      onLocked={lock}
      onGroups={() => setGroups(true)}
      onBatches={() => setBatches(true)}
      onOpen={(account, screen) => setOpen({ account, screen })}
    />
  )
}

function Starting() {
  return (
    <main className="gate">
      <p className="muted">Starting</p>
    </main>
  )
}
