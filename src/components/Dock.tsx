import { useEffect, useRef, useState } from 'react'
import type { MouseEvent, PointerEvent } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { AppIcon } from './AppIcon'
import { Clock } from './Clock'
import { useDock } from './useDock'
import type { DockEntry } from './useDock'

type Drag = { id: string; x: number; y: number; moved: boolean }

export function Dock() {
  const { snapshot, error, setError, run } = useDock()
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
    const style = getComputedStyle(element)
    const frame = Number.parseFloat(style.paddingLeft) + Number.parseFloat(style.paddingRight)
      + Number.parseFloat(style.borderLeftWidth) + Number.parseFloat(style.borderRightWidth)
    const gap = Number.parseFloat(style.columnGap)
    let proposed = 0
    const observer = new ResizeObserver(() => {
      const listWidth = list.getBoundingClientRect().width
      const width = Math.ceil(frame + actions.getBoundingClientRect().width + (listWidth ? gap + listWidth : 0))
      if (width !== proposed) {
        proposed = width
        void invoke('size_bar', { width }).catch(reason => setError(String(reason)))
      }
    })
    observer.observe(list)
    observer.observe(actions)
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

  const pinned = snapshot.entries.filter(app => app.pinned)
  const running = snapshot.entries.filter(app => !app.pinned)

  return (
    <main className="dock" ref={dock} data-file-over={fileOver} aria-label="KULABAR">
      <div className="app-scroll" hidden={snapshot.entries.length === 0}
        onWheel={event => { event.currentTarget.scrollLeft += event.deltaY }}>
        <div className="app-list" ref={icons}>
          {pinned.length > 0 && <div className="app-group" role="group" aria-label="Pinned apps">{pinned.map(appButton)}</div>}
          {running.length > 0 && <div className="app-group" role="group" aria-label="Running apps">{running.map(appButton)}</div>}
        </div>
      </div>
      <div className="bar-controls" ref={controls}>
        <button className="add-app" type="button" onClick={() => run('pick_apps')} title="Pin an app" aria-label="Pin an app">+</button>
        {error && <button className="bar-error" type="button" title={error} onClick={() => setError('')} role="status">{error}</button>}
        <Clock />
        <button className="chevron" type="button" title="Settings" aria-label="Open KULABAR settings"
          onClick={() => run('open_settings')}>
          <span aria-hidden="true" />
        </button>
      </div>
    </main>
  )
}
