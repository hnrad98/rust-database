export type Table = {
  name: string
  rows: number
  columns: { name: string; type: string }[]
}

/** Either a message or a table. The cells are given row by row. */
export type Answer = {
  message?: string
  columns: { name: string; isNumber: boolean }[]
  cells: string[]
  rows: number
  time: number
}

export type ToWorker = { kind: 'open'; folder: string } | { kind: 'run'; sql: string }

export type FromWorker =
  | { kind: 'loading'; percent: number }
  | { kind: 'ready'; tables: Table[] }
  | { kind: 'started' }
  | { kind: 'answer'; answer: Answer; tables: Table[] }
  | { kind: 'error'; text: string }
  | { kind: 'stopped' }
  | { kind: 'failed' }
