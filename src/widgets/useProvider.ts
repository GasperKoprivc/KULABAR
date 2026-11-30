import { useCallback, useSyncExternalStore } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen as listenEvent } from '@tauri-apps/api/event'
import type { Fields } from './registry'

export interface Reading<T> { data: T | null; updated: number | null; warning: string | null }
type Callback = () => void
interface Subscription {
  reading: Reading<unknown>
  listeners: Set<Callback>
  timer?: number
  inFlight: boolean
}
const cache = new Map<string, Subscription>()
const empty: Reading<never> = { data: null, updated: null, warning: null }
const noSubscription = () => () => {}

const connectionListeners = new Set<Callback>()
let connectionRevision = 0
let connectionEvents: ReturnType<typeof listenEvent<number>> | undefined
function subscribeConnections(listener: Callback) {
  connectionListeners.add(listener)
  if (!connectionEvents) {
    connectionEvents = listenEvent<number>('connections-changed', event => {
      connectionRevision = event.payload
      connectionListeners.forEach(callback => callback())
    })
    void connectionEvents.catch(() => {})
  }
  return () => { connectionListeners.delete(listener) }
}

function subscribe(id: string, refresh: number, listener: Callback) {
  let subscription = cache.get(id)
  if (!subscription) {
    subscription = { reading: empty, listeners: new Set(), inFlight: false }
    cache.set(id, subscription)
  }
  const current = subscription
  async function request() {
    if (current.inFlight || !current.listeners.size) return
    if (document.visibilityState === 'hidden') {
      current.timer = window.setTimeout(request, 1000)
      return
    }
    current.inFlight = true
    const [provider, fields] = JSON.parse(id) as [string, Fields]
    try {
      current.reading = await invoke<Reading<unknown>>('widget_provider', { provider, fields })
    } catch (error) {
      current.reading = { ...current.reading, warning: String(error) }
    } finally {
      current.inFlight = false
      current.listeners.forEach(listener => listener())
      if (current.listeners.size) {
        current.timer = window.setTimeout(request, current.reading.warning ? Math.min(refresh, 30_000) : refresh)
      }
    }
  }
  current.listeners.add(listener)
  if (current.listeners.size === 1) void request()
  return () => {
    current.listeners.delete(listener)
    if (!current.listeners.size) {
      window.clearTimeout(current.timer)
      cache.delete(id)
    }
  }
}

export function useProvider<T>(provider: string | undefined, fields: Fields, refresh: number): Reading<T> {
  const params = provider === 'weather' || provider === 'air-quality'
    ? { latitude: fields.latitude, longitude: fields.longitude }
    : provider === 'system' ? {} : fields
  const connection = useSyncExternalStore(provider === 'integration' ? subscribeConnections : noSubscription, () => connectionRevision, () => 0)
  const key = provider && refresh > 0 ? JSON.stringify([provider, params, provider === 'integration' ? connection : 0]) : ''
  const listen = useCallback((listener: Callback) => key ? subscribe(key, refresh, listener) : noSubscription(), [key, refresh])
  const snapshot = useCallback(() => (cache.get(key)?.reading ?? empty) as Reading<T>, [key])
  return useSyncExternalStore(listen, snapshot, () => empty)
}

let clock = new Date()
const clocks = new Set<Callback>()
let clockTimer: number
function tick() {
  clock = new Date()
  clocks.forEach(listener => listener())
  if (clocks.size) clockTimer = window.setTimeout(tick, 1000 - clock.getMilliseconds())
}
function subscribeClock(listener: Callback) {
  clocks.add(listener)
  if (clocks.size === 1) {
    clock = new Date()
    clockTimer = window.setTimeout(tick, 1000 - clock.getMilliseconds())
  }
  return () => {
    clocks.delete(listener)
    if (!clocks.size) window.clearTimeout(clockTimer)
  }
}
export function useClock() {
  return useSyncExternalStore(subscribeClock, () => clock, () => clock)
}
