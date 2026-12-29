import init, { Files, type Engine } from './engine/engine'
import type { FromWorker, ToWorker } from './messages'

let engine: Engine

// The browser's own `postMessage` doesn't know what we send.
const send = (message: FromWorker) => postMessage(message)

self.onmessage = async ({ data }: MessageEvent<ToWorker>) => {
  if (data.kind === 'open') {
    try {
      engine = await open(data.folder)
      send({ kind: 'ready', tables: tables() })
    } catch {
      send({ kind: 'failed' })
    }
  } else {
    send({ kind: 'started' })
    send(run(data.sql))
  }
}

async function open(folder: string) {
  await init()
  const files = new Files()
  files.add('changes.log', await bytes(await fetch(`${folder}changes.log`)))

  const columns = await fetch(`${folder}1.columns.gzip`)
  const plain = counted(columns).pipeThrough(new DecompressionStream('gzip'))
  files.add('1.columns', await bytes(new Response(plain)))
  return files.open()
}

async function bytes(response: Response) {
  if (!response.ok) throw new Error(response.statusText)
  return new Uint8Array(await response.arrayBuffer())
}

/** Tells the page how much has arrived. */
function counted(response: Response) {
  if (!response.ok || !response.body) throw new Error(response.statusText)
  const size = Number(response.headers.get('content-length'))
  let arrived = 0
  return response.body.pipeThrough(
    new TransformStream<Uint8Array<ArrayBuffer>, Uint8Array<ArrayBuffer>>({
      transform(chunk, controller) {
        arrived += chunk.length
        if (size) send({ kind: 'loading', percent: (100 * arrived) / size })
        controller.enqueue(chunk)
      },
    }),
  )
}

function run(sql: string): FromWorker {
  const start = performance.now()
  try {
    const { message, names, numbers, cells, rows } = engine.run(sql)
    const time = performance.now() - start
    const columns = names.map((name, i) => ({ name, isNumber: numbers[i] === 1 }))
    const answer = { message, columns, cells, rows, time }
    return { kind: 'answer', answer, tables: tables() }
  } catch (error) {
    // The database's own errors are plain ones. Any other means that it has stopped.
    if (error instanceof Error && error.name === 'Error') {
      return { kind: 'error', text: error.message }
    }
    return { kind: 'stopped' }
  }
}

function tables() {
  return engine.tables().map(({ name, rows, columns, types }) => ({
    name,
    rows,
    columns: columns.map((column, i) => ({ name: column, type: types[i] })),
  }))
}
