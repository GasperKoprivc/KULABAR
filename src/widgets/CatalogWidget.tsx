import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { Fields, Manifest } from './registry'

const assistants: [string,string][] = [
  ['ChatGPT','https://chatgpt.com/'],['Claude','https://claude.ai/'],
  ['Codex','https://chatgpt.com/codex'],['Gemini','https://gemini.google.com/'],
]
function readout(value: string, label: string) {
  return <div className="widget-readout"><strong>{value}</strong><span>{label}</span></div>
}
function links(raw:string) {
  return raw.split(/\n/).map(line=>{
    const [name,...segments]=line.split('|').map(text=>text.trim())
    const url=segments.join('|')
    try {
      const address=new URL(url)
      return name && ['http:','https:'].includes(address.protocol) && !address.username && !address.password
        ? {name,url:address.toString()} : null
    } catch {return null}
  }).filter(item=>item!==null)
}

export function CatalogWidget({manifest,fields,detail}: {manifest:Manifest;fields:Fields;detail:boolean}) {
  const [error,setError]=useState('')
  function open(url:string) {
    void invoke('open_widget_link',{url}).then(()=>setError('')).catch(reason=>setError(String(reason)))
  }
  let content
  if(manifest.id==='ai-launcher') {
    const choices=[...assistants].sort(([a],[b])=>Number(b===fields.preferred)-Number(a===fields.preferred))
    content=detail ? <div className="integration-feed">{choices.map(([name,url])=>
      <button type="button" key={name} onClick={()=>open(url)}>{name}</button>)}</div>
      : readout(String(fields.preferred),'AI launcher')
  } else if(manifest.id==='bookmarks') {
    const items=links(String(fields.links))
    content=detail ? <div className="integration-feed">
      {items.map(({name,url},index)=><button type="button" key={index} onClick={()=>open(url)}>{name}</button>)}
      {!items.length && <p>Add a title and a public URL in the widget settings.</p>}
    </div> : readout(items.length?String(items.length):'Bookmarks',items.length?'Saved links':'No links yet')
  } else if(manifest.id==='portfolio') {
    const records=String(fields.positions).split(/\n/).map(line=>{
      const [name,raw]=line.split('|').map(value=>value.trim())
      return {name,value:raw?Number(raw):NaN}
    }).filter(item=>item.name&&Number.isFinite(item.value))
    const total=records.reduce((sum,row)=>sum+row.value,0)
    const currency=String(fields.currency).toUpperCase()
    let display=(value:number)=>value.toFixed(2)
    try {
      const number=new Intl.NumberFormat(undefined,{style:'currency',currency})
      display=value=>number.format(value)
    } catch { /* Invalid currency entries remain readable as numbers. */ }
    content=<>{readout(display(total),records.length?'Manual portfolio':'No positions yet')}
      {detail && records.map((record,index)=><div className="integration-item" key={index}>
        <span>{record.name}</span><strong>{display(record.value)}</strong>
      </div>)}
    </>
  } else {
    const solved=Number(fields.solved),goal=Number(fields.goal)
    content=<>{readout(solved+' / '+goal,'Solved · manual')}
      {detail && <meter aria-label="Solved problems" min={0} max={goal} value={Math.min(solved,goal)} />}
      {detail && fields.profile && <button type="button" onClick={()=>open('https://leetcode.com/u/'+encodeURIComponent(String(fields.profile)))}>
        Open profile
      </button>}
    </>
  }
  return <div className={detail?'integration-detail':'catalog-local'}>{content}{error&&<p role="status">{error}</p>}</div>
}
