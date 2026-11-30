import { useProvider } from './useProvider'
import { AiWidget } from './AiWidget'
import { CatalogWidget } from './CatalogWidget'
import { IntegrationWidget } from './IntegrationWidget'
import { ProductivityWidget } from './ProductivityWidget'
import { MediaWidget } from './MediaWidget'
import { SystemWidget } from './SystemWidget'
import { ClockWidget } from './ClockWidget'
import { WeatherWidget } from './WeatherWidget'
import type { Fields, Manifest } from './registry'

export interface SystemReading { cpu: number; ram: number; used: number; total: number; uptime: number }

function Warning({ message }: { message: string | null }) {
  return message && <span className="widget-warning" title={message} role="img" aria-label={message}>⚠</span>
}

function EmptyReading({ title, warning, pending }: { title: string; warning: string | null; pending: boolean }) {
  return <div className="widget-readout">
    <strong>{title}</strong><span>{pending ? 'Loading…' : warning || 'No data yet'}</span>
    <Warning message={warning} />
  </div>
}

function Ring({ label, value }: { label: string; value: number }) {
  return <div className="widget-ring" title={`${label} ${Math.round(value)}%`}>
    <svg viewBox="0 0 40 40" aria-hidden="true">
      <circle className="ring-track" cx="20" cy="20" r="17" />
      <circle className="ring-progress" cx="20" cy="20" r="17" pathLength="100"
        strokeDasharray={`${Math.min(100, Math.max(0, value))} 100`} />
    </svg>
    <span><b>{Math.round(value)}</b><small>{label}</small></span>
  </div>
}

function Stats({ manifest, fields, detail }: { manifest: Manifest; fields: Fields; detail: boolean }) {
  const { data, warning } = useProvider<SystemReading>('system', fields, manifest.refresh)
  if (!data) return <EmptyReading title="System" warning={warning} pending={!warning} />
  return <div className={detail ? 'stats-detail' : 'ring-pair'}>
    <Ring label="CPU" value={data.cpu} /><Ring label="RAM" value={data.ram} />
    {detail && <p>{(data.used / 1073741824).toFixed(1)} of {(data.total / 1073741824).toFixed(1)} GiB of memory in use</p>}
    <Warning message={warning} />
  </div>
}

export function WidgetContent({ manifest, fields, detail = false, widgetKey, interactive = false }: {
  manifest: Manifest; fields: Fields; detail?: boolean; widgetKey?: number; interactive?: boolean
}) {
  switch (manifest.view) {
    case 'clock': return <ClockWidget manifest={manifest} fields={fields} detail={detail} />
    case 'ai': return <AiWidget manifest={manifest} fields={fields} detail={detail} widgetKey={widgetKey} />
    case 'catalog': return <CatalogWidget manifest={manifest} fields={fields} detail={detail} />
    case 'integration': return <IntegrationWidget manifest={manifest} fields={fields} detail={detail} />
    case 'productivity': return <ProductivityWidget manifest={manifest} fields={fields} detail={detail} widgetKey={widgetKey} />
    case 'media': return <MediaWidget manifest={manifest} fields={fields} detail={detail} interactive={interactive} />
    case 'system': return <SystemWidget manifest={manifest} fields={fields} detail={detail} />
    case 'rings': return <Stats manifest={manifest} fields={fields} detail={detail} />
    case 'weather': return <WeatherWidget manifest={manifest} fields={fields} detail={detail} />
    default: return <div className="widget-readout"><span>{manifest.summary}</span></div>
  }
}
