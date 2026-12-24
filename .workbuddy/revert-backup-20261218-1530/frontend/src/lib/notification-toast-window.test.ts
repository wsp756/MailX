import { describe, expect, it } from 'vitest'
import { notificationToastRequest } from './notification-toast-window'

const TOKEN = 'd34dbeef-0000-4000-8000-000000000001'

describe('notificationToastRequest', () => {
  it('accepts only a notification window with a canonical token', () => {
    expect(notificationToastRequest(`?notification=1&token=${TOKEN}`)).toEqual({ token: TOKEN })
  })

  it('rejects other windows, missing tokens and malformed tokens', () => {
    expect(notificationToastRequest('')).toBeNull()
    expect(notificationToastRequest(`?token=${TOKEN}`)).toBeNull()
    expect(notificationToastRequest('?notification=1')).toBeNull()
    expect(notificationToastRequest('?notification=1&token=not-a-uuid')).toBeNull()
    expect(notificationToastRequest('?notification=1&token=NOT-A-UUID')).toBeNull()
    expect(notificationToastRequest(`?notification=0&token=${TOKEN}`)).toBeNull()
  })
})
