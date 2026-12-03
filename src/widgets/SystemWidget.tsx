import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { useProvider } from './useProvider'
import type { Fields, Manifest } from './registry'

interface Item { name?: string; label?: string; path: string; total?: number; available?: number; removable?: boolean }
interface Metric { name: string; value: number }
interface Data {
  cpu?: number | Metric[] | null
  ram?: number | Metric[]
  used?: number
  total?: number
  uptime?: number
  usage?: number | null
  temperature?: number | null
  vram?: number | null
  vramTotal?: number | null
  source?: string
  percent?: number | null
  seconds?: number | null
  plugged?: boolean
  locale?: string
  level?: number
  output?: string | null
  devices?: string[]
  muted?: boolean | null
  micMuted?: boolean | null
  volume?: number | null
  light?: boolean
  wifi?: boolean | null
  bluetooth?: boolean | null
  ms?: number
  down?: number
  up?: number
  history?: number[]
  items?: Item[]
  folder?: string
  count?: number
  bytes?: number
  gpu?: number | null
}

function quantity(value: unknown, suffix = '%') {
  return typeof value === 'number' && Number.isFinite(value) ? Math.round(value)+suffix : '—'
}
function bytes(value: number | null | undefined) {
  if (value == null) return '—'
  const units = ['B','KiB','MiB','GiB','TiB']
  let scale = 0
  while (value >= 1024 && scale < units.length-1) { value /= 1024; scale++ }
  return (scale ? value.toFixed(1) : Math.round(value))+' '+units[scale]
}
function speed(value: number | null | undefined) {
  return value == null ? '—' : bytes(value).replace(/\.0(?= )/, '') + '/s'
}
function duration(seconds: number | null | undefined) {
  if (seconds == null) return '—'
  const hours=Math.floor(seconds/3600), minutes=Math.floor(seconds/60)%60
  return (hours>=24 ? Math.floor(hours/24)+'d ' : '') + (hours>0 ? hours%24+'h ' : '') + minutes+'m'
}
function Gauge({ label, value }: { label: string; value: unknown }) {
  if (typeof value !== 'number') return <div className="widget-readout"><strong>—</strong><span>{label}</span></div>
  return <div className="widget-ring single-ring"><svg viewBox="0 0 40 40" aria-hidden="true">
    <circle className="ring-track" cx="20" cy="20" r="17" />
    <circle className="ring-progress" cx="20" cy="20" r="17" pathLength="100" strokeDasharray={Math.min(100,Math.max(0,value))+' 100'} />
  </svg><span><b>{Math.round(value)}</b><small>{label}</small></span></div>
}
function Slider({ title, value, save }: { title:string; value:number; save:(value:number)=>void }) {
  const [draft,setDraft]=useState<number>()
  function commit(level: number) { save(level);setDraft(undefined) }
  return <label className="system-slider">{title} <output>{draft ?? value}%</output>
    <input type="range" min={0} max={100} value={draft ?? value}
      onChange={event=>setDraft(event.currentTarget.valueAsNumber)}
      onPointerUp={event=>commit(event.currentTarget.valueAsNumber)}
      onKeyUp={event=>{
        if (draft !== undefined && ['ArrowLeft','ArrowRight','ArrowUp','ArrowDown','Home','End','PageUp','PageDown'].includes(event.key)) commit(draft)
      }} />
  </label>
}
function Sparkline({ values }: { values: number[] }) {
  const max=Math.max(1,...values), step=48/Math.max(1,values.length-1)
  return <svg viewBox="0 0 48 19" className="network-spark" aria-hidden="true">
    <polyline points={values.map((value,i)=>i*step+','+(18-value/max*17)).join(' ')} />
  </svg>
}

export function SystemWidget({manifest,fields,detail}: {manifest:Manifest; fields:Fields; detail:boolean}) {
  const reading=useProvider<Data>(manifest.providers[0],fields,manifest.refresh)
  const [override,setOverride]=useState<{data:Data;updated:number|null}>()
  const [error,setError]=useState('')
  const [search,setSearch]=useState('')
  const data=(override?.updated===reading.updated ? override?.data : undefined) ?? reading.data ?? {}
  const warning=error || reading.warning
  function action(action:string, options: {argument?:string;level?:number} = {}) {
    setError('')
    void invoke<Data | null>('widget_system_action',{action,...options}).then(result=>{
      if(result) setOverride({data:result,updated:reading.updated})
    }).catch(error=>setError(String(error)))
  }
  function read(value:string, label:string) {
    return <div className="widget-readout"><strong>{value}</strong><span>{label}</span></div>
  }
  function button(label:string, kind:string, options: {argument?:string;level?:number}={}) {
    return <button type="button" onClick={()=>action(kind,options)}>{label}</button>
  }
  function fileList(items: Item[], info = false) {
    return <div className="system-file-list">{items.map(item=><button key={item.path} type="button" title={item.path}
      onClick={()=>action('open-path',{argument:item.path})}><strong>{item.name || item.label || item.path}</strong>
      {info && <span>{item.path} · {bytes(item.available)} free</span>}</button>)}</div>
  }

  let content
  switch(manifest.id) {
    case 'cpu': content=<Gauge label="CPU" value={data.cpu} />; break
    case 'ram':
      content=detail ? read(quantity(data.ram),bytes(data.used)+' / '+bytes(data.total)) : <Gauge label="RAM" value={data.ram} />
      break
    case 'gpu':
      content=<>{read(quantity(data.usage),'GPU · '+(data.source??'No reading'))}
        {detail && <p>VRAM {bytes(data.vram)} / {bytes(data.vramTotal)} · {quantity(data.temperature,'°C')}</p>}</>
      break
    case 'temperature': content=read(quantity(data.cpu,'°C')+' / '+quantity(data.gpu,'°C'),'CPU / GPU'); break
    case 'network-speed':
      content=<div className="network-summary">
        <div className="widget-readout network-rates">
          <strong title={`Download: ${speed(data.down)}`}><i aria-hidden="true">↓</i> {speed(data.down)}</strong>
          <span title={`Upload: ${speed(data.up)}`}><i aria-hidden="true">↑</i> {speed(data.up)}</span>
        </div>
        {data.history && <Sparkline values={data.history} />}
      </div>;break
    case 'ping': content=read(quantity(data.ms,' ms'),String(fields.target));break
    case 'battery-ring': content=<Gauge value={data.percent} label={data.plugged?'AC':'BAT'} />;break
    case 'battery-percent': content=read(quantity(data.percent),data.plugged?'Plugged in':data.percent == null?'No battery':'Battery');break
    case 'battery-time': content=read(duration(data.seconds),data.plugged?'Plugged in':'Battery time left');break
    case 'keyboard-layout':
      content=<>{read(data.locale?.split('-')[0].toUpperCase() ?? '—',data.locale ?? 'Keyboard')}
        {detail && button('Keyboard settings','input-settings')}</>;break
    case 'uptime': content=read(duration(data.uptime),'Windows uptime');break
    case 'top-cpu':
    case 'top-ram': {
      const cpu=manifest.id==='top-cpu', items=cpu?data.cpu:data.ram
      content=Array.isArray(items) && items.length ? <div className="system-rank">
        {items.slice(0,detail?8:2).map((item,i)=><div key={item.name+'-'+i}>
          <span title={item.name}>{item.name}</span><strong>{cpu ? quantity(item.value) : bytes(item.value)}</strong>
        </div>)}
      </div> : read(manifest.name,warning ?? 'Loading…')
      break
    }
    case 'recycle-bin':
      content=<>{read(data.count===undefined?'—':String(data.count),'Recycle bin · '+bytes(data.bytes))}
        {detail && (data.count??0)>0 && button('Empty recycle bin','empty-bin')}</>;break
    case 'brightness':
      content=detail && data.level!==undefined ? <Slider title="Display brightness" value={data.level} save={level=>action('brightness',{level})} />
        : read(quantity(data.level),'Brightness');break
    case 'volume':
    case 'audio-output':
      content=detail ? <>
        {data.volume==null ? read('No output',warning ?? 'Audio devices') : <Slider title={data.output??'Volume'} value={data.volume} save={level=>action('volume',{level})} />}
        {!!data.devices?.length && <ul className="system-device-list">{data.devices.map((device,i)=><li key={device+i}>{device}</li>)}</ul>}
        {button('Choose Windows output','audio-settings')}
      </> : read(data.muted?'Muted':quantity(data.volume),data.output??'Audio output');break
    case 'microphone':
      content=<>{read(data.micMuted==null?'—':data.micMuted?'Muted':'Live','Microphone')}{detail && data.micMuted!=null
        && button(data.micMuted?'Unmute microphone':'Mute microphone','microphone',{level:data.micMuted?0:1})}</>;break
    case 'theme':
      content=<>{read(data.light==null?'—':data.light?'Light':'Dark','Windows theme')}{detail && data.light!=null
        && button(data.light?'Switch to dark mode':'Switch to light mode','theme',{level:data.light?0:1})}</>;break
    case 'quick-toggles':
      content=<>{read((data.wifi==null?'Wi-Fi —':data.wifi?'Wi-Fi on':'Wi-Fi off')+' · '+(data.bluetooth==null?'BT —':data.bluetooth?'BT on':'BT off'),'Quick toggles')}
        {detail && <div className="system-buttons">
          {data.wifi != null ? button(data.wifi?'Turn off Wi-Fi':'Turn on Wi-Fi','wifi') : button('Network settings','network-settings')}
          {data.bluetooth != null && button(data.bluetooth?'Turn off Bluetooth':'Turn on Bluetooth','bluetooth')}
          {button('Airplane mode','airplane')}{button('Mobile hotspot','hotspot')}
        </div>}</>;break
    case 'power-menu':
      content=detail ? <div className="system-buttons">{button('Restart Windows','restart')}{button('Shut down Windows','shutdown')}</div> : read('⏻','Power');break
    case 'show-desktop': content=read('▣','Desktop');break
    case 'disk-usage': {
      const drive=data.items?.find(item=>(item.total??0)>0)
      const used = drive?.total == null ? 0 : Math.max(0, drive.total - (drive.available ?? 0))
      content=<><div className="widget-readout disk-reading">
        <strong>{drive ? bytes(used) : '—'}</strong><span>{drive ? drive.path+' used' : 'No drives'}</span>
        {!detail && !!drive?.total && <meter aria-label="Disk space used" min={0} max={drive.total} value={used} />}
      </div>
        {detail && fileList(data.items??[],true)}</>
      break
    }
    default: {
      const authored:Item[]=String(fields.paths??'').split(/\n+/).map(path=>path.trim()).filter(Boolean)
        .slice(0,24).map(path=>({path,name:path.split(/[/\\]/).filter(Boolean).at(-1)}))
      const items=data.items ?? authored
      const showSearch=manifest.id==='app-search'||manifest.id==='launcher'
      const filtered=items.filter(item=>(item.name??item.label??item.path).toLowerCase().includes(search.toLowerCase())).slice(0,40)
      content=detail ? <>
        {showSearch && <input className="launcher-search" aria-label="Search apps" placeholder="Search apps" value={search} onChange={event=>setSearch(event.target.value)} />}
        {fileList(filtered,manifest.id==='drives')}
        {!filtered.length && <p>{search?'No apps match your search.':'No items to show.'}</p>}
        {data.folder && button('Open folder','open-path',{argument:data.folder})}
        {manifest.id==='drives' && items.some(item=>item.removable) && button('Safely remove hardware','eject-picker')}
      </> : read(items.length && !showSearch ? (items[0].name || items[0].label || manifest.name) : manifest.name,
        items.length ? items.length+' items' : warning ?? 'No items yet')
    }
  }
  return <div className={'system-widget '+(detail?'system-detail':'system-compact')}>{content}
    {warning && (detail ? <p role="status">{warning}</p> : <span className="widget-warning" title={warning} aria-label={warning}>⚠</span>)}
  </div>
}
