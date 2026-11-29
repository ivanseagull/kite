import { useState, type FormEvent } from 'react'

import { api, message } from './api'

type Props = {
  creating: boolean
  onUnlocked: () => void
}

export default function Unlock({ creating, onUnlocked }: Props) {
  const [password, setPassword] = useState('')
  const [repeat, setRepeat] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  async function submit(event: FormEvent) {
    event.preventDefault()

    if (creating && password !== repeat) {
      setError('The two passwords do not match')
      return
    }

    setBusy(true)
    setError(null)
    try {
      await (creating ? api.vaultCreate(password) : api.vaultUnlock(password))
      setPassword('')
      setRepeat('')
      onUnlocked()
    } catch (failure) {
      setError(message(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <main className="gate">
      <form className="card" onSubmit={submit}>
        <h1>Kite</h1>
        <p className="muted">
          {creating
            ? 'Pick a master password. It encrypts every account on this machine and cannot be recovered.'
            : 'Enter the master password.'}
        </p>

        <input
          type="password"
          value={password}
          placeholder="Master password"
          autoFocus
          onChange={(event) => setPassword(event.target.value)}
        />

        {creating && (
          <input
            type="password"
            value={repeat}
            placeholder="Repeat it"
            onChange={(event) => setRepeat(event.target.value)}
          />
        )}

        {error && <p className="error">{error}</p>}

        <button type="submit" disabled={busy || password.length === 0}>
          {creating ? 'Create the vault' : 'Unlock'}
        </button>
      </form>
    </main>
  )
}
