export function calculate(expression: string): number | null {
  const input = expression.replace(/\s/g, '')
  if (!input || input.length > 160) return null
  const tokens = input.match(/\d+(?:\.\d*)?|\.\d+|[-+*/^%()]/g) ?? []
  if (tokens.join('') !== input) return null
  let pos = 0
  const consume = (token: string) => tokens[pos] === token && (++pos > 0)
  function atom(): number {
    if (consume('(')) {
      const value = sum()
      if (!consume(')')) throw Error()
      return value
    }
    const token = tokens[pos++]
    if (!token || !/^\d|^\./.test(token)) throw Error()
    return Number(token)
  }
  function unary(): number {
    if (consume('+')) return unary()
    if (consume('-')) return -unary()
    const value = atom()
    return consume('^') ? value ** unary() : value
  }
  function product() {
    let value = unary()
    for (;;) {
      if (consume('*')) value *= unary()
      else if (consume('/')) value /= unary()
      else if (consume('%')) value %= unary()
      else return value
    }
  }
  function sum() {
    let value = product()
    for (;;) {
      if (consume('+')) value += product()
      else if (consume('-')) value -= product()
      else return value
    }
  }
  try {
    const value = sum()
    return pos === tokens.length && Number.isFinite(value) ? value : null
  } catch {
    return null
  }
}

const quantities: Record<string, [string, number]> = {
  cm:['length',.01],m:['length',1],km:['length',1000],in:['length',.0254],
  ft:['length',.3048],mi:['length',1609.344],g:['mass',.001],kg:['mass',1],
  oz:['mass',.028349523125],lb:['mass',.45359237],mL:['volume',.001],L:['volume',1],'US gal':['volume',3.785411784],
}
const temperatures = ['°C','°F','K']
export function convert(amount: number, from: string, to: string) {
  if (!Number.isFinite(amount)) return null
  if (temperatures.includes(from) && temperatures.includes(to)) {
    const c = from === '°C' ? amount : from === '°F' ? (amount - 32) * 5/9 : amount - 273.15
    return to === '°C' ? c : to === '°F' ? c * 9/5 + 32 : c + 273.15
  }
  const origin = quantities[from], target = quantities[to]
  return origin && target && origin[0] === target[0] ? amount * origin[1] / target[1] : null
}
