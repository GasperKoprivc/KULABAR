import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { DockEntry } from './useDock'

export function AppIcon({ app }: { app: DockEntry }) {
  const [loaded, setLoaded] = useState<{ id: string; pinned: boolean; image: string | null }>()
  useEffect(() => {
    let mounted = true
    void invoke<string | null>('app_icon', { id: app.id }).then(image => {
      if (mounted) setLoaded({ id: app.id, pinned: app.pinned, image })
    }).catch(() => {})
    return () => { mounted = false }
  }, [app.id, app.pinned])
  const image = loaded?.id === app.id && loaded.pinned === app.pinned ? loaded.image : null
  return image
    ? <img className="app-icon" alt="" src={image} draggable={false} />
    : <span className="app-icon icon-letter" aria-hidden="true">{app.label[0]?.toUpperCase()}</span>
}
