import { useEffect, useState } from 'react'

import ActionForm, { describe } from './ActionForm'
import { type Action, type Batch, type Group, type Progress, api, message } from './api'

const BATCHES = 50
const REFRESH = 2000

// Everything that has already happened. What is still queued is whatever the
// bar does not cover, so the empty track stands for work not started yet.
const PARTS = ['done', 'failed', 'cancelled', 'running'] as const

function share(progress: Progress, part: (typeof PARTS)[number]): string {
  if (progress.total === 0) return '0%'

  return `${(progress[part] / progress.total) * 100}%`
}

// The counts in words, leaving out the ones that are zero so a batch that
// simply worked reads as one short line.
function summary(progress: Progress): string {
  const parts = [`${progress.done} of ${progress.total} done`]
  if (progress.running > 0) parts.push(`${progress.running} running`)
  if (progress.failed > 0) parts.push(`${progress.failed} failed`)
  if (progress.cancelled > 0) parts.push(`${progress.cancelled} cancelled`)

  return parts.join(' · ')
}

type Props = {
  onBack: () => void
}

export default function Batches({ onBack }: Props) {
  const [batches, setBatches] = useState<Batch[] | null>(null)
  const [groups, setGroups] = useState<Group[]>([])
  const [group, setGroup] = useState<number | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    api
      .groupList()
      .then((list) => {
        setGroups(list)
        setGroup(list[0]?.id ?? null)
      })
      .catch((failure: unknown) => setError(message(failure)))
  }, [])

  // The queue moves batches along on its own, so the list is polled rather
  // than told about changes.
  useEffect(() => {
    let live = true

    function load() {
      api
        .batchList(BATCHES)
        .then((next) => {
          if (live) setBatches(next)
        })
        .catch((failure: unknown) => {
          if (live) setError(message(failure))
        })
    }

    load()
    const timer = setInterval(load, REFRESH)

    return () => {
      live = false
      clearInterval(timer)
    }
  }, [])

  // Errors here belong to the form, which is why they are not caught: it
  // shows them next to the button that caused them.
  async function place(action: Action) {
    if (group === null) return

    const batch = await api.batchPlace(group, action)
    setBatches((current) => [batch, ...(current ?? [])])
  }

  async function cancel(id: number) {
    setError(null)

    try {
      await api.batchCancel(id)
      const fresh = await api.batchGet(id)
      setBatches((current) => current?.map((batch) => (batch.id === id ? fresh : batch)) ?? null)
    } catch (failure) {
      setError(message(failure))
    }
  }

  return (
    <main className="shell">
      <header>
        <h1>Batches</h1>
        <button type="button" className="quiet" onClick={onBack}>
          Accounts
        </button>
      </header>

      {error && <p className="error">{error}</p>}

      {groups.length === 0 ? (
        <p className="muted">Make a group first, a batch is an order aimed at one.</p>
      ) : (
        <ActionForm submit="Place" ready={group !== null} onSubmit={place}>
          <select
            value={group ?? ''}
            onChange={(event) => setGroup(Number(event.target.value))}
            aria-label="Group"
          >
            {groups.map((choice) => (
              <option key={choice.id} value={choice.id}>
                {choice.name} ({choice.accounts})
              </option>
            ))}
          </select>
        </ActionForm>
      )}

      {batches === null ? (
        <p className="muted">Loading</p>
      ) : batches.length === 0 ? (
        <p className="muted">Nothing placed yet.</p>
      ) : (
        <ul className="accounts">
          {batches.map((batch) => (
            <li key={batch.id}>
              <div className="row">
                <span className="label">{batch.groupName}</span>
                <span className="muted">{batch.kind.replace('_', ' ')}</span>
                <span className="muted what">{describe(batch.payload)}</span>

                <span className="actions">
                  {batch.progress.queued + batch.progress.running > 0 && (
                    <button type="button" className="quiet" onClick={() => cancel(batch.id)}>
                      Cancel
                    </button>
                  )}
                </span>
              </div>

              <div className="bar">
                {PARTS.map((part) => (
                  <span
                    key={part}
                    className={part}
                    style={{ width: share(batch.progress, part) }}
                  />
                ))}
              </div>

              <p className="muted why">{summary(batch.progress)}</p>
            </li>
          ))}
        </ul>
      )}
    </main>
  )
}
