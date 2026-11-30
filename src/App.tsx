import { Dock } from './components/Dock'
import { Settings } from './settings/Settings'
import './App.css'

export default function App() {
  return new URLSearchParams(location.search).get('view') === 'settings' ? <Settings /> : <Dock />
}
