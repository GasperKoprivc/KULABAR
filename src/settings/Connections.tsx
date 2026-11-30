import { useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { registry } from '../widgets/registry'

interface Service {id:string;name:string;aux:string;oauth:boolean;connected:boolean}
function Connection({service,reload}:{service:Service;reload:()=>void}) {
  const widgets=registry.filter(widget=>widget.connection===service.id)
  const [token,setToken]=useState('')
  const [account,setAccount]=useState('')
  const [clientSecret,setClientSecret]=useState('')
  const [widget,setWidget]=useState('')
  const [reference,setReference]=useState('')
  const [busy,setBusy]=useState(false)
  const [message,setMessage]=useState('')
  async function runCommand(command:string,args:Record<string,unknown>={}) {
    setBusy(true);setMessage('')
    try {
      const result=await invoke<string|undefined>(command,{source:service.id,...args})
      setMessage(result|| (command==='remove_connection'?'Connection removed.':'Connection saved.'))
      if(command==='save_connection'||command==='connect_oauth') {setToken('');setClientSecret('')}
      reload()
    } catch(reason) {setMessage(String(reason))}
    finally {setBusy(false)}
  }
  const chosen=widgets.find(item=>item.id===widget)
  return <section className="connection-form">
    <div className="section-heading"><h2>{service.name}</h2><small>{service.connected?'Connected':'Disconnected'}</small></div>
    <form autoComplete="off" onSubmit={event=>{
      event.preventDefault()
      if (service.oauth) void runCommand('connect_oauth',{clientId:account,clientSecret:clientSecret||null})
      else void runCommand('save_connection',{token,auxiliary:account})
    }}>
      {service.aux && <label>{service.aux}<input autoComplete="off" maxLength={240} value={account}
        required={service.oauth||['shopify','twitch','gmail-imap'].includes(service.id)}
        onChange={event=>setAccount(event.target.value)}/></label>}
      {service.oauth ? (
        service.id==='google' && <label>Desktop client secret, if required
          <input type="password" autoComplete="new-password" maxLength={240} value={clientSecret}
            onChange={event=>setClientSecret(event.target.value)}/></label>
      ) : <label>{service.id==='gmail-imap'?'App password':'Read-only API token or key'}
        <input type="password" autoComplete="new-password" maxLength={6000} required value={token}
          onChange={event=>setToken(event.target.value)}/></label>}
      <div className="settings-actions">
        <button type="submit" className="primary" disabled={busy}>{service.oauth?'Sign in with browser':'Save connection'}</button>
        {service.connected && <button type="button" disabled={busy} onClick={()=>void runCommand('remove_connection')}>Remove</button>}
      </div>
    </form>
    {service.connected && <div className="connection-test">
      <label>Test with <select value={widget} onChange={event=>{setWidget(event.target.value);setReference('')}}>
        <option value="">Account</option>{widgets.map(item=><option key={item.id} value={item.id}>{item.name}</option>)}
      </select></label>
      {chosen?.fields.reference && <label>{chosen.fields.reference.label}
        <input autoComplete="off" value={reference} onChange={event=>setReference(event.target.value)} /></label>}
      <button type="button" disabled={busy} onClick={()=>void runCommand('test_connection',{widget:widget||null,reference:reference||null})}>Test connection</button>
    </div>}
    {busy ? <p role="status">{service.oauth?'Use the browser to complete sign-in.':'Working…'}</p> : message && <p role="status">{message}</p>}
  </section>
}

export function Connections() {
  const [services,setServices]=useState<Service[]>([])
  const [error,setError]=useState('')
  const [selected,setSelected]=useState('')
  function reload() {void invoke<Service[]>('list_connections').then(setServices).catch(reason=>setError(String(reason)))}
  useEffect(()=>{reload()},[])
  const service=services.find(item=>item.id===selected) ?? services[0]
  return <div className="connections-page">
    {error && <p className="settings-error" role="alert">{error}</p>}
    <label>Provider
      <select value={service?.id??''} onChange={event=>setSelected(event.target.value)}>
        {services.map(service=><option key={service.id} value={service.id}>{service.name}{service.connected?' · Connected':''}</option>)}
      </select>
    </label>
    {service && <Connection key={service.id} service={service} reload={reload}/>}
  </div>
}
