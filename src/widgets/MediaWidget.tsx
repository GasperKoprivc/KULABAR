import { useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import type { Fields, Manifest } from './registry'
import { useProvider } from './useProvider'

interface Media {active:boolean;title?:string;artist?:string;source?:string;playing?:boolean;thumbnail?:string;position?:number;length?:number}
interface Props {manifest:Manifest;fields:Fields;detail:boolean;interactive?:boolean}

function Spectrum({manifest,detail}:Props) {
  const reading=useProvider<{bands:number[]}>('spectrum',{},manifest.refresh)
  const bands=reading.data?.bands ?? Array.from({length:16},()=>0)
  return <div className={'audio-spectrum '+(detail?'expanded-spectrum':'')} aria-label="Audio frequency spectrum">
    <svg viewBox="0 0 100 36" aria-hidden="true">
      {bands.map((level,index)=><rect key={index} x={index*6.1+1} y={34-(2+Math.max(0,Math.min(1,level))*30)}
        width="3.7" height={2+Math.max(0,Math.min(1,level))*30} rx="1.6" />)}
    </svg>
    <span>{reading.warning??(bands.some(level=>level>0)?'Audio spectrum':'Quiet')}</span>
  </div>
}

function Transport({manifest,detail,interactive}:Props) {
  const reading=useProvider<Media>('media',{},manifest.refresh)
  const [changed,setChanged]=useState<{updated:number|null;value:Media}>()
  const [error,setError]=useState('')
  const media=(changed?.updated===reading.updated?changed?.value:undefined)??reading.data
  const controlled=detail||interactive
  const onlyControls=manifest.id==='media-controls'&&!detail
  function control(action:string) {
    setError('')
    void invoke<Media>('media_control',{action})
      .then(value=>setChanged({updated:reading.updated,value}))
      .catch(reason=>setError(String(reason)))
  }
  function controls() {
    return <div className="transport-actions">
      <button aria-label="Previous track" title="Previous track" type="button" disabled={!media?.active} onClick={()=>control('previous')}>⏮</button>
      <button aria-label={media?.playing?'Pause':'Play'} title={media?.playing?'Pause':'Play'} type="button" disabled={!media?.active}
        onClick={()=>control('toggle')}>{media?.playing?'Ⅱ':'▶'}</button>
      <button aria-label="Next track" title="Next track" type="button" disabled={!media?.active} onClick={()=>control('next')}>⏭</button>
    </div>
  }
  return <div className={'media-widget '+(detail?'media-detail':'')}>
    {!onlyControls && <div className="media-track">
      {media?.thumbnail ? <img src={media.thumbnail} className="album-art" alt="" draggable={false} /> : <span className="album-placeholder" aria-hidden="true">♫</span>}
      <div className="widget-readout">
        <strong title={media?.title}>{media?.title || 'Now playing'}</strong>
        <span title={media?.artist}>{media?.active ? media.artist || 'Windows media' : media ? 'No playback' : 'Loading…'}</span>
        {(detail||manifest.id==='now-playing-bar') && !!media?.length &&
          <progress aria-label="Playback progress" max={media.length} value={Math.max(0,Math.min(media.position??0,media.length))} />}
      </div>
    </div>}
    {controlled ? controls() : onlyControls && <div className="transport-preview" aria-label={media?.playing?'Playing':'Paused'}>⏮ {media?.playing?'Ⅱ':'▶'} ⏭</div>}
    {(error||reading.warning) && <span className="widget-warning" role="img" title={error||reading.warning||''} aria-label={error||reading.warning||''}>⚠</span>}
    {detail && error && <p role="status">{error}</p>}
  </div>
}

export function MediaWidget(props:Props) {
  return props.manifest.id==='audio-visualizer' ? <Spectrum {...props} /> : <Transport {...props} />
}
