import { useClock, useProvider } from './useProvider'
import type { Fields, Manifest } from './registry'

export interface WeatherReading {
  current: Record<string, number | string>
  daily?: Record<string, (number | string)[]>
  hourly?: Record<string, (number | string)[]>
  timezone?: string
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
  return typeof value === 'number' ? Math.round(unit === 'F' ? value * 1.8 + 32 : value) + '°' : '—'
}
function formattedWallTime(value: unknown, format: unknown) {
  if (typeof value !== 'string') return '—'
  const date = new Date(value.slice(0,16) + 'Z')
  if (!Number.isFinite(date.getTime())) return '—'
  return new Intl.DateTimeFormat(undefined, { hour:'numeric', minute:'2-digit', timeZone:'UTC',
    hourCycle: format === '24-hour' ? 'h23' : format === '12-hour' ? 'h12' : undefined }).format(date)
}
function Reading({ value, label, warning }: { value: string; label: string; warning: string | null }) {
  return <div className="widget-readout"><strong>{value}</strong><span>{label}</span>
    {warning && <span className="widget-warning" title={warning} role="img" aria-label={warning}>⚠</span>}
  </div>
}

function Moon() {
  const now = useClock()
  const synodic = 29.53058867
  const frac = ((now.getTime() - Date.UTC(2000,0,6,18,14)) / 86400000 % synodic + synodic) % synodic / synodic
  const [symbol,label] = [
    ['●','New moon'],['◔','Waxing crescent'],['◐','First quarter'],['◕','Waxing gibbous'],
    ['○','Full moon'],['◕','Waning gibbous'],['◑','Last quarter'],['◔','Waning crescent'],
  ][Math.round(frac * 8) % 8]
  const illuminated = Math.round((1 - Math.cos(frac * Math.PI * 2)) * 50)
  return <div className="weather-reading weather-night"><span className="weather-symbol" aria-hidden="true">{symbol}</span>
    <Reading value={illuminated+'%'} label={label} warning={null} />
  </div>
}

function TodayWeather({ data, fields, warning, clockFirst }: {
  data: WeatherReading | null; fields: Fields; warning: string | null; clockFirst: boolean
}) {
  const now = useClock()
  const time = new Intl.DateTimeFormat(undefined, { hour:'numeric', minute:'2-digit', hourCycle:fields.format==='24-hour'?'h23':fields.format==='12-hour'?'h12':undefined }).format(now)
  const day = new Intl.DateTimeFormat(undefined,{weekday:'short',day:'numeric',month:'short'}).format(now)
  const temp = degrees(data?.current.temperature_2m,fields.unit)
  if (!clockFirst) return <Reading value={day} label={time+' · '+temp} warning={warning} />
  return <div className="weather-clock">
    <time className="weather-clock-date" dateTime={now.toISOString()}><strong>{time}</strong><span>{day}</span></time>
    <span className="weather-clock-temp" title="Current temperature">{temp}</span>
    {warning && <span className="widget-warning" title={warning} role="img" aria-label={warning}>⚠</span>}
  </div>
}

function Forecast({ data, fields, warning, hourly, detail }: {
  data: WeatherReading; fields: Fields; warning: string | null; hourly: boolean; detail: boolean
}) {
  const series = hourly ? data.hourly : data.daily
  const times = series?.time ?? []
  const offset = hourly ? Math.max(0,times.findIndex(value=>String(value)>=String(data.current.time??'').slice(0,13)+':00')) : 0
  const length = detail ? 7 : 3
  return <div className="forecast-grid" data-expanded={detail}>
    {times.slice(offset,offset+length).map((value,i)=>{
      const index = offset + i
      const temp = series?.[hourly?'temperature_2m':'temperature_2m_max']?.[index]
      const code = Number(series?.weather_code?.[index] ?? 3)
      const label = hourly ? formattedWallTime(value,fields.format)
        : new Intl.DateTimeFormat(undefined,{weekday:'short',timeZone:'UTC'}).format(new Date(String(value)+'T00:00:00Z'))
      return <div key={value} title={describeWeather(code)[0]}><small>{label}</small><span aria-hidden="true">{describeWeather(code)[1]}</span>
        <strong>{degrees(temp,fields.unit)}</strong>{detail && !hourly && <small>Low {degrees(series?.temperature_2m_min?.[index],fields.unit)}</small>}</div>
    })}
    {!times.length && <span>Forecast unavailable</span>}
    {warning && <span className="widget-warning" title={warning} aria-label={warning}>⚠</span>}
  </div>
}

function Conditions({ manifest, fields, detail }: { manifest: Manifest; fields: Fields; detail: boolean }) {
  const provider = manifest.providers[0]
  const { data, warning } = useProvider<WeatherReading>(provider, fields, manifest.refresh)
  if (manifest.id === 'today' || manifest.id === 'clock-weather') {
    return <TodayWeather data={data} fields={fields} warning={warning} clockFirst={manifest.id==='clock-weather'} />
  }
  if (!data) return <Reading value={String(fields.city)} label={warning || 'Loading…'} warning={warning} />
  const current = data.current
  const [condition, icon, tone] = describeWeather(Number(current.weather_code ?? 0), current.is_day !== 0)
  switch (manifest.id) {
    case 'weather-forecast':
    case 'weather-hourly':
      return <Forecast data={data} fields={fields} warning={warning} detail={detail} hourly={manifest.id==='weather-hourly'} />
    case 'weather-air-quality': {
      const value = fields.aqi === 'US' ? current.us_aqi : current.european_aqi
      return <><Reading value={value == null ? '—' : 'AQI '+value} label={String(fields.aqi)+' air quality'} warning={warning} />
        {detail && <p>PM2.5 {current.pm2_5 ?? '—'} µg/m³ · PM10 {current.pm10 ?? '—'} µg/m³</p>}</>
    }
    case 'weather-uv': {
      const uv = Number(data.daily?.uv_index_max?.[0])
      const levels = uv < 3 ? 'Low' : uv < 6 ? 'Moderate' : uv < 8 ? 'High' : uv < 11 ? 'Very high' : 'Extreme'
      return <Reading value={Number.isFinite(uv) ? uv.toFixed(1) : '—'} label={Number.isFinite(uv)?'UV · '+levels:'UV index'} warning={warning} />
    }
    case 'weather-sun':
      return <Reading value={formattedWallTime(data.daily?.sunrise?.[0],fields.format)}
        label={'Sunset '+formattedWallTime(data.daily?.sunset?.[0],fields.format)} warning={warning} />
    case 'weather-wind': {
      const direction = Number(current.wind_direction_10m ?? 0)
      const cardinal = ['N','NE','E','SE','S','SW','W','NW'][Math.round(direction/45)%8]
      return <Reading value={current.wind_speed_10m == null?'—':current.wind_speed_10m+' km/h'} label={'Wind · '+cardinal} warning={warning} />
    }
    default:
      return <div className={'weather-reading weather-'+tone}>
        <span className="weather-symbol" aria-hidden="true" title={condition}>{icon}</span>
        <Reading value={degrees(current.temperature_2m,fields.unit)}
          label={detail ? condition : manifest.id==='weather-compact' ? condition : String(fields.city)} warning={warning} />
        {detail && <dl>
          <div><dt>Location</dt><dd>{fields.city}</dd></div>
          <div><dt>Feels like</dt><dd>{degrees(current.apparent_temperature,fields.unit)}</dd></div>
          <div><dt>Humidity</dt><dd>{current.relative_humidity_2m ?? '—'}%</dd></div>
          <div><dt>Wind</dt><dd>{current.wind_speed_10m ?? '—'} km/h</dd></div>
        </dl>}
      </div>
  }
}

export function WeatherWidget(props: { manifest: Manifest; fields: Fields; detail: boolean }) {
  return props.manifest.id==='weather-moon' ? <Moon /> : <Conditions {...props} />
}
