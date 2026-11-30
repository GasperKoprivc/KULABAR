import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { calculate, convert } from './calculator'
import { useClock, useProvider } from './useProvider'
import type { Fields, Manifest } from './registry'

interface Props { manifest:Manifest; fields:Fields; detail:boolean; widgetKey?:number }

function displayNumber(value:number) { return new Intl.NumberFormat(undefined,{maximumFractionDigits:4}).format(value) }
function timerText(ms:number) {
  const seconds=Math.max(0,Math.ceil(ms/1000))
  const h=Math.floor(seconds/3600), m=Math.floor(seconds/60)%60, s=seconds%60
  return (h ? h+':' : '')+String(m).padStart(2,'0')+':'+String(s).padStart(2,'0')
}
function until(ms:number) {
  const minutes=Math.max(0,Math.ceil(ms/60_000))
  return minutes>=24*60 ? Math.floor(minutes/1440)+'d '+Math.floor(minutes%1440/60)+'h'
    : minutes>=60 ? Math.floor(minutes/60)+'h '+minutes%60+'m' : minutes+'m'
}
function Readout({value,label,warning}:{value:string;label:string;warning?:string|null}) {
  return <div className="widget-readout"><strong>{value}</strong><span>{label}</span>
    {warning && <span className="widget-warning" role="img" aria-label={warning} title={warning}>⚠</span>}
  </div>
}

interface TimerState {
  end:number|null; started:number|null; remaining:number|null; elapsed:number; completed:number;
  phase:'focus'|'break'|'done'; laps:number[]
}
const idle:TimerState={end:null,started:null,remaining:null,elapsed:0,completed:0,phase:'focus',laps:[]}

function Timed({manifest,fields,detail,widgetKey}:Props) {
  const now=useClock().getTime()
  const [timer,setTimer]=useState(idle)
  const [error,setError]=useState('')
  useEffect(()=>{
    if (widgetKey===undefined) return
    let live=true
    const receive=listen<{key:number;state:TimerState}>('timer-changed',event=>{
      if(live && event.payload.key===widgetKey) setTimer(event.payload.state)
    })
    void receive.then(()=>invoke<{data:TimerState}>('widget_provider',{provider:'timer-state',fields:{key:widgetKey}}))
      .then(response=>{if(live)setTimer(response.data)}).catch(reason=>{if(live)setError(String(reason))})
    return()=>{live=false;void receive.then(unlisten=>unlisten()).catch(()=>{})}
  },[widgetKey])

  const stopwatch=manifest.id==='stopwatch', focus=manifest.id==='pomodoro'
  const duration=focus ? Number(timer.phase==='break'?fields.breakMinutes:fields.focusMinutes)*60_000 : Number(fields.seconds??60)*1000
  const running=timer.end!==null||timer.started!==null
  const number=stopwatch ? timer.elapsed+(timer.started==null?0:Math.max(0,now-timer.started))
    : timer.end==null ? timer.remaining??duration : timer.end-now
  const cycle=Math.min(timer.completed+1,Number(fields.cycles??4))
  const label=focus ? (timer.phase==='done'?'All cycles complete':(timer.phase==='break'?'Break':'Focus')+' '+cycle+'/'+fields.cycles)
    : timer.phase==='done'?'Done':running?manifest.name:timer.remaining!=null?'Paused':manifest.name

  function run(action:string) {
    setError('')
    void invoke<TimerState>('timer_action',{action,key:widgetKey}).then(setTimer).catch(reason=>setError(String(reason)))
  }
  return <>
    <Readout value={timerText(number)} label={label} warning={error} />
    {detail && widgetKey!==undefined && <div className="system-buttons timer-actions">
      <button type="button" onClick={()=>run('toggle')}>{running?'Pause':timer.remaining && timer.phase!=='done'?'Resume':'Start'}</button>
      {stopwatch && <button type="button" onClick={()=>run('lap')} disabled={!running}>Lap</button>}
      <button type="button" onClick={()=>run('reset')}>Reset</button>
    </div>}
    {detail && timer.laps.length>0 && <ol className="timer-laps">{timer.laps.map((lap,index)=><li key={index}>{timerText(lap)}</li>)}</ol>}
    {detail && error && <p role="status">{error}</p>}
  </>
}

interface Appointment { title:string; start:string; end:string; allDay:boolean; location?:string }
function Agenda({manifest,fields,detail}:Props) {
  const now=useClock()
  const reading=useProvider<{items:Appointment[];configured:boolean}>(manifest.providers[0],manifest.connection ? {...fields,kind:manifest.id} : fields,manifest.refresh)
  const events=reading.data?.items ?? []
  const upcoming=events.find(event=>new Date(event.start).getTime()>=now.getTime())
  const today=events.filter(event=>new Date(event.start).toDateString()===now.toDateString()
    || (event.allDay && new Date(event.start)<=now && new Date(event.end)>now))
  const list=manifest.id==='today-agenda'?today:manifest.id==='next-event'?(upcoming?[upcoming]:[]):events
  const dayStyle=new Intl.DateTimeFormat(undefined,{weekday:'short'})
  const timeStyle=new Intl.DateTimeFormat(undefined,{hour:'numeric',minute:'2-digit'})
  const seven=Array.from({length:7},(_,i)=>new Date(now.getFullYear(),now.getMonth(),now.getDate()+i))
  const needsFile=!fields.path && manifest.providers[0]==='calendar'
  if (!detail && manifest.id==='calendar-seven') return <div className="calendar-strip">
    {seven.map((day,i)=><div data-today={i===0} key={day.toISOString()}><small>{dayStyle.format(day)}</small><strong>{day.getDate()}</strong>
      <span data-has-event={events.some(event=>new Date(event.start).toDateString()===day.toDateString())} /></div>)}
  </div>
  const message=needsFile?'Add a local .ics file':reading.warning??(reading.data?'No events scheduled':'Loading…')
  return <>
    {!detail && (manifest.id==='next-event' && upcoming
      ? <Readout value={upcoming.title} label={'In '+until(new Date(upcoming.start).getTime()-now.getTime())} warning={reading.warning} />
      : <Readout value={today.length?today.length+' today':manifest.name} label={today.length?today[0].title:message} warning={reading.warning} />)}
    {detail && <div className="calendar-agenda">
      {!list.length && <p>{message}</p>}
      {manifest.connection && <button type="button" onClick={()=>void invoke('open_connections')}>Manage connection</button>}
      {list.slice(0,28).map((event,index)=><div key={event.start+event.title+index}>
        <strong>{event.title}</strong><span>{dayStyle.format(new Date(event.start))+' · '+(event.allDay?'All day':timeStyle.format(new Date(event.start)))}
          {event.location?' · '+event.location:''}</span>
      </div>)}
      {reading.warning && list.length>0 && <p title={reading.warning}>⚠ {reading.warning}</p>}
    </div>}
  </>
}

function Activity({manifest,fields,detail}:Props) {
  const {data,warning}=useProvider<{total:number;apps:{name:string;milliseconds:number}[];enabled:boolean}>('screen-time',fields,manifest.refresh)
  return <>
    <Readout value={data?.total?until(data.total):'0m'} label={data?.enabled?'Screen time today':'Add to track screen time'} warning={warning}/>
    {detail && data?.apps.map(app=><div className="screen-row" key={app.name}>
      <span>{app.name}</span><meter min={0} max={Math.max(1,data.total)} value={app.milliseconds} /><small>{until(app.milliseconds)}</small>
    </div>)}
  </>
}

function Clipboard({manifest,fields,detail,widgetKey}:Props) {
  const enabled=fields.enabled===true && widgetKey!==undefined
  const {data}=useProvider<{items:{text:string}[];enabled:boolean}>(enabled?'clipboard':undefined,{},manifest.refresh)
  const [error,setError]=useState('')
  const items=(data?.items??[]).slice(0,Number(fields.limit??12))
  function copy(index:number|null) {
    void invoke('clipboard_item',{index}).then(()=>setError('')).catch(reason=>setError(String(reason)))
  }
  return <>
    <Readout value={enabled?String(items.length):'Off'} label={enabled?'Copied text':'Enable in widget settings'} warning={error} />
    {detail && enabled && <div className="system-file-list">
      {items.map((item,index)=><button type="button" key={item.text} onClick={()=>copy(index)} title="Copy to clipboard"><strong>{item.text.slice(0,160)}</strong></button>)}
      {!!items.length && <button type="button" onClick={()=>copy(null)}>Clear history</button>}
    </div>}
  </>
}

function isoDay(date:Date) {
  return [date.getFullYear(),date.getMonth()+1,date.getDate()].map(value=>String(value).padStart(2,'0')).join('-')
}
function LocalWidget({manifest,fields,detail,widgetKey}:Props) {
  const now=useClock()
  const [draft,setDraft]=useState<string|null>(null)
  const [expression,setExpression]=useState('')
  const [error,setError]=useState('')
  const values=fields
  function save(patch:Fields) {
    if(widgetKey===undefined)return
    const merged={...values,...patch}
    setError('')
    void invoke('change_widgets',{change:{type:'configure',key:widgetKey,fields:merged}})
      .then(()=>setDraft(null)).catch(reason=>setError(String(reason)))
  }
  let content
  switch(manifest.id) {
    case 'quick-notes':
      content=detail ? <form className="widget-local-form" onSubmit={event=>{event.preventDefault();save({text:draft??String(values.text)})}}>
        <textarea aria-label="Note" rows={4} value={draft??String(values.text)} maxLength={32768} onChange={event=>setDraft(event.target.value)} />
        <button type="submit">Save note</button>
      </form> : <Readout value={String(values.text).trim().split(/\n/)[0] || 'Quick notes'} label={values.text?'Saved note':'No note yet'} />
      break
    case 'todo': {
      const tasks=String(values.tasks).split(/\n/).map(text=>text.trim()).filter(Boolean)
      const open=tasks.filter(text=>!text.startsWith('[x]'))
      content=detail ? <div className="task-checklist">
        {tasks.map((task,index)=><label key={index}><input type="checkbox" checked={task.startsWith('[x]')}
          onChange={()=>save({tasks:tasks.map((text,i)=>i===index?(text.startsWith('[x]')?text.slice(3).trim():('[x] '+text)):text).join('\n')})} />
          <span>{task.replace(/^\[x\]\s*/, '')}</span></label>)}
        <form className="widget-local-form" onSubmit={event=>{event.preventDefault();if(draft?.trim())save({tasks:[...tasks,draft.trim()].join('\n')})}}>
          <input aria-label="New task" placeholder="New task" value={draft??''} onChange={event=>setDraft(event.target.value)} />
          <button type="submit">Add task</button>
        </form>
      </div> : <Readout value={open.length+' to do'} label={open[0]??'No open tasks'} />
      break
    }
    case 'habit-streak': {
      const dates=new Set(String(values.days).split(/\n/).map(text=>text.trim()).filter(Boolean))
      const today=isoDay(now)
      const at=(n:number)=>isoDay(new Date(now.getFullYear(),now.getMonth(),now.getDate()-n))
      let length=0
      const start=dates.has(today)?0:1
      while(length<3660 && dates.has(at(start+length))) length++
      content=<><Readout value={length+' day'+(length!==1?'s':'')} label={String(values.name)}/>
        {detail && <button type="button" onClick={()=>{
          const next=dates.has(today) ? [...dates].filter(day=>day!==today) : [...dates,today]
          save({days:next.sort().join('\n')})
        }}>{dates.has(today)?'Undo today':'Mark today'}</button>}</>
      break
    }
    case 'countdown': {
      const raw=String(values.target)
      const target=new Date(/^\d{4}-\d{2}-\d{2}$/.test(raw)?raw+'T00:00:00':raw)
      const diff=target.getTime()-now.getTime()
      content=<Readout value={!Number.isFinite(diff)?'Set a date':diff<=0?'Reached':until(diff)} label={String(values.name)}/>
      break
    }
    case 'calculator': {
      const result=calculate(expression)
      content=detail ? <div className="widget-local-form">
        <input aria-label="Expression" placeholder="(2 + 3) × 4" value={expression} maxLength={160}
          onChange={event=>setExpression(event.target.value.replaceAll('×','*').replaceAll('÷','/'))}/>
        <output>{result===null?(expression?'Invalid expression':'—'):displayNumber(result)}</output>
      </div> : <Readout value="±" label="Calculator"/>
      break
    }
    case 'unit-converter': {
      const result=convert(Number(draft??values.amount),String(values.from),String(values.to))
      content=<>
        {detail && <label className="widget-local-form">Amount ({String(values.from)})
          <input aria-label="Amount" type="number" step="any" value={draft??String(values.amount)} onChange={event=>setDraft(event.target.value)} />
        </label>}
        <Readout value={result===null?'Incompatible units':displayNumber(result)+' '+values.to} label={(draft??values.amount)+' '+values.from}/>
      </>
      break
    }
  }
  return <div className={detail?'local-detail':undefined}>{content}{error && <p role="status">{error}</p>}</div>
}

export function ProductivityWidget(props:Props) {
  const id=props.manifest.id
  if (['timer','stopwatch','pomodoro'].includes(id)) return <Timed {...props} />
  if (['calendar-seven','next-event','today-agenda','google-calendar','outlook-calendar'].includes(id)) return <Agenda {...props} />
  if (id==='screen-time') return <Activity {...props} />
  if (id==='clipboard-history') return <Clipboard {...props} />
  return <LocalWidget {...props} />
}
