import { useState } from 'react'
import type { FormEvent } from 'react'
import type { Fields, Manifest, Widget } from './registry'
import type { Change } from './useLayout'
import { WeatherLocation } from './WeatherLocation'

export function WidgetSettings({ widget, manifest, change, close }: {
  widget: Widget; manifest: Manifest; change: (change: Change) => Promise<boolean>; close: () => void
}) {
  const [draft, setDraft] = useState<Fields>(widget.fields)
  const [size, setSize] = useState(widget.size)
  async function save(event: FormEvent) {
    event.preventDefault()
    if (size !== widget.size && !await change({ type: 'resize', key: widget.key, size })) return
    if (await change({ type: 'configure', key: widget.key, fields: draft })) close()
  }
  return <form className="widget-settings-form" onSubmit={event => void save(event)}>
    <h2>{manifest.name}</h2>
    <label>Size
      <select value={size} onChange={event => setSize(Number(event.target.value))}>
        {manifest.sizes.map(size => <option value={size} key={size}>{size} × 1</option>)}
      </select>
    </label>
    {'city' in manifest.fields && 'latitude' in manifest.fields && <WeatherLocation draft={draft} select={place =>
      setDraft(fields => ({ ...fields, city: place.name, latitude: place.latitude, longitude: place.longitude }))} />}
    {Object.entries(manifest.fields).map(([key, field]) => {
      const value = draft[key] ?? field.initial
      const update = (value: Fields[string]) => setDraft(current => ({ ...current, [key]: value }))
      return <label key={key}>{field.label}
        {field.kind === 'select' ? (
          <select value={String(value)} onChange={event => update(event.target.value)}>
            {field.options?.map(option => <option key={option}>{option}</option>)}
          </select>
        ) : field.kind === 'boolean' ? (
          <input type="checkbox" checked={Boolean(value)} onChange={event => update(event.target.checked)} />
        ) : field.kind === 'textarea' ? (
          <textarea rows={3} maxLength={32768} value={String(value)} onChange={event => update(event.target.value)} />
        ) : (
          <input required={field.kind === 'number'} type={field.kind} min={field.min} max={field.max} step="any"
            value={String(value)} onChange={event => update(field.kind === 'number' && event.target.value ? event.target.valueAsNumber : event.target.value)} />
        )}
      </label>
    })}
    <div className="widget-actions"><button type="button" onClick={close}>Cancel</button><button type="submit">Save</button></div>
  </form>
}
