import { useState } from 'react'
import { Connections } from './Connections'
import { AppIcon } from '../components/AppIcon'
import { useDock } from '../components/useDock'

export function Settings() {
  const { snapshot, error, run } = useDock()
  const [tab, setTab] = useState(new URLSearchParams(location.search).get('tab') === 'connections' ? 'connections' : 'general')
  const tabs = <nav className="settings-tabs" aria-label="Settings pages">
    <button type="button" aria-current={tab === 'general'} onClick={() => setTab('general')}>General</button>
    <button type="button" aria-current={tab === 'connections'} onClick={() => setTab('connections')}>Connections</button>
  </nav>
  const pins = snapshot.entries.filter(app => app.pinned)
  const canImport = snapshot.windowsPinCount > 0

  if (tab === 'connections') {
    return <main className="settings"><h1>KULABAR Settings</h1>{tabs}<Connections /></main>
  }
  return (
    <main className="settings">
      <h1>KULABAR Settings</h1>
      {tabs}
      {error && <p className="settings-error" role="alert">{error}</p>}
      {snapshot.offerImport && (
        <section className="import-offer">
          <h2>Import Windows pins</h2>
          <p>Add the {snapshot.windowsPinCount === 1 ? 'shortcut' : `${snapshot.windowsPinCount} shortcuts`} Windows has saved for its taskbar.</p>
          <div className="settings-actions">
            <button type="button" className="primary" onClick={() => run('import_pins', { accept: true })}>Import pins</button>
            <button type="button" onClick={() => run('import_pins', { accept: false })}>Skip</button>
          </div>
        </section>
      )}
      <section>
        <div className="section-heading">
          <h2>Pinned apps</h2>
          <button type="button" className="primary" onClick={() => run('pick_apps')}>Add apps</button>
        </div>
        {pins.length === 0 ? <p>Choose an app or drop an .exe or .lnk file onto the dock.</p> : (
          <ul className="pin-list">
            {pins.map(app => (
              <li key={app.id}>
                <AppIcon app={app} />
                <span>{app.label}</span>
                <button type="button" aria-label={`Unpin ${app.label}`} onClick={() => run('unpin_app', { id: app.id })}>Unpin</button>
              </li>
            ))}
          </ul>
        )}
        {canImport && !snapshot.offerImport && (
          <button type="button" onClick={() => run('import_pins', { accept: true })}>Import Windows pins</button>
        )}
      </section>
      <section>
        <h2>Widgets</h2>
        <p>Choose widgets, arrange the bar and adjust individual widget settings.</p>
        <button type="button" onClick={() => run('open_gallery')}>Open widget gallery</button>
      </section>
      <section>
        <h2>Windows taskbar</h2>
        <p>Exit KULABAR to restore your previous taskbar behavior.</p>
        <button type="button" onClick={() => run('quit')}>Quit and restore taskbar</button>
      </section>
    </main>
  )
}
