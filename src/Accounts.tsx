import { useEffect, useState } from 'react'

import AddAccount from './AddAccount'
import SignIn from './SignIn'
import { type Account, type Group, api, message } from './api'

type Props = {
  onLocked: () => void
  onGroups: () => void
  onBatches: () => void
  onOpen: (account: Account, screen: 'chats' | 'tasks') => void
}

export default function Accounts({ onLocked, onGroups, onBatches, onOpen }: Props) {
  const [accounts, setAccounts] = useState<Account[] | null>(null)
  const [groups, setGroups] = useState<Group[]>([])
  const [filter, setFilter] = useState<number | null>(null)
  const [members, setMembers] = useState<number[]>([])
  const [signingIn, setSigningIn] = useState<number | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    Promise.all([api.accountList(), api.groupList()])
      .then(([accounts, groups]) => {
        setAccounts(accounts)
        setGroups(groups)
      })
      .catch((failure: unknown) => setError(message(failure)))
  }, [])

  // Filtering asks the group who is in it rather than keeping a copy that
  // would go stale the moment the membership is edited.
  useEffect(() => {
    if (filter === null) return
    api
      .groupMembers(filter)
      .then(setMembers)
      .catch((failure: unknown) => setError(message(failure)))
  }, [filter])

  const shown =
    filter === null ? accounts : (accounts?.filter((a) => members.includes(a.id)) ?? null)

  async function reload() {
    try {
      setAccounts(await api.accountList())
    } catch (failure) {
      setError(message(failure))
    }
  }

  async function remove(id: number) {
    try {
      await api.signInCancel(id)
      await api.accountRemove(id)
      setAccounts((current) => current?.filter((account) => account.id !== id) ?? null)
    } catch (failure) {
      setError(message(failure))
    }
  }

  async function signOut(id: number) {
    try {
      await api.accountSignOut(id)
      await reload()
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
        <button type="button" className="quiet" onClick={onGroups}>
          Groups
        </button>
        <button type="button" className="quiet" onClick={onBatches}>
          Batches
        </button>
        <button type="button" className="quiet" onClick={lock}>
          Lock
        </button>
      </header>

      {error && <p className="error">{error}</p>}

      <AddAccount onAdded={(account) => setAccounts((current) => [...(current ?? []), account])} />

      {groups.length > 0 && (
        <div className="filters">
          <button
            type="button"
            className={filter === null ? 'chip on' : 'chip'}
            onClick={() => setFilter(null)}
          >
            All
          </button>
          {groups.map((group) => (
            <button
              key={group.id}
              type="button"
              className={filter === group.id ? 'chip on' : 'chip'}
              onClick={() => setFilter(group.id)}
            >
              {group.name}
            </button>
          ))}
        </div>
      )}

      {shown === null ? (
        <p className="muted">Loading</p>
      ) : shown.length === 0 ? (
        <p className="muted">{filter === null ? 'No accounts yet.' : 'Nothing in this group.'}</p>
      ) : (
        <ul className="accounts">
          {shown.map((account) => (
            <li key={account.id}>
              <div className="row">
                <span className="label">{account.label}</span>
                <span className="muted">{account.phone}</span>
                <span className={account.hasSession ? 'badge on' : 'badge'}>
                  {account.hasSession ? 'signed in' : 'not signed in'}
                </span>
                {account.proxy && <span className="muted proxy">{account.proxy}</span>}

                <span className="actions">
                  {account.hasSession ? (
                    <>
                      <button type="button" onClick={() => onOpen(account, 'chats')}>
                        Chats
                      </button>
                      <button type="button" onClick={() => onOpen(account, 'tasks')}>
                        Tasks
                      </button>
                      <button type="button" className="quiet" onClick={() => signOut(account.id)}>
                        Sign out
                      </button>
                    </>
                  ) : (
                    <button
                      type="button"
                      disabled={signingIn === account.id}
                      onClick={() => setSigningIn(account.id)}
                    >
                      Sign in
                    </button>
                  )}
                  <button type="button" className="quiet" onClick={() => remove(account.id)}>
                    Remove
                  </button>
                </span>
              </div>

              {signingIn === account.id && (
                <SignIn
                  account={account}
                  onDone={() => {
                    setSigningIn(null)
                    void reload()
                  }}
                  onCancel={() => setSigningIn(null)}
                />
              )}
            </li>
          ))}
        </ul>
      )}
    </main>
  )
}
