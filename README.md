# Kite

Many Telegram accounts in one desktop app. Rust and Tauri, macOS and Windows.

Each account gets its own session, its own SOCKS5 proxy and its own rate limit.
Chats are read and written from inside the app, and a task engine runs actions
on a schedule that is paced to look like a person rather than a loop.

Kite manages accounts you own. It is not a bulk messaging or audience tool, and
nothing here grows past the limits Telegram sets for one account.

## What it does

- Holds any number of accounts behind one master password
- Signs in over MTProto: phone, code, 2FA password, saved session
- A SOCKS5 proxy per account, set separately from the others
- Chat list, history, sending text
- Queued tasks per account: set display name, join a chat, leave a chat, send a message
- Per-account pacing, exponential backoff, `FLOOD_WAIT` honoured as stated

Media, albums, reactions and threads are out of scope.

## Install

Builds for macOS 14+ and Windows 10/11 are on the
[releases page](https://github.com/ivanseagull/kite/releases). They are not
signed. macOS: System Settings → Privacy & Security → Open Anyway. Windows:
More info → Run anyway.

## Build from source

Requires Rust stable, Node 24 and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/) for your platform.

```bash
git clone https://github.com/ivanseagull/kite.git
cd kite
npm ci
npm run tauri dev
```

A release build:

```bash
npm run tauri build
```

### Telegram API keys

Kite talks to Telegram as an application, so it needs an `api_id` and an
`api_hash` from [my.telegram.org](https://my.telegram.org). They belong to the
build, not to an account.

Put them in a `.env` at the repository root and `build.rs` bakes them in:

```
KITE_API_ID=123456
KITE_API_HASH=0123456789abcdef0123456789abcdef
```

The environment wins over the file, which is how CI passes them as secrets. A
build without keys still runs: the app asks for a pair on first launch and
keeps them in the vault.

## How it is put together

```
crates/core/        the domain, one file per topic, no Tauri and no UI
  vault.rs          master password, key derivation
  storage.rs        SQLite, migrations
  accounts.rs       accounts and their settings
  credentials.rs    the api_id and api_hash of this installation
  session.rs        MTProto sessions at rest
  client.rs         connection, DC migrations
  telegram.rs       what a request to Telegram can fail with
  auth.rs           phone, code, 2FA
  connect.rs        signing an account in
  proxy.rs          SOCKS5 per account
  dialogs.rs        chat list
  messages.rs       history, sending
  tasks.rs          the queue and task state
  scheduler.rs      what runs next, and what happens when it fails
  limits.rs         pacing, quota, backoff
  actions.rs        the four actions a task can be
src-tauri/src/      Tauri commands, a thin layer over core
src/                React 19 and TypeScript
```

The domain crate does not depend on Tauri, so all of it is testable without a
window. 115 tests run on every pull request.

## Pacing

Telegram bans accounts for behaving like software, so the limits are the engine
rather than a wrapper around it. Defaults per account:

|                           |                                       |
| ------------------------- | ------------------------------------- |
| Gap between actions       | 20s, stretched by up to 50% at random |
| Actions per hour          | 60                                    |
| Backoff after a failure   | 30s, doubling, capped at an hour      |
| Attempts before giving up | 5                                     |

`FLOOD_WAIT` is not retried early: the wait Telegram asks for is the wait the
scheduler takes. Everything in `limits.rs` is a pure function over numbers, with
the clock and the randomness passed in, which is what makes the behaviour
testable instead of timing-dependent.

## Security

- Master password through Argon2id, never stored. The derived bytes are the
  AES-256-GCM key and a verifier, so a wrong password fails before anything is
  decrypted
- Sessions and the `api_hash` are sealed, each under its own context, so a
  record cannot be replayed as another kind
- Secrets held in `Zeroizing`, wiped when dropped
- Nothing secret is written to the database in the clear

## Releasing

`dev` is the default branch, `main` carries releases.

```bash
npm run release:version 0.2.0
```

A merge into `main` drafts the release, builds both platforms, uploads the
artifacts and adds `SHA256SUMS.txt`. The release notes are the body of the pull
request that was merged.

## License

MIT, see [LICENSE](LICENSE).
