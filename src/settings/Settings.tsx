import { invoke } from '@tauri-apps/api/core'

export function Settings() {
  return (
    <main className="settings">
      <h1>KULABAR Settings</h1>
      <section>
        <h2>Windows taskbar</h2>
        <p>Exit KULABAR to restore your previous taskbar behavior.</p>
        <button type="button" onClick={() => void invoke('quit')}>Quit and restore taskbar</button>
      </section>
    </main>
  )
}
