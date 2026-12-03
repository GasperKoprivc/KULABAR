import { useEffect, useRef, useState } from 'react'
import type { PointerEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { AppIcon } from '../components/AppIcon'
import { useDock } from '../components/useDock'
import type { DockEntry } from '../components/useDock'
import { Glass } from '../glass/Glass'
import { defaults, registry, widgetManifest } from './registry'
import type { Manifest } from './registry'
import { useLayout } from './useLayout'
import { WidgetContent } from './WidgetContent'
import { WidgetSettings } from './WidgetSettings'

const categoryIcons: Record<string, string> = {
  Clocks: '◷', Productivity: '▤', System: '▣', 'Apps & Files': '▦',
  'Media & Audio': '♫', AI: '✧', Analytics: '⌁', Developer: '⌘',
  Social: '◉', Stocks: '↗', Finance: '◇', Weather: '☼', 'Online & Mail': '✉',
}
const categories = Object.keys(categoryIcons).filter(category => registry.some(item => item.category === category))
const dragThreshold = 8

function LivePreview({ item, apps }: { item: Manifest; apps: DockEntry[] }) {
  const reference = useRef<HTMLDivElement>(null)
  const [visible, setVisible] = useState(false)
  useEffect(() => {
    const element = reference.current
    if (!element) return
    const observer = new IntersectionObserver(([entry]) => setVisible(entry.isIntersecting), {
      root: element.closest('.gallery-content'),
      rootMargin: '65px 0px',
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])
  return <div className="live-preview" ref={reference} data-widget={item.id} data-view={item.view}>
    {visible ? <GalleryPreview item={item} apps={apps} /> : <div className="widget-readout"><span>{item.name}</span></div>}
  </div>
}

function GalleryPreview({ item, apps }: { item: Manifest; apps: DockEntry[] }) {
  if (item.view === 'apps') {
    const visible = apps.filter(app => app.pinned === (item.id === 'pinned-apps')).slice(0, 4)
    return <div className="preview-apps">
      {visible.length ? visible.map(app => <AppIcon key={app.id} app={app} />) : <span>No apps</span>}
    </div>
  }
  return <WidgetContent manifest={item} fields={defaults(item)} />
}

export function Gallery({ selected }: { selected: number }) {
  const { layout, error, setError, change } = useLayout()
  const { snapshot } = useDock()
  const [category, setCategory] = useState('All Widgets')
  const [query, setQuery] = useState('')
  const [settings, setSettings] = useState(selected)
  const [dragging, setDragging] = useState('')
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null)
  const clickCancelled = useRef(false)
  const chosen = layout.items.find(widget => widget.key === settings)
  const chosenManifest = chosen && widgetManifest(chosen.id)
  const term = query.trim().toLowerCase()
  const matches = registry.filter(item => (category === 'All Widgets' || item.category === category)
    && (!term || `${item.name} ${item.category} ${item.summary}`.toLowerCase().includes(term)))

  function start(event: PointerEvent<HTMLButtonElement>) {
    if (event.button !== 0) return
    clickCancelled.current = false
    drag.current = { x: event.clientX, y: event.clientY, moved: false }
    event.currentTarget.setPointerCapture(event.pointerId)
  }
  function move(event: PointerEvent, id: string) {
    if (drag.current && Math.hypot(event.clientX - drag.current.x, event.clientY - drag.current.y) > dragThreshold) {
      drag.current.moved = true
      setDragging(id)
    }
  }
  function end(id: string) {
    if (drag.current?.moved) {
      clickCancelled.current = true
      void invoke('drop_gallery_widget', { id }).catch(error => setError(String(error)))
    }
    drag.current = null
    setDragging('')
  }

  return <main className="gallery">
    <aside className="gallery-sidebar">
      <label className="gallery-search"><span aria-hidden="true">⌕</span>
        <input placeholder="Search widgets" aria-label="Search widgets" value={query} onChange={event => setQuery(event.target.value)} />
      </label>
      <nav aria-label="Widget categories">
        {['All Widgets', ...categories].map(label => <button type="button" key={label}
          aria-current={category === label} onClick={() => setCategory(label)}>
          <span aria-hidden="true">{categoryIcons[label] ?? '▦'}</span>{label}
        </button>)}
      </nav>
    </aside>
    <section className="gallery-content">
      <header className="gallery-header">
        <div><h1>{category}</h1><span>{matches.length} {matches.length === 1 ? 'widget' : 'widgets'} · {layout.items.length} in bar</span></div>
        <button type="button" onClick={() => void change({ type: 'edit', editing: !layout.editing })}>
          {layout.editing ? 'Finish editing' : 'Edit bar'}
        </button>
      </header>
      {error && <p className="gallery-error" role="alert">{error}</p>}
      {chosen && chosenManifest && (
        <WidgetSettings key={chosen.key} widget={chosen} manifest={chosenManifest} change={change} close={() => setSettings(0)} />
      )}
      {!matches.length && <p className="gallery-empty">No widgets match your search.</p>}
      {categories.filter(label => matches.some(item => item.category === label)).map(label => (
        <section className="gallery-category" key={label}>
          {category === 'All Widgets' && <h2><span aria-hidden="true">{categoryIcons[label]}</span> {label}</h2>}
          <div className="preview-grid">
            {matches.filter(item => item.category === label).map(item => {
              const active = layout.items.filter(widget => widget.id === item.id)
              return <article key={item.id} className="preview-card" data-size={item.sizes[0]}>
                <button type="button" className="preview-add" title={`Add ${item.name}`} aria-label={`Add ${item.name}`}
                  data-dragging={dragging === item.id} disabled={item.view === 'apps' && active.length > 0}
                  onPointerDown={start} onPointerMove={event => move(event, item.id)} onPointerUp={() => end(item.id)}
                  onPointerCancel={() => { drag.current = null; setDragging('') }}
                  onClick={event => {
                    if (event.detail && clickCancelled.current) { clickCancelled.current = false; return }
                    void change({ type: 'add', id: item.id })
                  }}>
                  <Glass variant="tile"><LivePreview item={item} apps={snapshot.entries} /></Glass>
                </button>
                <div className="preview-caption">
                  <span>{item.name}</span>
                  {active.length > 0 && <button type="button" title={`Settings for ${item.name}`}
                    aria-label={`Settings for ${item.name}`} onClick={() => setSettings(active[0].key)}>⚙</button>}
                </div>
              </article>
            })}
          </div>
        </section>
      ))}
    </section>
  </main>
}
