import { useClock } from './useProvider'
import type { Fields, Manifest } from './registry'

function formatTime(date: Date, format: unknown, options: Intl.DateTimeFormatOptions = {}) {
  try {
    const hourCycle = format === '24-hour' ? 'h23' : format === '12-hour' ? 'h12' : undefined
    return new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit', hourCycle, ...options }).format(date)
  } catch {
    return 'Invalid time zone'
  }
}

const localZone = Intl.DateTimeFormat().resolvedOptions().timeZone
function zoneParts(now: Date, timeZone: string) {
  try {
    const entries = new Intl.DateTimeFormat('en-GB', {
      timeZone, hourCycle: 'h23', hour: 'numeric', minute: 'numeric', second: 'numeric',
    }).formatToParts(now)
    return Object.fromEntries(entries.map(part => [part.type, Number(part.value)]))
  } catch {
    return null
  }
}

function Dial({ now, zone, theme }: { now: Date; zone: string; theme: string }) {
  const time = zoneParts(now, zone)
  if (!time) return <span className="dial-error" title={'Invalid time zone: '+zone}>!</span>
  return <svg className={'analog-dial dial-'+theme} viewBox="0 0 40 40" role="img" aria-label={formatTime(now, 'System', { timeZone: zone })}>
    <circle className="dial-face" cx="20" cy="20" r="19" />
    {Array.from({ length: 12 }, (_, i) => <line key={i} className="dial-mark" x1="20" y1="4" x2="20" y2={i % 3 === 0 ? 7 : 5.5} transform={['rotate(',i*30,',20,20)'].join('')} />)}
    <line className="dial-hour" x1="20" y1="20" x2="20" y2="10" transform={['rotate(',30*(time.hour%12+time.minute/60),',20,20)'].join('')} />
    <line className="dial-minute" x1="20" y1="20" x2="20" y2="6" transform={['rotate(',6*(time.minute+time.second/60),',20,20)'].join('')} />
    <line className="dial-second" x1="20" y1="23" x2="20" y2="5.5" transform={['rotate(',6*time.second,',20,20)'].join('')} />
    <circle cx="20" cy="20" r="1.5" />
  </svg>
}

function dateText(date: Date, options: Intl.DateTimeFormatOptions) {
  return new Intl.DateTimeFormat(undefined, options).format(date)
}

function zoneLabel(zone: string) {
  return zone.split('/').at(-1)?.replaceAll('_', ' ') ?? zone
}

const patterns = ['abcdef','bc','abdeg','abcdg','bcfg','acdfg','acdefg','abc','abcdefg','abcdfg']
const strokes = { a:'2,2 10,2', b:'11,3 11,10', c:'11,12 11,19', d:'10,20 2,20', e:'1,19 1,12', f:'1,10 1,3', g:'2,11 10,11' }
function Segment({ char }: { char: string }) {
  const pattern = patterns[Number(char)]
  if (!/\d/.test(char) || !pattern) return <span data-digit="false">{char}</span>
  return <svg className="segment-digit" viewBox="-1 0 14 22" aria-hidden="true">
    {Object.entries(strokes).map(([key,points]) => <polyline key={key} points={points} data-lit={pattern.includes(key)} />)}
  </svg>
}

function Progress({ now, kind, detail }: { now: Date; kind: string; detail: boolean }) {
  const year = now.getFullYear(), month = now.getMonth(), day = now.getDate()
  const [start, end, label, count] = kind === 'day-progress'
    ? [new Date(year, month, day), new Date(year, month, day+1), dateText(now,{weekday:'short'}), 24]
    : kind === 'month-progress'
      ? [new Date(year, month, 1), new Date(year, month+1, 1), dateText(now,{month:'short'}), new Date(year,month+1,0).getDate()]
      : [new Date(year,0,1),new Date(year+1,0,1),String(year),52]
  const progress = (now.getTime()-start.getTime())/(end.getTime()-start.getTime())
  const percent = Math.floor(100 * progress)
  return <div className="progress-grid" title={label+' '+percent+'% elapsed'}>
    <div className="progress-dots" data-detailed={detail}>
      {Array.from({ length: count }, (_, index) => <i key={index} data-complete={index < Math.floor(progress*count)} />)}
    </div><div><span>{label}</span><strong>{percent}%</strong></div>
  </div>
}

export function ClockWidget({ manifest, fields, detail }: { manifest: Manifest; fields: Fields; detail: boolean }) {
  const now = useClock()
  const time = formatTime(now, fields.format, detail && manifest.id === 'clock' ? { second: '2-digit' } : {})
  const validZone = String(fields.zone || localZone)
  const zones = [...new Set(String(fields.zones || '').split(/[\n,]+/).map(zone=>zone.trim()).filter(Boolean))].slice(0, detail ? 12 : 3)
  switch (manifest.id) {
    case 'flip-clock':
      return <div className="clock-digits flip-clock" aria-label={time} title={time}>{Array.from(time).map((char,i)=>
        <span data-digit={/\d/.test(char)} key={i+'-'+char}>{char}</span>)}</div>
    case 'segment-clock':
      return <div className="clock-digits segment-clock" aria-label={time} title={time}>{Array.from(time).map((char,i)=>
        <Segment key={i} char={char} />)}</div>
    case 'analog-classic':
    case 'analog-dark':
    case 'analog-minimal':
      return <div className="clock-dial-only"><Dial now={now} zone={validZone} theme={manifest.id.split('-')[1]} /></div>
    case 'world-clock-list':
    case 'world-clock-dials':
      return zones.length ? <div className={'world-zones '+manifest.id}>{zones.map(zone=>
        <div key={zone} title={zone}>
          {manifest.id === 'world-clock-dials' && <Dial now={now} zone={zone} theme="minimal" />}
          <small>{zoneLabel(zone)}</small>
          {manifest.id === 'world-clock-list' && <strong>{formatTime(now, fields.format, { timeZone: zone })}</strong>}
        </div>)}</div> : <div className="widget-readout"><span>Add an IANA time zone</span></div>
    case 'world-time':
      return <div className="widget-readout"><strong>{formatTime(now,fields.format,{timeZone:validZone})}</strong>
        <span>{zoneLabel(validZone)} · {zoneParts(now,validZone) && dateText(now,{timeZone:validZone,timeZoneName:'shortOffset',hour:'numeric'}).split(' ').at(-1)}</span></div>
    case 'day-number':
      return <time className="widget-readout calendar-number" dateTime={now.toISOString()}>
        <span>{dateText(now, { weekday: 'short' })}</span><strong>{now.getDate()}</strong></time>
    case 'date':
      return <time className="widget-readout" dateTime={now.toISOString()}>
        <strong>{dateText(now, { month: 'short', day: 'numeric' })}</strong><span>{dateText(now,{weekday:'long'})}</span></time>
    case 'day-progress':
    case 'month-progress':
    case 'year-progress':
      return <Progress now={now} kind={manifest.id} detail={detail} />
    default:
      return <time dateTime={now.toISOString()} className="widget-readout digital-clock">
        <strong>{time}</strong><span>{dateText(now, { dateStyle: detail ? 'full' : 'medium' })}</span></time>
  }
}
