import { useEffect, useState } from 'react'

import AddTask from './AddTask'
import { type Account, type Action, type Task, api, message } from './api'

const TASKS = 50
const REFRESH = 2000

// What the task is about, in one line. The payload is written by the core, so
// a kind this build does not know is shown as it was stored.
function describe(task: Task): string {
  let action: Action

  try {
    action = JSON.parse(task.payload) as Action
  } catch {
    return task.payload
  }

  switch (action.kind) {
    case 'set_name':
      return [action.first, action.last].filter(Boolean).join(' ')
    case 'join_chat':
      return action.target
    case 'leave_chat':
      return String(action.chat)
    case 'send_message':
      return `${action.chat}: ${action.text}`
    default:
      return task.payload
  }
}

type Props = {
  account: Account
  onBack: () => void
}

export default function Tasks({ account, onBack }: Props) {
  const [tasks, setTasks] = useState<Task[] | null>(null)
  const [error, setError] = useState<string | null>(null)

  // The engine moves tasks along on its own, so the list is polled rather
  // than told about changes.
  useEffect(() => {
    let live = true

    function load() {
      api
        .taskList(account.id, TASKS)
        .then((next) => {
          if (live) setTasks(next)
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
  }, [account.id])

  async function cancel(task: number) {
    try {
      await api.taskCancel(task)
    } catch (failure) {
      setError(message(failure))
    }
  }

  return (
    <main className="shell">
      <header>
        <h1>{account.label}</h1>
        <button type="button" className="quiet" onClick={onBack}>
          Accounts
        </button>
      </header>

      {error && <p className="error">{error}</p>}

      <AddTask
        account={account.id}
        onAdded={(task) => setTasks((current) => [task, ...(current ?? [])])}
      />

      {tasks === null ? (
        <p className="muted">Loading</p>
      ) : tasks.length === 0 ? (
        <p className="muted">Nothing queued.</p>
      ) : (
        <ul className="accounts">
          {tasks.map((task) => (
            <li key={task.id}>
              <div className="row">
                <span className={`badge ${task.state}`}>{task.state}</span>
                <span className="label">{task.kind.replace('_', ' ')}</span>
                <span className="muted what">{describe(task)}</span>

                <span className="actions">
                  {task.attempts > 1 && <span className="muted">{task.attempts} tries</span>}
                  {(task.state === 'queued' || task.state === 'running') && (
                    <button type="button" className="quiet" onClick={() => cancel(task.id)}>
                      Cancel
                    </button>
                  )}
                </span>
              </div>

              {task.lastError && <p className="muted why">{task.lastError}</p>}
            </li>
          ))}
        </ul>
      )}
    </main>
  )
}
