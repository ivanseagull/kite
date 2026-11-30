import { useState, type FormEvent } from 'react'

import { type Action, type Task, api, message } from './api'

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

type Props = {
  account: number
  onAdded: (task: Task) => void
}

export default function AddTask({ account, onAdded }: Props) {
  const [kind, setKind] = useState<Kind>('send_message')
  const [form, setForm] = useState(EMPTY)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  function change(key: keyof Form, value: string) {
    setForm((current) => ({ ...current, [key]: value }))
  }

  const action = build(kind, form)

  async function submit(event: FormEvent) {
    event.preventDefault()
    if (action === null) return

    setBusy(true)
    setError(null)

    try {
      const task = await api.taskAdd(account, action)
      setForm(EMPTY)
      onAdded(task)
    } catch (failure) {
      setError(message(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <form className="queue" onSubmit={submit}>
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

      <button type="submit" disabled={busy || action === null}>
        Queue
      </button>

      {error && <p className="error">{error}</p>}
    </form>
  )
}
