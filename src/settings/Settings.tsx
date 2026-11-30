import { useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { AppIcon } from '../components/AppIcon'
import { useDock } from '../components/useDock'
import { AppearancePage, GlassPage } from './AppearancePages'
import { Connections } from './Connections'
import { Layout } from './Layout'
import type { useAppearance } from './useAppearance'

const pages = [
  { id: 'appearance', title: 'Appearance', icon: '◈', description: 'Set the position, size, and colors of your dock.' },
  { id: 'glass', title: 'Glass', icon: '◐', description: 'Fine-tune the material and preview each quality tier.' },
  { id: 'layout', title: 'Dock layout', icon: '▦', description: 'Arrange your widgets and app groups from left to right.' },
  { id: 'apps', title: 'Pinned apps', icon: '⊞', description: 'Choose which apps stay on the dock.' },
  { id: 'connections', title: 'Connections', icon: '⇄', description: 'Connect the services your widgets use.' },
  { id: 'profile', title: 'Backup & reset', icon: '⇩', description: 'Move your setup between devices or return to defaults.' },
] as const

type Page = typeof pages[number]['id']

function Apps() {
  const { snapshot, error, run } = useDock()
  const pins = snapshot.entries.filter(app => app.pinned)
  return <>
    {error && <p className="settings-error" role="alert">{error}</p>}
    {snapshot.offerImport && <section className="import-offer">
      <h2>Import Windows pins</h2>
      <p>Add the {snapshot.windowsPinCount === 1 ? 'shortcut' : `${snapshot.windowsPinCount} shortcuts`} saved on your Windows taskbar.</p>
      <div className="settings-actions">
        <button type="button" className="primary" onClick={() => run('import_pins', { accept: true })}>Import pins</button>
        <button type="button" onClick={() => run('import_pins', { accept: false })}>Skip</button>
      </div>
    </section>}
    <section>
      <div className="section-heading">
        <h2>Pinned apps</h2>
        <button type="button" className="primary" onClick={() => run('pick_apps')}>Add apps</button>
      </div>
      {pins.length === 0 ? <p>Choose an app or drop an .exe or .lnk file onto the dock.</p> : (
        <ul className="pin-list">
          {pins.map(app => <li key={app.id}>
            <AppIcon app={app} /><span>{app.label}</span>
            <button type="button" aria-label={`Unpin ${app.label}`} onClick={() => run('unpin_app', { id: app.id })}>Unpin</button>
          </li>)}
        </ul>
      )}
      {snapshot.windowsPinCount > 0 && !snapshot.offerImport && (
        <button type="button" onClick={() => run('import_pins', { accept: true })}>Import Windows pins</button>
      )}
    </section>
  </>
}

function Backup({ saving }: { saving: boolean }) {
  const [running, setRunning] = useState(false)
  const [confirm, setConfirm] = useState<'import' | 'reset' | null>(null)
  const [message, setMessage] = useState('')
  const [error, setError] = useState('')
  const busy = saving || running
  async function run(action: 'export' | 'import' | 'reset') {
    setRunning(true)
    setConfirm(null)
    setMessage('')
    setError('')
    try {
      if (await invoke<boolean>('manage_profile', { action })) {
        setMessage({ export: 'Settings exported.', import: 'Settings imported and applied.', reset: 'Default settings restored.' }[action])
      }
    } catch (reason) { setError(String(reason)) }
    finally { setRunning(false) }
  }
  return <>
    <section>
      <h2>Configuration file</h2>
      <p>Save your appearance, widget layout, widget settings, and pinned apps to JSON. Account credentials stay in Windows Credential Manager.</p>
      <div className="settings-actions">
        <button type="button" className="primary" disabled={busy} onClick={() => void run('export')}>Export JSON</button>
        <button type="button" disabled={busy} onClick={() => setConfirm('import')}>Import JSON</button>
      </div>
    </section>
    <section>
      <h2>Restore defaults</h2>
      <p>Restore the original appearance, pinned apps, and widget layout.</p>
      <button type="button" disabled={busy} className="danger" onClick={() => setConfirm('reset')}>Reset settings</button>
    </section>
    {confirm && <section className="confirm-settings" aria-label="Confirm replacement">
      <h2>{confirm === 'import' ? 'Replace settings from a file?' : 'Reset your dock?'}</h2>
      <p>This replaces your current appearance, pinned apps, and widget layout.</p>
      <div className="settings-actions">
        <button type="button" autoFocus onClick={() => setConfirm(null)}>Cancel</button>
        <button type="button" className="danger" disabled={busy} onClick={() => void run(confirm)}>
          {confirm === 'import' ? 'Choose file' : 'Restore defaults'}
        </button>
      </div>
    </section>}
    {error && <p role="alert" className="settings-error">{error}</p>}
    {message && <p role="status">{message}</p>}
  </>
}

export function Settings({ appearance, update, systemLight, error, busy }: ReturnType<typeof useAppearance>) {
  const requested = new URLSearchParams(location.search).get('tab')
  const [tab, setTab] = useState<Page>(pages.find(page => page.id === requested)?.id ?? 'appearance')
  const { snapshot, run } = useDock()
  const [quitError, setQuitError] = useState('')
  const content = useRef<HTMLElement>(null)
  const page = pages.find(page => page.id === tab)!
  function navigate(next: Page) {
    const url = new URL(location.href)
    url.searchParams.set('tab', next)
    history.replaceState(null, '', url)
    setTab(next)
    content.current?.scrollTo(0, 0)
  }
  const appearanceProps = { appearance, update, systemLight }
  return <main className="settings">
    <aside className="settings-sidebar">
      <div className="settings-brand"><span className="settings-brand-icon" aria-hidden="true"><i /><i /><i /></span><strong>KULABAR</strong></div>
      <nav className="settings-tabs" aria-label="Settings pages">
        {pages.map(page => <button key={page.id} type="button" aria-current={page.id === tab} onClick={() => navigate(page.id)}><span aria-hidden="true">{page.icon}</span>{page.title}
          {page.id === 'apps' && snapshot.offerImport && <i title="Windows pins available" />}
        </button>)}
      </nav>
      <button type="button" className="settings-quit" onClick={() => {
        setQuitError('')
        void invoke('quit').catch(reason => setQuitError(String(reason)))
      }}>Quit and restore taskbar</button>
    </aside>
    <article className="settings-content" ref={content}>
      <header className="settings-header">
        <h1>{page.title}</h1>
        <p>{page.description}</p>
      </header>
      {(error || quitError) && <p className="settings-error" role="alert">{error || quitError}</p>}
      {snapshot.offerImport && tab === 'appearance' && <section className="import-offer first-start">
        <h2>Import your Windows pins?</h2>
        <div className="settings-actions">
          <button type="button" className="primary" onClick={() => navigate('apps')}>Review pins</button>
          <button type="button" onClick={() => run('import_pins', { accept: false })}>Skip</button>
        </div>
      </section>}
      {tab === 'appearance' && <AppearancePage {...appearanceProps} />}
      {tab === 'glass' && <GlassPage {...appearanceProps} />}
      {tab === 'layout' && <Layout />}
      {tab === 'apps' && <Apps />}
      {tab === 'connections' && <Connections />}
      {tab === 'profile' && <Backup saving={busy} />}
    </article>
  </main>
}
