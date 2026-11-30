import catalog from './catalog.json'

export type Value = string | number | boolean
export type Fields = Record<string, Value>
export interface Field {
  label: string
  kind: 'text' | 'textarea' | 'number' | 'select' | 'boolean'
  initial: Value
  options?: string[]
  min?: number
  max?: number
}
export interface Manifest {
  id: string
  name: string
  category: string
  sizes: number[]
  tier: 'T1' | 'T2' | 'T3'
  fields: Record<string, Field>
  providers: string[]
  refresh: number
  view: string
  flyout: boolean
  summary: string
  connection?: string
}
export interface Widget {
  key: number
  id: string
  fields: Fields
  size: number
}
export const registry: readonly Manifest[] = catalog as Manifest[]
const byId = new Map(registry.map(manifest => [manifest.id, manifest]))
export const widgetManifest = (id: string) => byId.get(id)
export const defaults = ({ fields }: Manifest): Fields =>
  Object.fromEntries(Object.entries(fields).map(([key, field]) => [key, field.initial]))
