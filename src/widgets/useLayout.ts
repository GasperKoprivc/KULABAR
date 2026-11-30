import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import type { Fields, Widget } from './registry'

interface Layout { revision: number; editing: boolean; items: Widget[] }
export type Change =
  | { type: 'add'; id: string; before?: number }
  | { type: 'remove'; key: number }
  | { type: 'move'; key: number; before?: number }
  | { type: 'resize'; key: number; size: number }
  | { type: 'configure'; key: number; fields: Fields; size?: number }
  | { type: 'edit'; editing: boolean }

const empty: Layout = { revision: -1, editing: false, items: [] }

export function useLayout() {
  const [layout, setLayout] = useState(empty)
  const [error, setError] = useState('')
  function update(next: Layout) {
    setLayout(current => next.revision > current.revision ? next : current)
  }
  useEffect(() => {
    let mounted = true
    const registration = listen<Layout>('widgets-changed', ({ payload }) => {
      if (mounted) update(payload)
    })
    void registration.then(() => invoke<Layout>('widget_layout')).then(layout => {
      if (mounted) update(layout)
    }).catch(error => { if (mounted) setError(String(error)) })
    return () => {
      mounted = false
      void registration.then(unlisten => unlisten()).catch(() => {})
    }
  }, [])
  async function change(change: Change) {
    setError('')
    try {
      update(await invoke<Layout>('change_widgets', { change }))
      return true
    } catch (error) {
      setError(String(error))
      return false
    }
  }
  return { layout, error, setError, change }
}
