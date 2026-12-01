import { useState, type FormEvent } from 'react'

import { ApiError, api, message } from './api'

type Props = {
  onReady: () => void
}

// Only shown when the build carries no credentials of its own, which means
// someone compiled Kite themselves.
export default function Credentials({ onReady }: Props) {
  const [apiId, setApiId] = useState('')
  const [apiHash, setApiHash] = useState('')
  const [wrong, setWrong] = useState<'apiId' | 'apiHash' | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  async function submit(event: FormEvent) {
    event.preventDefault()
    setBusy(true)
    setWrong(null)
    setError(null)

    try {
      await api.credentialsSet(Number(apiId), apiHash)
      onReady()
    } catch (failure) {
      if (failure instanceof ApiError && failure.kind === 'bad_api_id') setWrong('apiId')
      if (failure instanceof ApiError && failure.kind === 'bad_api_hash') setWrong('apiHash')
      setError(message(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <main className="gate">
      <form className="card" onSubmit={submit}>
        <h1>API credentials</h1>
        <p className="muted">
          This build was compiled without them. Register an application at my.telegram.org and paste
          the pair here. It is stored encrypted and asked for once.
        </p>

        <input
          value={apiId}
          placeholder="api_id"
          inputMode="numeric"
          autoFocus
          className={wrong === 'apiId' ? 'wrong' : undefined}
          onChange={(event) => setApiId(event.target.value.replace(/\D/g, ''))}
        />
        <input
          type="password"
          value={apiHash}
          placeholder="api_hash"
          className={wrong === 'apiHash' ? 'wrong' : undefined}
          onChange={(event) => setApiHash(event.target.value)}
        />

        {error && <p className="error">{error}</p>}

        <button type="submit" disabled={busy || apiId === '' || apiHash === ''}>
          Save
        </button>
      </form>
    </main>
  )
}
