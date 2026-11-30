import { Dock } from './components/Dock'
import { Settings } from './settings/Settings'
import { Gallery } from './widgets/Gallery'
import { Flyout } from './widgets/Flyout'
import './App.css'
import './widgets/widgets.css'

export default function App() {
  const params = new URLSearchParams(location.search)
  const selected = Number(params.get('widget') ?? 0)
  switch (params.get('view')) {
    case 'settings': return <Settings />
    case 'gallery': return <Gallery selected={selected} />
    case 'flyout': return <Flyout selected={selected} />
    default: return <Dock />
  }
}
