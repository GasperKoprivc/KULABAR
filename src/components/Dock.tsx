import { useEffect, useRef, useState } from 'react'
import type { MouseEvent, PointerEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { AppIcon } from './AppIcon'
import { Glass } from '../glass/Glass'
import { widgetManifest } from '../widgets/registry'
import type { Widget } from '../widgets/registry'
import { useLayout } from '../widgets/useLayout'
import { WidgetContent } from '../widgets/WidgetContent'
import { useDock } from './useDock'
import type { DockEntry } from './useDock'

type Drag = { id: string; x: number; y: number; moved: boolean }

export function Dock() {
  const { snapshot, error: appError, setError, run } = useDock()
  const { layout, error: layoutError, setError: setLayoutError, change } = useLayout()
  const error = appError || layoutError
  const widgetDrag = useRef<number | null>(null)
  const [movingWidget, setMovingWidget] = useState(0)
  const [targetWidget, setTargetWidget] = useState(0)
  const dock = useRef<HTMLElement>(null)
  const icons = useRef<HTMLDivElement>(null)
  const controls = useRef<HTMLDivElement>(null)
  const gesture = useRef<Drag | null>(null)
  const suppressClick = useRef(false)
  const [target, setTarget] = useState('')
  const [dragging, setDragging] = useState('')
  const [fileOver, setFileOver] = useState(false)

  useEffect(() => {
    const element = dock.current
    const list = icons.current
    const actions = controls.current
    if (!element || !list || !actions) return
    let proposed = 0
    const observer = new ResizeObserver(() => {
      const style = getComputedStyle(element)
      const frame = Number.parseFloat(style.paddingLeft) + Number.parseFloat(style.paddingRight)
        + Number.parseFloat(style.borderLeftWidth) + Number.parseFloat(style.borderRightWidth)
      const gap = Number.parseFloat(style.columnGap)
      const listWidth = list.getBoundingClientRect().width
      const width = Math.ceil(frame + actions.getBoundingClientRect().width + (listWidth ? gap + listWidth : 0))
      if (width !== proposed) {
        proposed = width
        void invoke('size_bar', { width }).catch(reason => setError(String(reason)))
      }
    })
    observer.observe(list)
    observer.observe(actions)
    observer.observe(element)
    return () => observer.disconnect()
  }, [setError])

  useEffect(() => {
    let mounted = true
    const registration = listen<boolean>('dock-file-over', ({ payload }) => {
      if (mounted) setFileOver(payload)
    })
    void registration.catch(reason => { if (mounted) setError(String(reason)) })
    return () => {
      mounted = false
      void registration.then(unlisten => unlisten()).catch(() => {})
    }
  }, [setError])

  function dropTarget(event: PointerEvent, app: DockEntry) {
    const button = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLButtonElement>('[data-app-id]')
    return button?.dataset.pinned === String(app.pinned) ? button.dataset.appId ?? '' : ''
  }

  function startDrag(event: PointerEvent<HTMLButtonElement>, id: string) {
    if (event.button !== 0) return
    suppressClick.current = false
    gesture.current = { id, x: event.clientX, y: event.clientY, moved: false }
    event.currentTarget.setPointerCapture(event.pointerId)
  }

  function moveDrag(event: PointerEvent<HTMLButtonElement>, app: DockEntry) {
    const drag = gesture.current
    if (drag?.id !== app.id) return
    if (!drag.moved && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 6) return
    drag.moved = true
    setDragging(app.id)
    setTarget(dropTarget(event, app))
  }

  function endDrag(event: PointerEvent<HTMLButtonElement>, app: DockEntry) {
    const drag = gesture.current
    const to = dropTarget(event, app)
    if (drag?.moved) {
      suppressClick.current = true
      if (to && to !== app.id) run('reorder_apps', { from: app.id, to })
    }
    cancelDrag()
  }

  function cancelDrag() {
    gesture.current = null
    setDragging('')
    setTarget('')
  }

  function openMenu(event: MouseEvent<HTMLButtonElement>, app: DockEntry) {
    event.preventDefault()
    const bounds = event.currentTarget.getBoundingClientRect()
    run('app_menu', { id: app.id, x: bounds.left, y: bounds.top })
  }

  function appButton(app: DockEntry) {
    const count = app.windows.length
    const title = count === 1 ? app.windows[0].title
      : count > 1 ? [app.label, ...app.windows.map(window => window.title)].join('\n') : app.label

    return (
      <button
        key={app.id}
        type="button"
        className="app-button"
        data-app-id={app.id}
        data-pinned={app.pinned}
        data-focused={app.focused}
        data-dragging={app.id === dragging}
        data-drop-target={app.id === target && target !== dragging}
        title={title}
        aria-label={count > 1 ? `${app.label}, ${count} windows` : app.label}
        onClick={event => {
          if (event.detail && suppressClick.current) {
            suppressClick.current = false
            return
          }
          run('activate_app', { id: app.id, newInstance: false })
        }}
        onAuxClick={event => {
          if (event.button === 1) {
            event.preventDefault()
            run('activate_app', { id: app.id, newInstance: true })
          } else if (event.button === 2) {
            openMenu(event, app)
          }
        }}
        onContextMenu={event => {
          event.preventDefault()
          event.stopPropagation()
          if (event.button !== 2) openMenu(event, app)
        }}
        onPointerDown={event => startDrag(event, app.id)}
        onPointerMove={event => moveDrag(event, app)}
        onPointerUp={event => endDrag(event, app)}
        onPointerCancel={cancelDrag}
      >
        <AppIcon app={app} />
        {count > 1 && <span className="window-count" aria-hidden="true">{count}</span>}
        {count > 0 && <span className="running-indicator" aria-hidden="true" />}
      </button>
    )
  }

  function findWidgetTarget(event: PointerEvent) {
    return document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>('[data-widget-key]')
  }

  function endWidgetDrag(event: PointerEvent) {
    const key = widgetDrag.current
    const over = findWidgetTarget(event)
    widgetDrag.current = null
    setMovingWidget(0)
    setTargetWidget(0)
    if (key === null || !over) return
    const bounds = over.getBoundingClientRect()
    const target = Number(over.dataset.widgetKey)
    if (key === target) return
    const index = layout.items.findIndex(item => item.key === target)
    const before = event.clientX < bounds.left + bounds.width / 2 ? target : layout.items[index + 1]?.key
    void change({ type: 'move', key, before })
  }

  function renderWidget(widget: Widget) {
    const manifest = widgetManifest(widget.id)
    if (!manifest) return null
    const apps = manifest.view === 'apps'
      ? snapshot.entries.filter(app => app.pinned === (widget.id === 'pinned-apps')) : undefined
    if (apps && !apps.length && !layout.editing) return null
    const block = <Glass variant="tile"><WidgetContent manifest={manifest} fields={widget.fields} widgetKey={widget.key} interactive={!manifest.flyout && !layout.editing} /></Glass>
    return (
      <div className="dock-widget" key={widget.key} data-size={widget.size} data-widget-key={widget.key}
        data-widget={widget.id} data-view={manifest.view}
        data-app-group={Boolean(apps)} data-moving={movingWidget === widget.key}
        data-target={targetWidget === widget.key && targetWidget !== movingWidget}>
        {apps ? apps.length ? <div className="app-group" role="group" aria-label={manifest.name} inert={layout.editing}>{apps.map(appButton)}</div>
          : <div className="dock-empty-apps">{manifest.name}</div>
          : (manifest.flyout || widget.id === 'show-desktop') && !layout.editing ? (
            <button className="dock-widget-hit" type="button" title={manifest.name} aria-label={`Open ${manifest.name}`}
              onClick={event => {
                if (widget.id === 'show-desktop') {
                  run('widget_system_action', { action: 'desktop' })
                  return
                }
                const box = event.currentTarget.getBoundingClientRect()
                run('open_widget_flyout', { key: widget.key, anchor: Math.round(box.left + box.width / 2) })
              }}>{block}</button>
          ) : block}
        {layout.editing && <div className="widget-edit-actions">
          <button type="button" className="widget-remove" title="Remove" aria-label={`Remove ${manifest.name}`}
            onClick={() => void change({ type: 'remove', key: widget.key })}>−</button>
          <button type="button" className="widget-move" title="Drag to reorder. Use Left or Right with the keyboard."
            aria-label={`Move ${manifest.name}`}
            onPointerDown={event => {
              if (event.button !== 0) return
              event.currentTarget.setPointerCapture(event.pointerId)
              widgetDrag.current = widget.key
              setMovingWidget(widget.key)
            }}
            onPointerMove={event => { if (widgetDrag.current !== null) setTargetWidget(Number(findWidgetTarget(event)?.dataset.widgetKey ?? 0)) }}
            onPointerUp={endWidgetDrag}
            onPointerCancel={() => { widgetDrag.current = null; setMovingWidget(0); setTargetWidget(0) }}
            onKeyDown={event => {
              const index = layout.items.findIndex(item => item.key === widget.key)
              if (event.key === 'ArrowLeft' && index > 0) {
                event.preventDefault()
                void change({ type: 'move', key: widget.key, before: layout.items[index - 1].key })
              }
              if (event.key === 'ArrowRight' && index < layout.items.length - 1) {
                event.preventDefault()
                void change({ type: 'move', key: widget.key, before: layout.items[index + 2]?.key })
              }
            }}>⠿</button>
          <button type="button" title="Widget settings" aria-label={`Configure ${manifest.name}`}
            onClick={() => run('open_gallery', { key: widget.key })}>⚙</button>
        </div>}
      </div>
    )
  }

  return (
    <main className="dock" ref={dock} data-file-over={fileOver} data-editing={layout.editing} aria-label="KULABAR"
      onContextMenu={event => { event.preventDefault(); run('bar_menu') }}>
      <div className="app-scroll" hidden={layout.items.length === 0}
        onWheel={event => { event.currentTarget.scrollLeft += event.deltaY }}>
        <div className="dock-widgets" ref={icons}>{layout.items.map(renderWidget)}</div>
      </div>
      <div className="bar-controls" ref={controls}>
        {layout.editing && <button className="add-app" type="button" onClick={() => run('pick_apps')} title="Pin an app" aria-label="Pin an app">+</button>}
        {error && <button className="bar-error" type="button" title={error} onClick={() => { setError(''); setLayoutError('') }} role="status">{error}</button>}
        <button className="add-app" type="button" aria-label="Widget gallery" title="Widget gallery"
          onClick={() => run('open_gallery')}>▦</button>
        {layout.editing && <button className="add-app" type="button" aria-label="Finish editing"
          title="Finish editing" onClick={() => void change({ type: 'edit', editing: false })}>✓</button>}
        <button className="chevron" type="button" title="Settings" aria-label="Open KULABAR settings"
          onClick={() => run('open_settings')}>
          <span aria-hidden="true" />
        </button>
      </div>
    </main>
  )
}
