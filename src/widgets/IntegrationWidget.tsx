import { invoke } from '@tauri-apps/api/core'
import { useState } from 'react'
import { useProvider } from './useProvider'
import type { Fields,Manifest } from './registry'

interface Item { title:string; subtitle?:string; url?:string }
interface Card {
  value?:string|number|null; label?:string; currency?:string; delta?:number|null; points?:number[];
  grid?:number[]; items?:Item[]; link?:string; note?:string; metrics?:{name:string;value:number|string}[]
}

function Sparkline({values}: {values:number[]}) {
  const min=Math.min(...values), span=Math.max(...values)-min || 1
  const points = values.map((value, i) => `${i * 60 / (values.length - 1)},${19 - (value - min) / span * 16}`).join(' ')
  return <svg className="integration-spark" viewBox="0 0 60 22" aria-hidden="true" preserveAspectRatio="none">
    <polygon points={`0,22 ${points} 60,22`} />
    <polyline points={points} />
  </svg>
}

function formatValue(value: number, currency: string | undefined, compact: boolean) {
  const options: Intl.NumberFormatOptions = compact
    ? { notation: 'compact', maximumSignificantDigits: 4 }
    : { maximumFractionDigits: Number.isInteger(value) ? 0 : Math.abs(value) > 1 ? 3 : 6 }
  try {
    return new Intl.NumberFormat(undefined, {
      ...options, ...(currency ? { style: 'currency', currency } : {}),
    }).format(value)
  } catch {
    return new Intl.NumberFormat(undefined, options).format(value)
  }
}

export function IntegrationWidget({manifest,fields,detail}: {manifest:Manifest;fields:Fields;detail:boolean}) {
  const {data,warning}=useProvider<Card>('integration',{...fields,kind:manifest.id},manifest.refresh)
  const [error,setError]=useState('')
  const needsConnection=manifest.connection && warning?.startsWith('Connect this provider')
  const mark=error||warning||data?.note
  const first=data?.items?.[0]
  const value = data?.value
  const display = typeof value === 'number' ? formatValue(value, data?.currency, false)
    : value ?? (needsConnection ? 'Connect' : data ? '—' : warning ? 'Unavailable' : 'Loading…')
  const compact = typeof value === 'number' && Math.abs(value) >= 1000 && !detail
    ? formatValue(value, data?.currency, true) : null
  const hasChart = (data?.points?.length ?? 0) > 1
  const label = data?.label || manifest.name
  const isBitcoin = manifest.id.startsWith('crypto') && String(fields.reference).toLowerCase() === 'bitcoin'
  const badge = isBitcoin ? '₿' : manifest.connection ? manifest.name.charAt(0).toUpperCase() : null
  const showItems=detail && !!data?.items?.length
  const open=(url:string)=>void invoke('open_widget_link',{url}).then(()=>setError('')).catch(reason=>setError(String(reason)))
  return <div className={'integration-widget '+(detail?'integration-detail':'integration-compact')} data-chart={hasChart}>
    <div className="integration-reading">
      {!detail && badge && <span className="metric-badge" data-category={manifest.category} data-coin={isBitcoin} aria-hidden="true">{badge}</span>}
      <div className="widget-readout">
        <strong title={display} data-has-compact={Boolean(compact)}>
          <span className="metric-full">{display}</span>
          {compact && <span className="metric-short">{compact}</span>}
        </strong>
        <div className="metric-caption">
          <span title={label}>{label}</span>
          {data?.delta != null && <span className="metric-change" data-down={data.delta < 0} title="Change versus the previous period">
            {data.delta > 0 ? '+' : ''}{Math.round(data.delta * 10) / 10}%
          </span>}
        </div>
      </div>
      {hasChart && data?.points && <Sparkline values={data.points} />}
      {mark && <span className="widget-warning" role="img" aria-label={mark} title={mark}>⚠</span>}
    </div>
    {!!data?.grid?.length && <div className="contribution-grid" aria-label="Daily contributions">
      {data.grid.map((count,index)=><i key={index} data-level={Math.min(4,count)} title={count+' contributions'}/>)}
    </div>}
    {detail ? <>
      {data?.metrics?.map(metric=><div className="integration-item" key={metric.name}><span>{metric.name}</span><b>{metric.value}</b></div>)}
      {showItems && <div className="integration-feed">
        {data.items?.map((item,index)=>item.url?<button type="button" key={index} onClick={()=>open(item.url!)}>
          <strong>{item.title||'Open'}</strong>{item.subtitle&&<span>{item.subtitle}</span>}
        </button>:<div key={index}><strong>{item.title}</strong><span>{item.subtitle}</span></div>)}
      </div>}
      {data && !data.items?.length && !data.points?.length && data.value==null && <p>No readings yet.</p>}
      {data?.link && <button type="button" onClick={()=>open(data.link!)}>Open in browser</button>}
      {mark && <p role="status">{mark}</p>}
      {manifest.connection && <button type="button" onClick={()=>void invoke('open_connections').catch(reason=>setError(String(reason)))}>
        {needsConnection?'Connect':'Manage connection'}
      </button>}
    </>:first && <span className="integration-headline">{first.title}</span>}
  </div>
}
