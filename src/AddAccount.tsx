import { useState, type FormEvent } from 'react'

import { ApiError, type Account, type ErrorKind, api, message } from './api'

type Field = 'label' | 'phone' | 'proxy'

// Which input to mark when the core rejects the account. Anything missing
// here is not about one field, so it goes above the form.
const FIELD_OF: Partial<Record<ErrorKind, Field>> = {
  empty_label: 'label',
  duplicate_label: 'label',
  bad_phone: 'phone',
  duplicate_phone: 'phone',
}

const EMPTY = { label: '', phone: '', proxy: '' }

type Props = {
  onAdded: (account: Account) => void
}

export default function AddAccount({ onAdded }: Props) {
  const [form, setForm] = useState(EMPTY)
  const [field, setField] = useState<Field | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  function change(key: Field, value: string) {
    setForm((current) => ({ ...current, [key]: value }))
    if (field === key) setField(null)
  }

  async function submit(event: FormEvent) {
    event.preventDefault()
    setBusy(true)
    setField(null)
    setError(null)

    try {
      const account = await api.accountAdd({
        label: form.label,
        phone: form.phone,
        proxy: form.proxy.trim() === '' ? null : form.proxy.trim(),
      })
      setForm(EMPTY)
      onAdded(account)
    } catch (failure) {
      if (failure instanceof ApiError) setField(FIELD_OF[failure.kind] ?? null)
      setError(message(failure))
    } finally {
      setBusy(false)
    }
  }

  const ready = form.label !== '' && form.phone !== ''

  return (
    <form className="add" onSubmit={submit}>
      <input
        value={form.label}
        placeholder="Label"
        className={field === 'label' ? 'wrong' : undefined}
        onChange={(event) => change('label', event.target.value)}
      />
      <input
        value={form.phone}
        placeholder="+1 555 0100"
        className={field === 'phone' ? 'wrong' : undefined}
        onChange={(event) => change('phone', event.target.value)}
      />
      <input
        value={form.proxy}
        placeholder="socks5://host:port (optional)"
        onChange={(event) => change('proxy', event.target.value)}
      />

      <button type="submit" disabled={busy || !ready}>
        Add
      </button>

      {error && <p className="error">{error}</p>}
    </form>
  )
}
