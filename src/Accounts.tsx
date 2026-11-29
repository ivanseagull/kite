import { useEffect, useState } from 'react'

import AddAccount from './AddAccount'
import { type Account, api, message } from './api'

type Props = {
  onLocked: () => void
}

export default function Accounts({ onLocked }: Props) {
  const [accounts, setAccounts] = useState<Account[] | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    api
      .accountList()
      .then(setAccounts)
      .catch((failure: unknown) => setError(message(failure)))
  }, [])

  async function remove(id: number) {
    try {
      await api.accountRemove(id)
      setAccounts((current) => current?.filter((account) => account.id !== id) ?? null)
    } catch (failure) {
      setError(message(failure))
    }
  }

  async function lock() {
    await api.vaultLock()
    onLocked()
  }

  return (
    <main className="shell">
      <header>
        <h1>Accounts</h1>
        <button type="button" className="quiet" onClick={lock}>
          Lock
        </button>
      </header>

      {error && <p className="error">{error}</p>}

      <AddAccount onAdded={(account) => setAccounts((current) => [...(current ?? []), account])} />

      {accounts === null ? (
        <p className="muted">Loading</p>
      ) : accounts.length === 0 ? (
        <p className="muted">No accounts yet.</p>
      ) : (
        <ul className="accounts">
          {accounts.map((account) => (
            <li key={account.id}>
              <span className="label">{account.label}</span>
              <span className="muted">{account.phone}</span>
              <span className={account.hasSession ? 'badge on' : 'badge'}>
                {account.hasSession ? 'signed in' : 'not signed in'}
              </span>
              {account.proxy && <span className="muted proxy">{account.proxy}</span>}
              <button type="button" className="quiet" onClick={() => remove(account.id)}>
                Remove
              </button>
            </li>
          ))}
        </ul>
      )}
    </main>
  )
}
