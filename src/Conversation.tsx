import { useEffect, useState, type FormEvent } from 'react'

import { type Account, type Chat, type Message, api, message } from './api'

const HISTORY = 50

type Props = {
  account: Account
  chat: Chat
}

export default function Conversation({ account, chat }: Props) {
  const [history, setHistory] = useState<Message[] | null>(null)
  const [draft, setDraft] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    api
      .chatHistory(account.id, chat.id, HISTORY)
      .then(setHistory)
      .catch((failure: unknown) => setError(message(failure)))
  }, [account.id, chat.id])

  async function send(event: FormEvent) {
    event.preventDefault()
    setBusy(true)
    setError(null)

    try {
      const sent = await api.chatSend(account.id, chat.id, draft)
      setDraft('')
      setHistory((current) => [sent, ...(current ?? [])])
    } catch (failure) {
      setError(message(failure))
    } finally {
      setBusy(false)
    }
  }

  return (
    <section className="conversation">
      <h2>
        {chat.name || 'Untitled'}
        {/* The id is what a task is queued against, so it is worth showing. */}
        <span className="muted">{chat.id}</span>
      </h2>

      {error && <p className="error">{error}</p>}

      {/* Newest first, which is also the order Telegram returns them in. */}
      <ol className="history">
        {history === null ? (
          <p className="muted">Loading</p>
        ) : history.length === 0 ? (
          <p className="muted">Nothing here yet.</p>
        ) : (
          history.map((entry) => (
            <li key={entry.id} className={entry.outgoing ? 'mine' : undefined}>
              {entry.sender && !entry.outgoing && <span className="who">{entry.sender}</span>}
              {entry.media && <span className="attachment">{entry.media}</span>}
              {entry.text && <span className="what">{entry.text}</span>}
              <span className="when">{new Date(entry.date * 1000).toLocaleString()}</span>
            </li>
          ))
        )}
      </ol>

      <form className="compose" onSubmit={send}>
        <input
          value={draft}
          placeholder="Message"
          onChange={(event) => setDraft(event.target.value)}
        />
        <button type="submit" disabled={busy || draft.trim() === ''}>
          Send
        </button>
      </form>
    </section>
  )
}
