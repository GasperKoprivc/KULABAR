import { useProvider } from './useProvider'
import type { Fields,Manifest } from './registry'

interface Usage {
  session?:number|null; weekly?:number|null; sessionMinutes?:number|null;
  sessionReset?:number|null; weeklyReset?:number|null; source?:string;note?:string
}
function UsageMeter({title,value,reset,detail}: {title:string;value?:number|null;reset?:number|null;detail:boolean}) {
  return <div className="usage-row">
    <span>{title}</span><meter aria-label={title} min={0} max={100} value={value??0} />
    <strong>{value==null?'—':Math.round(value)+'%'}</strong>
    {detail && reset && <small>Resets {new Date(reset * 1000).toLocaleString()}</small>}
  </div>
}

export function AiWidget({manifest,fields,detail,widgetKey}: {
  manifest:Manifest;fields:Fields;detail:boolean;widgetKey?:number
}) {
  const {data,warning}=useProvider<Usage>('usage',{
    kind:manifest.id,
    ...(widgetKey===undefined?{}:{widgetKey}),
    ...fields,
  },manifest.refresh)
  const mode=data?.source ?? (warning ? 'Manual fallback' : 'Loading…')
  return <div className={'ai-usage '+(detail?'ai-usage-detail':'')}>
    <UsageMeter title={detail&&data?.sessionMinutes ? 'Session ('+data.sessionMinutes+' min)' : 'Session'}
      value={data?.session ?? (warning ? Number(fields.session) : null)} reset={data?.sessionReset} detail={detail} />
    <UsageMeter title="Weekly" value={data?.weekly ?? (warning ? Number(fields.weekly) : null)} reset={data?.weeklyReset} detail={detail}/>
    {!detail && <span className="usage-source">{mode}</span>}
    {warning && <span className="widget-warning" title={warning} aria-label={warning}>⚠</span>}
    {detail && <p>{mode}{warning ? ' · '+warning : data?.note ? ' · '+data.note : ''}</p>}
  </div>
}
