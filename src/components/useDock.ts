import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'

export interface DockEntry {
  id: string
  label: string
  pinned: boolean
  focused: boolean
  windows: { title: string }[]
}

interface Snapshot {
  revision: number
  entries: DockEntry[]
  windowsPinCount: number
  offerImport: boolean
}

const empty: Snapshot = { revision: -1, entries: [], windowsPinCount: 0, offerImport: false }

export function useDock() {
  const [snapshot, setSnapshot] = useState(empty)
  const [error, setError] = useState('')
  useEffect(() => {
    let mounted = true
    function update(next: Snapshot) {
      if (mounted) setSnapshot(current => next.revision > current.revision ? next : current)
    }
    const changes = listen<Snapshot>('dock-changed', event => update(event.payload))
    const errors = listen<string>('dock-action-error', event => {
      if (mounted) setError(event.payload)
    })
    void changes.then(() => invoke<Snapshot>('dock_snapshot')).then(update).catch(reason => {
      if (mounted) setError(String(reason))
    })
    return () => {
      mounted = false
      void changes.then(unlisten => unlisten()).catch(() => {})
      void errors.then(unlisten => unlisten()).catch(() => {})
    }
  }, [])
  return {
    snapshot,
    error,
    setError,
    run(command: string, args?: Record<string, unknown>) {
      setError('')
      void invoke(command, args).catch(reason => setError(String(reason)))
    },
  }
}
