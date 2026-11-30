import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { Fields } from './registry'

interface Place { id: number; name: string; latitude: number; longitude: number; admin1?: string; country?: string }

export function WeatherLocation({ draft, select }: { draft: Fields; select: (place: Place) => void }) {
  const [query, setQuery] = useState(String(draft.city))
  const [matches, setMatches] = useState<Place[]>([])
  const [status, setStatus] = useState('')
  async function search() {
    setMatches([])
    setStatus('Searching…')
    try {
      const places = await invoke<Place[]>('search_weather_city', { query })
      setMatches(places)
      setStatus(places.length ? '' : 'No places found. Try a nearby city.')
    } catch (reason) {
      setStatus(String(reason))
    }
  }
  return <div className="weather-location">
    <label>Find a city
      <input value={query} onChange={event => setQuery(event.target.value)} maxLength={120} />
    </label>
    <div className="widget-actions"><button type="button" onClick={() => void search()} disabled={query.trim().length < 2}>Search places</button></div>
    {status && <p role="status">{status}</p>}
    {matches.length > 0 && <ul>{matches.map(place => <li key={place.id}>
      <button type="button" onClick={() => {
        select(place)
        setQuery(place.name)
        setMatches([])
      }}>{[place.name,place.admin1,place.country].filter(Boolean).join(', ')}</button>
    </li>)}</ul>}
  </div>
}
