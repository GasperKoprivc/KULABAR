import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { defaults, mergeAppearance, paint } from './appearance'
import type { Appearance, AppearancePatch } from './appearance'

const systemTheme = matchMedia('(prefers-color-scheme: light)')

export function useAppearance(dock: boolean) {
  const [saved, setSaved] = useState(defaults)
  const [draft, setDraft] = useState<Appearance | null>(null)
  const [systemLight, setSystemLight] = useState(systemTheme.matches)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const pending = useRef<AppearancePatch | undefined>(undefined)
  const writing = useRef(false)
  const appearance = draft ?? saved

  useLayoutEffect(() => paint(document.documentElement, appearance, systemLight), [appearance, systemLight])
  useEffect(() => {
    let mounted = true
    let received = false
    const registration = listen<Appearance>('appearance-changed', ({ payload }) => {
      received = true
      if (mounted) setSaved(payload)
    })
    void registration.then(() => invoke<Appearance>('get_appearance')).then(value => {
      if (mounted && !received) setSaved(value)
    }).catch(reason => { if (mounted) setError(String(reason)) })
    function theme(event: MediaQueryListEvent) {
      setSystemLight(event.matches)
      if (dock) void invoke('refresh_material').catch(reason => setError(String(reason)))
    }
    systemTheme.addEventListener('change', theme)
    return () => {
      mounted = false
      systemTheme.removeEventListener('change', theme)
      void registration.then(unlisten => unlisten()).catch(() => {})
    }
  }, [dock])

  function update(patch: AppearancePatch) {
    setDraft(current => mergeAppearance(current ?? saved, patch))
    pending.current = mergeAppearance(pending.current ?? {}, patch)
    if (writing.current) return
    writing.current = true
    setBusy(true)
    setError('')
    void (async () => {
      try {
        while (pending.current) {
          const patch = pending.current
          pending.current = undefined
          setSaved(await invoke<Appearance>('update_appearance', { patch }))
        }
      } catch (reason) {
        pending.current = undefined
        setError(String(reason))
      } finally {
        writing.current = false
        setDraft(null)
        setBusy(false)
      }
    })()
  }
  return { appearance, update, error, busy, systemLight }
}
