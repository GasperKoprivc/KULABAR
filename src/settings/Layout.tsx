import { useRef, useState } from 'react'
import type { PointerEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { widgetManifest } from '../widgets/registry'
import { WidgetSettings } from '../widgets/WidgetSettings'
import { useLayout } from '../widgets/useLayout'

export function Layout() {
  const { layout, change, error, setError } = useLayout()
  const [selected, setSelected] = useState(0)
  const [drop, setDrop] = useState<{ key: number; after: boolean }>()
  const moving = useRef(0)
  const widget = layout.items.find(item => item.key === selected)
  const manifest = widget && widgetManifest(widget.id)

  function destination(event: PointerEvent) {
    const row = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>('[data-layout-key]')
    if (!row) return
    const box = row.getBoundingClientRect()
    return { key: Number(row.dataset.layoutKey), after: event.clientY >= box.top + box.height / 2 }
  }

  return <>
    <div className="settings-actions layout-toolbar">
      <button type="button" className="primary" onClick={() => void invoke('open_gallery').catch(reason => setError(String(reason)))}>Add widgets</button>
      <button type="button" aria-pressed={layout.editing}
        onClick={() => void change({ type: 'edit', editing: !layout.editing })}>{layout.editing ? 'Finish dock editing' : 'Edit on the dock'}</button>
    </div>
    {error && <p className="settings-error" role="alert">{error}</p>}
    {widget && manifest && <WidgetSettings key={widget.key} widget={widget}
      manifest={manifest} change={change} close={() => setSelected(0)} />}
    {!layout.items.length && <section><p>The dock has no widgets. Open the gallery to add one.</p></section>}
    <ol className="layout-list" aria-label="Dock widgets, from left to right">
      {layout.items.map((item, index) => {
        const manifest = widgetManifest(item.id)
        if (!manifest) return null
        return <li key={item.key} data-layout-key={item.key}
          data-drop={drop?.key === item.key ? (drop.after ? 'after' : 'before') : undefined}>
          <button type="button" className="layout-grip" title="Drag to reorder or use the arrow keys"
            aria-label={`Move ${manifest.name}`}
            onPointerDown={event => {
              if (event.button !== 0) return
              moving.current = item.key
              event.currentTarget.setPointerCapture(event.pointerId)
            }}
            onPointerMove={event => { if (moving.current === item.key) { const over = destination(event); setDrop(over?.key === item.key ? undefined : over) } }}
            onPointerCancel={() => { moving.current = 0; setDrop(undefined) }}
            onPointerUp={event => {
              if (moving.current !== item.key) return
              const over = destination(event)
              moving.current = 0
              setDrop(undefined)
              if (!over || over.key === item.key) return
              const target = layout.items.findIndex(item => item.key === over.key)
              void change({ type: 'move', key: item.key, before: layout.items[target + Number(over.after)]?.key })
            }}
            onKeyDown={event => {
              if (event.key === 'ArrowUp' && index > 0) {
                event.preventDefault()
                void change({ type: 'move', key: item.key, before: layout.items[index - 1].key })
              }
              if (event.key === 'ArrowDown' && index < layout.items.length - 1) {
                event.preventDefault()
                void change({ type: 'move', key: item.key, before: layout.items[index + 2]?.key })
              }
            }}>⠿</button>
          <div className="layout-item-title"><strong>{manifest.name}</strong><small>{manifest.category}</small></div>
          <select aria-label={`Size of ${manifest.name}`} value={item.size}
            disabled={manifest.sizes.length < 2}
            onChange={event => void change({ type: 'resize', key: item.key, size: Number(event.target.value) })}>
            {manifest.sizes.map(size => <option key={size} value={size}>{size} × 1</option>)}
          </select>
          <button type="button" aria-label={`Configure ${manifest.name}`} aria-pressed={selected === item.key}
            onClick={() => {
              setSelected(current => current === item.key ? 0 : item.key)
              eventScroll()
            }}>Configure</button>
          <button type="button" aria-label={`Remove ${manifest.name}`} className="remove-layout"
            onClick={() => void change({ type: 'remove', key: item.key })}>−</button>
        </li>
      })}
    </ol>
  </>
}

function eventScroll() {
  requestAnimationFrame(() => document.querySelector('.widget-settings-form')?.scrollIntoView({ block: 'nearest' }))
}
