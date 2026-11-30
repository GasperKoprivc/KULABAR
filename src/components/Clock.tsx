import { useEffect, useState } from 'react'

const time = new Intl.DateTimeFormat(undefined, { hour: 'numeric', minute: '2-digit' })
const date = new Intl.DateTimeFormat(undefined, { weekday: 'short', day: 'numeric', month: 'short' })
const fullDate = new Intl.DateTimeFormat(undefined, { dateStyle: 'full' })

export function Clock() {
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    let timer: number
    function tick() {
      window.clearTimeout(timer)
      const current = new Date()
      setNow(current)
      timer = window.setTimeout(tick, 60_000 - (current.getTime() % 60_000))
    }
    tick()
    window.addEventListener('focus', tick)
    return () => {
      window.clearTimeout(timer)
      window.removeEventListener('focus', tick)
    }
  }, [])
  return (
    <time className="clock" title={fullDate.format(now)} dateTime={now.toISOString()}>
      <strong>{time.format(now)}</strong>
      <span>{date.format(now)}</span>
    </time>
  )
}
