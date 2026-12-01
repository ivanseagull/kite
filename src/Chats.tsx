import { useEffect, useState } from 'react'

import Conversation from './Conversation'
import { type Account, type Chat, api, message } from './api'

const CHATS = 50

type Props = {
  account: Account
  onBack: () => void
}

export default function Chats({ account, onBack }: Props) {
  const [chats, setChats] = useState<Chat[] | null>(null)
  const [open, setOpen] = useState<Chat | null>(null)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    api
      .chatList(account.id, CHATS)
      .then(setChats)
      .catch((failure: unknown) => setError(message(failure)))
  }, [account.id])

  async function back() {
    await api.accountDisconnect(account.id)
    onBack()
  }

  return (
    <main className="chats">
      <header>
        <button type="button" className="quiet" onClick={back}>
          Accounts
        </button>
        <span className="label">{account.label}</span>
        <span className="muted">{account.phone}</span>
      </header>

      {error && <p className="error">{error}</p>}

      <div className="split">
        <ul className="chatlist">
          {chats === null ? (
            <p className="muted">Loading chats</p>
          ) : chats.length === 0 ? (
            <p className="muted">No chats.</p>
          ) : (
            chats.map((chat) => (
              <li key={chat.id}>
                <button
                  type="button"
                  className={open?.id === chat.id ? 'chat current' : 'chat'}
                  onClick={() => setOpen(chat)}
                >
                  <span className="title">
                    {chat.pinned && <span className="pin">pinned</span>}
                    {chat.name || 'Untitled'}
                    {chat.unread > 0 && <span className="unread">{chat.unread}</span>}
                  </span>
                  {chat.lastMessage && <span className="muted">{chat.lastMessage.text}</span>}
                </button>
              </li>
            ))
          )}
        </ul>

        {open ? (
          <Conversation key={open.id} account={account} chat={open} />
        ) : (
          <p className="muted">Pick a chat.</p>
        )}
      </div>
    </main>
  )
}
