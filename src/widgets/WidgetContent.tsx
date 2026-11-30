import { useClock, useProvider } from './useProvider'
import type { Fields, Manifest } from './registry'

export interface SystemReading { cpu: number; ram: number; used: number; total: number; uptime: number }
export interface WeatherReading {
  current: Record<string, number | string>
  daily?: Record<string, (number | string)[]>
  hourly?: Record<string, (number | string)[]>
  timezone?: string
}

function formatTime(date: Date, format: unknown, options: Intl.DateTimeFormatOptions = {}) {
  const hourCycle = format === '24-hour' ? 'h23' : format === '12-hour' ? 'h12' : undefined
  try {
    return new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit', hourCycle, ...options }).format(date)
  } catch {
    return 'Invalid time zone'
  }
}

function ClockDisplay({ fields, detail }: { fields: Fields; detail: boolean }) {
  const now = useClock()
  const day = new Intl.DateTimeFormat(undefined, { dateStyle: detail ? 'full' : 'medium' }).format(now)
  return <time dateTime={now.toISOString()} className="widget-readout">
    <strong>{formatTime(now, fields.format, detail ? { second: '2-digit' } : {})}</strong><span>{day}</span>
  </time>
}

function describeWeather(code: number, day = true): [string, string, string] {
  if (code === 0) return [day ? 'Clear' : 'Clear night', day ? '☀' : '☾', day ? 'clear' : 'night']
  if (code <= 3) return [code === 3 ? 'Overcast' : 'Partly cloudy', '☁', 'cloud']
  if (code <= 48) return ['Fog', '≋', 'cloud']
  if (code <= 57) return ['Drizzle', '☂', 'rain']
  if (code <= 67 || (code >= 80 && code <= 82)) return ['Rain', '☂', 'rain']
  if (code <= 86) return ['Snow', '❄', 'snow']
  return ['Thunderstorms', 'ϟ', 'rain']
}

function degrees(value: unknown, unit: unknown) {
  if (typeof value !== 'number') return '—'
  return Math.round(unit === 'F' ? value * 1.8 + 32 : value) + '°'
}

function Warning({ message }: { message: string | null }) {
  return message && <span className="widget-warning" title={message} role="img" aria-label={message}>⚠</span>
}

function EmptyReading({ title, warning, pending }: { title: string; warning: string | null; pending: boolean }) {
  return <div className="widget-readout">
    <strong>{title}</strong><span>{pending ? 'Loading…' : warning || 'No data yet'}</span>
    <Warning message={warning} />
  </div>
}

function Ring({ label, value }: { label: string; value: number }) {
  return <div className="widget-ring" title={`${label} ${Math.round(value)}%`}>
    <svg viewBox="0 0 40 40" aria-hidden="true">
      <circle className="ring-track" cx="20" cy="20" r="17" />
      <circle className="ring-progress" cx="20" cy="20" r="17" pathLength="100"
        strokeDasharray={`${Math.min(100, Math.max(0, value))} 100`} />
    </svg>
    <span><b>{Math.round(value)}</b><small>{label}</small></span>
  </div>
}

function Stats({ manifest, fields, detail }: { manifest: Manifest; fields: Fields; detail: boolean }) {
  const { data, warning } = useProvider<SystemReading>('system', fields, manifest.refresh)
  if (!data) return <EmptyReading title="System" warning={warning} pending={!warning} />
  return <div className={detail ? 'stats-detail' : 'ring-pair'}>
    <Ring label="CPU" value={data.cpu} /><Ring label="RAM" value={data.ram} />
    {detail && <p>{(data.used / 1073741824).toFixed(1)} of {(data.total / 1073741824).toFixed(1)} GiB of memory in use</p>}
    <Warning message={warning} />
  </div>
}

function Weather({ manifest, fields, detail }: { manifest: Manifest; fields: Fields; detail: boolean }) {
  const { data, warning } = useProvider<WeatherReading>('weather', fields, manifest.refresh)
  if (!data) return <EmptyReading title={String(fields.city)} warning={warning} pending={!warning} />
  const current = data.current
  const [condition, icon, tone] = describeWeather(Number(current.weather_code), current.is_day !== 0)
  return <div className={`weather-reading weather-${tone}`}>
    <span className="weather-symbol" aria-hidden="true">{icon}</span>
    <div className="widget-readout"><strong>{degrees(current.temperature_2m, fields.unit)}</strong>
      <span title={condition}>{detail ? condition : String(fields.city)}</span></div>
    {detail && <dl>
      <div><dt>Location</dt><dd>{fields.city}</dd></div>
      <div><dt>Feels like</dt><dd>{degrees(current.apparent_temperature, fields.unit)}</dd></div>
      <div><dt>Humidity</dt><dd>{current.relative_humidity_2m}%</dd></div>
      <div><dt>Wind</dt><dd>{current.wind_speed_10m} km/h</dd></div>
    </dl>}
    <Warning message={warning} />
  </div>
}

export function WidgetContent({ manifest, fields, detail = false }: {
  manifest: Manifest; fields: Fields; detail?: boolean
}) {
  switch (manifest.view) {
    case 'clock': return <ClockDisplay fields={fields} detail={detail} />
    case 'rings': return <Stats manifest={manifest} fields={fields} detail={detail} />
    case 'weather': return <Weather manifest={manifest} fields={fields} detail={detail} />
    default: return <div className="widget-readout"><span>{manifest.summary}</span></div>
  }
}
