import { useEffect, useRef, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { paint, presets } from './appearance'
import type { Appearance, AppearancePatch, GlassStyle } from './appearance'

export interface AppearanceProps {
  appearance: Appearance
  update: (patch: AppearancePatch) => void
  systemLight: boolean
}

function Preview({ appearance, systemLight }: Omit<AppearanceProps, 'update'>) {
  const ref = useRef<HTMLDivElement>(null)
  useEffect(() => { if (ref.current) paint(ref.current, appearance, systemLight) }, [appearance, systemLight])
  return <div ref={ref} className="material-preview" aria-label="Live appearance preview">
    <div className="preview-dock">
      <div className="preview-dock-face">
        <div className="preview-chip preview-clock"><strong>16:42</strong><small>MON 30</small></div>
        <div className="preview-icon preview-explorer" aria-hidden="true">▰</div>
        <div className="preview-icon preview-browser" aria-hidden="true">◉</div>
        <div className="preview-icon preview-terminal" aria-hidden="true">›_</div>
        <div className="preview-chip preview-metric"><small>Memory</small><strong>42%</strong></div>
        <div className="preview-chevron" aria-hidden="true">⌃</div>
      </div>
    </div>
  </div>
}

function Range({ label, value, min, max, unit, onChange }: {
  label: string; value: number; min: number; max: number; unit: string; onChange: (value: number) => void
}) {
  return <label className="control-range">
    <span>{label}</span><output>{value}{unit}</output>
    <input type="range" aria-label={label} min={min} max={max} value={value}
      onChange={event => onChange(event.target.valueAsNumber)} />
  </label>
}

function Pick<T extends string>({ label, value, options, onChange }: {
  label: string; value: T; options: [T, string][]; onChange: (value: T) => void
}) {
  return <fieldset className="control-pick">
    <legend>{label}</legend>
    <div>{options.map(([id, name]) => <button key={id} type="button" aria-pressed={id === value}
      onClick={() => onChange(id)}>{name}</button>)}</div>
  </fieldset>
}

function ColorControl({ label, value, onChange }: {
  label: string; value: string; onChange: (value: string) => void
}) {
  return <label className="control-color">{label}
    <span><input type="color" aria-label={label} value={value} onChange={event => onChange(event.target.value)} />
      <code>{value.toUpperCase()}</code></span>
  </label>
}

const glassRanges: { key: Exclude<keyof GlassStyle, 'tint'>; label: string; min: number; max: number; unit: string }[] = [
  { key: 'refraction', label: 'Refraction strength', min: 0, max: 100, unit: '%' },
  { key: 'bevel', label: 'Bevel width', min: 1, max: 28, unit: ' px' },
  { key: 'blur', label: 'Blur radius', min: 0, max: 48, unit: ' px' },
  { key: 'dispersion', label: 'Chromatic dispersion', min: 0, max: 100, unit: '%' },
  { key: 'saturation', label: 'Saturation', min: 50, max: 200, unit: '%' },
  { key: 'specular', label: 'Specular intensity', min: 0, max: 100, unit: '%' },
  { key: 'grain', label: 'Grain', min: 0, max: 4, unit: '%' },
  { key: 'radius', label: 'Corner radius', min: 4, max: 36, unit: ' px' },
]

function Performance() {
  const [rate, setRate] = useState<number>()
  const [cpu, setCpu] = useState<number>()
  useEffect(() => {
    let active = true
    let animation = 0
    let sampling = false
    async function sample() {
      if (document.hidden || sampling) return
      sampling = true
      const startCpu = await invoke<number>('process_millis').catch(() => undefined)
      if (!active) return
      const start = performance.now()
      let frames = 0
      function draw(now: number) {
        frames++
        if (now - start < 1000) {
          animation = requestAnimationFrame(draw)
          return
        }
        sampling = false
        setRate(Math.round(frames * 1000 / (now - start)))
        void invoke<number>('process_millis').then(end => {
          if (active && startCpu !== undefined) setCpu((end - startCpu) * 100 / (performance.now() - start))
        }).catch(() => {})
      }
      animation = requestAnimationFrame(draw)
    }
    void sample()
    const interval = window.setInterval(() => { if (!document.hidden) void sample() }, 5000)
    return () => { active = false; clearInterval(interval); cancelAnimationFrame(animation) }
  }, [])
  return <dl className="material-performance">
    <div><dt>Preview refresh</dt><dd>{rate === undefined ? '—' : `${rate} FPS`}</dd></div>
    <div><dt>Desktop capture</dt><dd>Inactive</dd></div>
    <div><dt>Native CPU</dt><dd>{cpu === undefined ? '—' : `${cpu.toFixed(1)}%`}</dd></div>
  </dl>
}

export function AppearancePage({ appearance: value, update, systemLight }: AppearanceProps) {
  return <>
    <Preview appearance={value} systemLight={systemLight} />
    <section className="control-grid" aria-label="Dock placement">
      <Pick label="Position" value={value.edge} options={ [['top', 'Top'], ['bottom', 'Bottom']] } onChange={edge => update({ edge })} />
      <Pick label="Alignment" value={value.alignment} options={ [['left', 'Left'], ['center', 'Center'], ['right', 'Right']] }
        onChange={alignment => update({ alignment })} />
      <Range label="Edge margin" min={0} max={48} unit=" px" value={value.margin} onChange={margin => update({ margin })} />
      <Range label="Bar height" min={40} max={88} unit=" px" value={value.height} onChange={height => update({ height })} />
      <Range label="Icon size" min={16} max={52} unit=" px" value={value.iconSize} onChange={iconSize => update({ iconSize })} />
      <Range label="Corner radius" min={4} max={36} unit=" px" value={value.glass.radius} onChange={radius => update({ glass: { radius } })} />
      <Range label="Opacity" min={0} max={100} unit="%" value={value.opacity} onChange={opacity => update({ opacity })} />
      <ColorControl label="Accent color" value={value.accent} onChange={accent => update({ accent })} />
      <Pick label="Theme" value={value.theme} options={ [['auto', 'System'], ['light', 'Light'], ['dark', 'Dark']] }
        onChange={theme => update({ theme })} />
    </section>
  </>
}

export function GlassPage({ appearance: value, update, systemLight }: AppearanceProps) {
  return <>
    <Preview appearance={value} systemLight={systemLight} />
    <div className="glass-presets" aria-label="Glass presets">
      {presets.map(preset => <button type="button" key={preset.label} onClick={() => update(preset.patch)}>{preset.label}</button>)}
    </div>
    <section className="control-grid" aria-label="Glass parameters">
      {glassRanges.map(({ key, ...range }) => <Range {...range} key={key} value={value.glass[key]}
        onChange={setting => update({ glass: { [key]: setting } })} />)}
      <ColorControl label="Glass tint" value={value.glass.tint} onChange={tint => update({ glass: { tint } })} />
    </section>
    <section className="quality-panel" aria-label="Glass rendering">
      <Pick label="Preferred quality" value={value.quality}
        options={ [['auto', 'Auto'], ['high', 'High'], ['balanced', 'Balanced'], ['lite', 'Lite']] }
        onChange={quality => update({ quality })} />
      <p>Active on the desktop: Lite acrylic. High and Balanced show their effects in the preview. Desktop capture requires the phase 2b renderer.</p>
      <Performance />
    </section>
  </>
}
