import type { ReactNode } from 'react'

export function Glass({ children, variant, className = '' }: {
  children: ReactNode
  variant: 'slab' | 'tile' | 'flyout'
  className?: string
}) {
  return <div className={`glass glass-${variant} ${className}`}>{children}</div>
}
