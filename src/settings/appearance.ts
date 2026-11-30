export interface GlassStyle {
  refraction: number; bevel: number; blur: number; dispersion: number; saturation: number
  specular: number; tint: string; grain: number; radius: number
}

export interface Appearance {
  height: number; iconSize: number; opacity: number; accent: string
  theme: 'auto' | 'light' | 'dark'
  edge: 'top' | 'bottom'
  alignment: 'left' | 'center' | 'right'
  margin: number
  quality: 'auto' | 'high' | 'balanced' | 'lite'
  glass: GlassStyle
}

export type AppearancePatch = Partial<Omit<Appearance, 'glass'>> & { glass?: Partial<GlassStyle> }
export const defaults: Appearance = {
  height: 54, iconSize: 28, opacity: 64, accent: '#75cfc2',
  theme: 'auto', edge: 'bottom', alignment: 'center', margin: 8, quality: 'auto',
  glass: {
    refraction: 36, bevel: 10, blur: 20, dispersion: 13, saturation: 124,
    specular: 58, tint: '#80939b', grain: 1, radius: 19,
  },
}

export const presets: { label: string; patch: AppearancePatch }[] = [
  { label: 'Clear', patch: { opacity: 33, glass: { refraction: 28, bevel: 8, blur: 6, dispersion: 7, saturation: 116, specular: 70, tint: '#a4b9bf', grain: 0, radius: 17 } } },
  { label: 'Frosted', patch: { opacity: 73, glass: { refraction: 20, bevel: 12, blur: 38, dispersion: 4, saturation: 106, specular: 53, tint: '#b7c8d2', grain: 2, radius: 22 } } },
  { label: 'Tinted dark', patch: { theme: 'dark', opacity: 82, glass: { refraction: 38, bevel: 9, blur: 20, dispersion: 15, saturation: 130, specular: 41, tint: '#364563', grain: 1, radius: 17 } } },
  { label: 'Apple-like', patch: { opacity: 48, glass: { refraction: 68, bevel: 15, blur: 16, dispersion: 25, saturation: 139, specular: 80, tint: '#9eaaaa', grain: 1, radius: 23 } } },
]

export function mergeAppearance<T extends AppearancePatch>(current: T, patch: AppearancePatch): T {
  return { ...current, ...patch, glass: { ...current.glass, ...patch.glass } }
}

export function paint(element: HTMLElement, value: Appearance, systemLight: boolean) {
  const { glass } = value
  const light = value.theme === 'light' || (value.theme === 'auto' && systemLight)
  element.dataset.theme = light ? 'light' : 'dark'
  element.dataset.edge = value.edge
  element.dataset.alignment = value.alignment
  element.dataset.quality = value.quality
  const colors: Record<string, string> = {
    '--dock-height': `${value.height}px`,
    '--dock-icon': `${Math.min(value.iconSize, value.height - 16)}px`,
    '--dock-margin': `${value.margin}px`,
    '--glass-radius': `${Math.min(glass.radius, value.height / 2)}px`,
    '--glass-opacity': `${value.opacity}%`,
    '--dock-accent': value.accent,
    '--glass-tint': glass.tint,
    '--glass-rim': `${glass.specular}%`,
    '--glass-bevel': `${glass.bevel}px`,
    '--glass-dispersion': `${glass.dispersion * .045}px`,
    '--glass-refraction': `${glass.refraction * .15}px`,
    '--glass-saturation': `${glass.saturation}%`,
    '--glass-blur': `${glass.blur}px`,
    '--glass-grain': `${glass.grain}%`,
  }
  for (const [property, color] of Object.entries(colors)) element.style.setProperty(property, color)
}
