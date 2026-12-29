import { useCallback, useEffect, useRef, useState } from 'react'
import type { Answer, FromWorker, Table, ToWorker } from './messages'

const MOST_SECONDS = 10

const TOO_LONG = `This took more than ${MOST_SECONDS} seconds, so it was stopped`
const TOO_MUCH = 'This was too much for the database, so it started again'
const FAILED = 'The database didn’t load. Reload the page to try again'

/** Runs the database in a worker, so a long question doesn't freeze the page. */
export function useDatabase(firstQuestion: string) {
  const [percent, setPercent] = useState(0)
  const [ready, setReady] = useState(false)
  const [running, setRunning] = useState(false)
  const [tables, setTables] = useState<Table[]>([])
  const [answer, setAnswer] = useState<Answer>()
  const [error, setError] = useState<string>()
  const worker = useRef<Worker>(undefined)
  const timer = useRef<number>(undefined)

  const start = useCallback(function open(first?: string) {
    const send = (message: ToWorker) => worker.current?.postMessage(message)

    const restart = (reason: string) => {
      worker.current?.terminate()
      setError(reason)
      setReady(false)
      open()
    }

    worker.current = new Worker(new URL('./worker.ts', import.meta.url), { type: 'module' })
    worker.current.onmessage = ({ data }: MessageEvent<FromWorker>) => {
      switch (data.kind) {
        case 'loading':
          setPercent(data.percent)
          return
        case 'started':
          setRunning(true)
          timer.current = setTimeout(() => restart(TOO_LONG), MOST_SECONDS * 1000)
          return
        case 'ready':
          setReady(true)
          setTables(data.tables)
          if (first) send({ kind: 'run', sql: first })
          break
        case 'answer':
          setAnswer(data.answer)
          setTables(data.tables)
          setError(undefined)
          break
        case 'error':
          setError(data.text)
          break
        case 'stopped':
          restart(TOO_MUCH)
          break
        case 'failed':
          setError(FAILED)
      }
      clearTimeout(timer.current)
      setRunning(false)
    }
    send({ kind: 'open', folder: new URL('sales/', document.baseURI).href })
  }, [])

  useEffect(() => {
    start(firstQuestion)
    return () => {
      clearTimeout(timer.current)
      worker.current?.terminate()
    }
  }, [firstQuestion, start])

  const run = useCallback((sql: string) => {
    worker.current?.postMessage({ kind: 'run', sql } satisfies ToWorker)
  }, [])

  return { percent, ready, running, tables, answer, error, run }
}
