import { useEffect, useState, type FormEvent } from 'react'

import { type Account, type Step, api, message } from './api'

type Props = {
  account: Account
  onDone: () => void
  onCancel: () => void
}

export default function SignIn({ account, onDone, onCancel }: Props) {
  const [step, setStep] = useState<Step | null>(null)
  const [answer, setAnswer] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    api
      .signInStart(account.id)
      .then(setStep)
      .catch((failure: unknown) => setError(message(failure)))
  }, [account.id])

  async function submit(event: FormEvent) {
    event.preventDefault()
    setBusy(true)
    setError(null)

    try {
      const next =
        step?.step === 'password'
          ? await api.signInPassword(account.id, answer)
          : await api.signInCode(account.id, answer)

      setAnswer('')
      if (next.step === 'done') onDone()
      else setStep(next)
    } catch (failure) {
      setError(message(failure))
    } finally {
      setBusy(false)
    }
  }

  // Starting over is how Telegram resends the code.
  async function resend() {
    setBusy(true)
    setError(null)
    try {
      setStep(await api.signInStart(account.id))
      setAnswer('')
    } catch (failure) {
      setError(message(failure))
    } finally {
      setBusy(false)
    }
  }

  async function cancel() {
    await api.signInCancel(account.id)
    onCancel()
  }

  const password = step?.step === 'password'

  return (
    <form className="signin" onSubmit={submit}>
      <p className="muted">
        {step === null
          ? `Asking Telegram for a code for ${account.phone}`
          : password
            ? `This account has a password${step.hint ? `, hint: ${step.hint}` : ''}`
            : `Telegram sent a code to ${account.phone}`}
      </p>

      <input
        type={password ? 'password' : 'text'}
        value={answer}
        placeholder={password ? 'Password' : 'Code'}
        inputMode={password ? undefined : 'numeric'}
        autoFocus
        disabled={step === null}
        onChange={(event) => setAnswer(event.target.value)}
      />

      <div className="row">
        <button type="submit" disabled={busy || step === null || answer === ''}>
          {password ? 'Sign in' : 'Confirm'}
        </button>
        {!password && (
          <button type="button" className="quiet" disabled={busy} onClick={resend}>
            Resend
          </button>
        )}
        <button type="button" className="quiet" onClick={cancel}>
          Cancel
        </button>
      </div>

      {error && <p className="error">{error}</p>}
    </form>
  )
}
