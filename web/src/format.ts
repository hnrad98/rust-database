const whole = new Intl.NumberFormat('en')

export function count(rows: number, thing: string) {
  return `${whole.format(rows)} ${thing}${rows === 1 ? '' : 's'}`
}

/** Takes the number as text, because a long decimal doesn't fit in JavaScript's numbers. */
export function number(text: string) {
  const digits = text.split('.')[1]?.length ?? 0
  if (!/^-?[\d.]+$/.test(text)) return text
  return new Intl.NumberFormat('en', { minimumFractionDigits: digits }).format(
    text as Intl.StringNumericLiteral,
  )
}

export function isDate(text: string) {
  return /^\d{4}-\d\d-\d\d$/.test(text)
}

/** Some browsers only count whole milliseconds, so there's nothing more exact below 1. */
export function milliseconds(time: number) {
  if (time < 1) return '<1'
  return time < 10 ? time.toFixed(1) : whole.format(Math.round(time))
}
