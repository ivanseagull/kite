// The only place that knows command names. Everything else calls these.

import { invoke } from '@tauri-apps/api/core'

export type VaultState = 'missing' | 'locked' | 'unlocked'

export type ErrorKind =
  | 'locked'
  | 'no_credentials'
  | 'bad_api_id'
  | 'bad_api_hash'
  | 'not_found'
  | 'not_signed_in'
  | 'invalid_code'
  | 'code_expired'
  | 'invalid_password'
  | 'unknown_number'
  | 'banned'
  | 'no_account'
  | 'flood_wait'
  | 'out_of_order'
  | 'unknown_chat'
  | 'not_allowed'
  | 'no_group'
  | 'duplicate_group'
  | 'empty_group_name'
  | 'no_batch'
  | 'empty_group'
  | 'no_task'
  | 'task_finished'
  | 'bad_action'
  | 'duplicate_label'
  | 'duplicate_phone'
  | 'empty_label'
  | 'bad_phone'
  | 'already_initialised'
  | 'not_initialised'
  | 'wrong_password'
  | 'internal'

export type Account = {
  id: number
  label: string
  phone: string
  proxy: string | null
  hasSession: boolean
  createdAt: number
  updatedAt: number
}

export type Group = {
  id: number
  name: string
  accounts: number
  createdAt: number
  updatedAt: number
}

export type NewAccount = {
  label: string
  phone: string
  proxy: string | null
}

// What the sign in asks for next.
export type Step = { step: 'code' } | { step: 'password'; hint: string | null } | { step: 'done' }

export type ChatKind = 'user' | 'group' | 'channel' | 'community'

export type Chat = {
  id: number
  kind: ChatKind
  name: string
  unread: number
  pinned: boolean
  lastMessage: { text: string; date: number; outgoing: boolean } | null
}

export type Message = {
  id: number
  text: string
  date: number
  outgoing: boolean
  sender: string | null
  media: string | null
}

// One thing a task can do. The shape is the payload the core stores.
export type Action =
  | { kind: 'set_name'; first: string; last: string | null }
  | { kind: 'join_chat'; target: string }
  | { kind: 'leave_chat'; chat: number }
  | { kind: 'send_message'; chat: number; text: string }

export type TaskState = 'queued' | 'running' | 'done' | 'failed' | 'cancelled'

export type Task = {
  id: number
  accountId: number
  kind: string
  payload: string
  state: TaskState
  attempts: number
  runAfter: number
  batchId: number | null
  lastError: string | null
  createdAt: number
  updatedAt: number
}

// Every task of a batch sits in exactly one of these, so they add up to the
// total.
export type Progress = {
  total: number
  queued: number
  running: number
  done: number
  failed: number
  cancelled: number
}

// One order placed against a group, and how its tasks are doing. The group id
// is null once the group behind it has been deleted; the name is kept from
// the moment the order was placed.
export type Batch = {
  id: number
  groupId: number | null
  groupName: string
  kind: string
  payload: string
  createdAt: number
  progress: Progress
}

export class ApiError extends Error {
  readonly kind: ErrorKind

  constructor(kind: ErrorKind, message: string) {
    super(message)
    this.name = 'ApiError'
    this.kind = kind
  }
}

function isAppError(value: unknown): value is { kind: ErrorKind; message: string } {
  return typeof value === 'object' && value !== null && 'kind' in value && 'message' in value
}

// What to show when a call fails.
export function message(failure: unknown): string {
  return failure instanceof ApiError ? failure.message : String(failure)
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args)
  } catch (failure) {
    if (isAppError(failure)) throw new ApiError(failure.kind, failure.message)
    throw new ApiError('internal', String(failure))
  }
}

export const api = {
  vaultState: () => call<VaultState>('vault_state'),
  vaultCreate: (password: string) => call<void>('vault_create', { password }),
  vaultUnlock: (password: string) => call<void>('vault_unlock', { password }),
  vaultLock: () => call<void>('vault_lock'),

  credentialsReady: () => call<boolean>('credentials_ready'),
  credentialsSet: (apiId: number, apiHash: string) =>
    call<void>('credentials_set', { apiId, apiHash }),

  accountList: () => call<Account[]>('account_list'),
  accountAdd: (account: NewAccount) => call<Account>('account_add', { ...account }),
  accountRemove: (id: number) => call<void>('account_remove', { id }),
  accountSignOut: (id: number) => call<void>('account_sign_out', { id }),
  accountSetProxy: (id: number, proxy: string | null) =>
    call<void>('account_set_proxy', { id, proxy }),

  groupList: () => call<Group[]>('group_list'),
  groupCreate: (name: string) => call<Group>('group_create', { name }),
  groupRename: (id: number, name: string) => call<void>('group_rename', { id, name }),
  groupRemove: (id: number) => call<void>('group_remove', { id }),
  groupMembers: (id: number) => call<number[]>('group_members', { id }),
  groupOfAccount: (accountId: number) => call<Group[]>('group_of_account', { accountId }),
  groupAddAccount: (id: number, accountId: number) =>
    call<void>('group_add_account', { id, accountId }),
  groupRemoveAccount: (id: number, accountId: number) =>
    call<void>('group_remove_account', { id, accountId }),
  groupSetAccounts: (id: number, accountIds: number[]) =>
    call<void>('group_set_accounts', { id, accountIds }),

  signInStart: (id: number) => call<Step>('sign_in_start', { id }),
  signInCode: (id: number, code: string) => call<Step>('sign_in_code', { id, code }),
  signInPassword: (id: number, password: string) =>
    call<Step>('sign_in_password', { id, password }),
  signInCancel: (id: number) => call<void>('sign_in_cancel', { id }),

  chatList: (id: number, limit: number) => call<Chat[]>('chat_list', { id, limit }),
  chatHistory: (id: number, chat: number, limit: number) =>
    call<Message[]>('chat_history', { id, chat, limit }),
  chatSend: (id: number, chat: number, text: string) =>
    call<Message>('chat_send', { id, chat, text }),
  accountDisconnect: (id: number) => call<void>('account_disconnect', { id }),

  batchPlace: (groupId: number, action: Action) => call<Batch>('batch_place', { groupId, action }),
  batchList: (limit: number) => call<Batch[]>('batch_list', { limit }),
  batchGet: (id: number) => call<Batch>('batch_get', { id }),
  batchTasks: (id: number) => call<Task[]>('batch_tasks', { id }),
  batchCancel: (id: number) => call<number>('batch_cancel', { id }),

  taskAdd: (id: number, action: Action) => call<Task>('task_add', { id, action }),
  taskList: (id: number, limit: number) => call<Task[]>('task_list', { id, limit }),
  taskCancel: (task: number) => call<void>('task_cancel', { task }),
}
