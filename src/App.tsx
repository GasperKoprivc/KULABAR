import { useEffect, useRef } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { Clock } from './components/Clock'
import { Settings } from './settings/Settings'
import './App.css'

function Bar() {
  const dock = useRef<HTMLElement>(null)
  useEffect(() => {
    const element = dock.current
    if (!element) return
    const observer = new ResizeObserver(() => {
      void invoke('size_bar', { width: Math.ceil(element.getBoundingClientRect().width) })
    })
    observer.observe(element)
    return () => observer.disconnect()
  }, [])

  return (
    <main className="dock" ref={dock} aria-label="KULABAR">
      <div className="demo-apps" aria-hidden="true">
        <span>▦</span><span>◈</span><span>⌘</span>
      </div>
      <Clock />
      <button className="chevron" type="button" title="Settings" aria-label="Open KULABAR settings"
        onClick={() => void invoke('open_settings')}>
        <span aria-hidden="true" />
      </button>
    </main>
  )
}

export default function App() {
  return new URLSearchParams(location.search).get('view') === 'settings' ? <Settings /> : <Bar />
}
