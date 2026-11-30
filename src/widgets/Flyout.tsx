import { useEffect } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Glass } from '../glass/Glass'
import { useLayout } from './useLayout'
import { widgetManifest } from './registry'
import { WidgetContent } from './WidgetContent'

export function Flyout({ selected }: { selected: number }) {
  const { layout } = useLayout()
  const widget = layout.items.find(item => item.key === selected)
  const manifest = widget && widgetManifest(widget.id)
  useEffect(() => {
    function close(event: KeyboardEvent) {
      if (event.key === 'Escape') void invoke('hide_widget_flyout')
    }
    window.addEventListener('keydown', close)
    return () => window.removeEventListener('keydown', close)
  }, [])
  return <main className="widget-flyout">
    <Glass variant="flyout">
      <header>
        <h1>{manifest?.name ?? 'Widget'}</h1>
        <button type="button" aria-label="Close widget" onClick={() => void invoke('hide_widget_flyout')}>×</button>
      </header>
      {manifest && widget ? <WidgetContent manifest={manifest} fields={widget.fields} widgetKey={widget.key} detail />
        : <p>{layout.revision < 0 ? 'Loading…' : 'This widget was removed.'}</p>}
    </Glass>
  </main>
}
