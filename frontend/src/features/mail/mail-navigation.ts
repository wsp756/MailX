/** Cross-component navigation requests that do not need a shared React state. */
export const OPEN_UNREAD_EVENT = 'mailx:open-unread'

/** Ask the workbench to open one message by id (used by planner items). */
export const OPEN_EMAIL_BY_ID_EVENT = 'mailx:open-email-by-id'
export type OpenEmailByIdRequest = { accountId: string; emailId: string }
