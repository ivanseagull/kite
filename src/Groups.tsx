import { useEffect, useState } from 'react'

import { type Account, type Group, api, message } from './api'

type Props = {
  onBack: () => void
}

export default function Groups({ onBack }: Props) {
  const [groups, setGroups] = useState<Group[] | null>(null)
  const [accounts, setAccounts] = useState<Account[]>([])
  const [name, setName] = useState('')
  const [editing, setEditing] = useState<number | null>(null)
  const [members, setMembers] = useState<number[]>([])
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    Promise.all([api.groupList(), api.accountList()])
      .then(([groups, accounts]) => {
        setGroups(groups)
        setAccounts(accounts)
      })
      .catch((failure: unknown) => setError(message(failure)))
  }, [])

  async function reload() {
    try {
      setGroups(await api.groupList())
    } catch (failure) {
      setError(message(failure))
    }
  }

  async function create(event: React.FormEvent) {
    event.preventDefault()
    setError(null)
    try {
      const created = await api.groupCreate(name)
      setGroups((current) => [...(current ?? []), created])
      setName('')
    } catch (failure) {
      setError(message(failure))
    }
  }

  async function rename(group: Group) {
    const next = window.prompt('New name', group.name)
    if (next === null || next.trim() === group.name) return
    setError(null)
    try {
      await api.groupRename(group.id, next)
      await reload()
    } catch (failure) {
      setError(message(failure))
    }
  }

  async function remove(id: number) {
    setError(null)
    try {
      await api.groupRemove(id)
      setGroups((current) => current?.filter((group) => group.id !== id) ?? null)
      if (editing === id) setEditing(null)
    } catch (failure) {
      setError(message(failure))
    }
  }

  // Opening the member list asks for the membership, so the checkboxes start
  // from what is actually stored rather than from a guess.
  async function edit(id: number) {
    if (editing === id) {
      setEditing(null)
      return
    }
    setError(null)
    try {
      setMembers(await api.groupMembers(id))
      setEditing(id)
    } catch (failure) {
      setError(message(failure))
    }
  }

  function toggle(accountId: number) {
    setMembers((current) =>
      current.includes(accountId)
        ? current.filter((id) => id !== accountId)
        : [...current, accountId],
    )
  }

  async function save(id: number) {
    setError(null)
    try {
      await api.groupSetAccounts(id, members)
      setEditing(null)
      await reload()
    } catch (failure) {
      setError(message(failure))
    }
  }

  return (
    <main className="shell">
      <header>
        <h1>Groups</h1>
        <button type="button" className="quiet" onClick={onBack}>
          Back
        </button>
      </header>

      {error && <p className="error">{error}</p>}

      <form className="row" onSubmit={create}>
        <input
          value={name}
          placeholder="Group name"
          onChange={(event) => setName(event.target.value)}
        />
        <button type="submit" disabled={name.trim() === ''}>
          Add
        </button>
      </form>

      {groups === null ? (
        <p className="muted">Loading</p>
      ) : groups.length === 0 ? (
        <p className="muted">No groups yet.</p>
      ) : (
        <ul className="accounts">
          {groups.map((group) => (
            <li key={group.id}>
              <div className="row">
                <span className="label">{group.name}</span>
                <span className="muted">
                  {group.accounts} {group.accounts === 1 ? 'account' : 'accounts'}
                </span>

                <span className="actions">
                  <button type="button" onClick={() => edit(group.id)}>
                    {editing === group.id ? 'Close' : 'Accounts'}
                  </button>
                  <button type="button" className="quiet" onClick={() => rename(group)}>
                    Rename
                  </button>
                  <button type="button" className="quiet" onClick={() => remove(group.id)}>
                    Remove
                  </button>
                </span>
              </div>

              {editing === group.id && (
                <div className="members">
                  {accounts.length === 0 ? (
                    <p className="muted">No accounts to put in it.</p>
                  ) : (
                    accounts.map((account) => (
                      <label key={account.id}>
                        <input
                          type="checkbox"
                          checked={members.includes(account.id)}
                          onChange={() => toggle(account.id)}
                        />
                        {account.label}
                        <span className="muted">{account.phone}</span>
                      </label>
                    ))
                  )}
                  <button type="button" onClick={() => save(group.id)}>
                    Save
                  </button>
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
    </main>
  )
}
