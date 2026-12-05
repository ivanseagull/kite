import { useState, type FormEvent, type ReactNode } from 'react'

import { type Action, message } from './api'

type Kind = Action['kind']

const KINDS: { kind: Kind; title: string }[] = [
  { kind: 'send_message', title: 'Send a message' },
  { kind: 'join_chat', title: 'Join a chat' },
  { kind: 'leave_chat', title: 'Leave a chat' },
  { kind: 'set_name', title: 'Change the name' },
]

const EMPTY = { first: '', last: '', target: '', chat: '', text: '' }

type Form = typeof EMPTY

// The same function decides whether the form is ready and what gets queued,
// so the button cannot disagree with the request.
function build(kind: Kind, form: Form): Action | null {
  switch (kind) {
    case 'set_name': {
      const first = form.first.trim()
      const last = form.last.trim()

      return first === '' ? null : { kind, first, last: last === '' ? null : last }
    }
    case 'join_chat': {
      const target = form.target.trim()

      return target === '' ? null : { kind, target }
    }
    case 'leave_chat': {
      const chat = Number(form.chat)

      return Number.isSafeInteger(chat) && form.chat.trim() !== '' ? { kind, chat } : null
    }
    case 'send_message': {
      const chat = Number(form.chat)

      return Number.isSafeInteger(chat) && form.chat.trim() !== '' && form.text.trim() !== ''
        ? { kind, chat, text: form.text }
        : null
    }
  }
}

// What a stored task is about, in one line. The payload is written by the
// core, so a kind this build does not know is shown as it was stored.
export function describe(payload: string): string {
  let action: Action

  try {
    action = JSON.parse(payload) as Action
  } catch {
    return payload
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
      return payload
  }
}

type Props = {
  // What the button says: the same action goes to one account or to a whole
  // group, and only the caller knows which.
  submit: string
  onSubmit: (action: Action) => Promise<void>
  // Controls that belong in front of the action, such as a group to aim at.
  children?: ReactNode
  // A reason of the caller's own to keep the button disabled.
  ready?: boolean
}

export default function ActionForm({ submit, onSubmit, children, ready = true }: Props) {
  const [kind, setKind] = useState<Kind>('send_message')
  const [form, setForm] = useState(EMPTY)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  function change(key: keyof Form, value: string) {
    setForm((current) => ({ ...current, [key]: value }))
  }

  const action = build(kind, form)

  async function send(event: FormEvent) {
    event.preventDefault()
    if (action === null) return

    setBusy(true)
    setError(null)

    try {
      await onSubmit(action)
      setForm(EMPTY)
    } catch (failure) {
      setError(message(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <form className="queue" onSubmit={send}>
      {children}

      <select value={kind} onChange={(event) => setKind(event.target.value as Kind)}>
        {KINDS.map((choice) => (
          <option key={choice.kind} value={choice.kind}>
            {choice.title}
          </option>
        ))}
      </select>

      {(kind === 'send_message' || kind === 'leave_chat') && (
        <input
          value={form.chat}
          placeholder="Chat id"
          onChange={(event) => change('chat', event.target.value)}
        />
      )}

      {kind === 'send_message' && (
        <input
          value={form.text}
          placeholder="Message"
          onChange={(event) => change('text', event.target.value)}
        />
      )}

      {kind === 'join_chat' && (
        <input
          value={form.target}
          placeholder="@name or an invite link"
          onChange={(event) => change('target', event.target.value)}
        />
      )}

      {kind === 'set_name' && (
        <>
          <input
            value={form.first}
            placeholder="First name"
            onChange={(event) => change('first', event.target.value)}
          />
          <input
            value={form.last}
            placeholder="Last name (optional)"
            onChange={(event) => change('last', event.target.value)}
          />
        </>
      )}

      <button type="submit" disabled={busy || !ready || action === null}>
        {submit}
      </button>

      {error && <p className="error">{error}</p>}
    </form>
  )
}
