import { ArrowUpRight, Play, TriangleAlert } from 'lucide-react'
import { useCallback, useState } from 'react'
import { Answer } from '@/components/answer'
import { Editor } from '@/components/editor'
import { Tables } from '@/components/tables'
import { Button } from '@/components/ui/button'
import { Progress } from '@/components/ui/progress'
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group'
import { questions } from '@/questions'
import { useDatabase } from '@/use-database'

export function App() {
  const [sql, setSql] = useState(questions[0].sql)
  const { percent, ready, running, tables, answer, error, run } = useDatabase(questions[0].sql)

  const canRun = ready && !running && sql.trim() !== ''
  const runTyped = useCallback(() => {
    if (canRun) run(sql)
  }, [canRun, run, sql])
  const choose = (name: string) => {
    const question = questions.find((question) => question.name === name)
    if (question) {
      setSql(question.sql)
      run(question.sql)
    }
  }

  return (
    <div className="mx-auto max-w-6xl px-5 pb-24 sm:px-8">
      <header className="flex items-center justify-between py-6">
        <h1 className="text-lg font-semibold">Rust database</h1>
        <Button asChild variant="ghost" className="h-10 px-4 text-base">
          <a href="https://github.com/hnrad98/rust-database">
            GitHub
            <ArrowUpRight data-icon="inline-end" />
          </a>
        </Button>
      </header>

      <main className="mt-6 grid gap-x-16 gap-y-14 lg:grid-cols-[minmax(0,1fr)_15rem]">
        <div className="min-w-0">
          <ToggleGroup
            type="single"
            aria-label="Questions"
            className="w-full flex-wrap"
            value={questions.find((question) => question.sql === sql)?.name ?? ''}
            onValueChange={choose}
            disabled={!ready}
          >
            {questions.map(({ name }) => (
              <ToggleGroupItem key={name} value={name} className="h-10 px-4 text-base font-normal">
                {name}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>

          <div className="mt-4 rounded-lg border bg-card p-5 sm:p-6">
            <Editor value={sql} tables={tables} onChange={setSql} onRun={runTyped} />
            <div className="mt-4 flex justify-end">
              <Button className="h-11 px-6 text-base" disabled={!canRun} onClick={runTyped}>
                <Play data-icon="inline-start" />
                Run
              </Button>
            </div>
          </div>

          <div className="mt-12" aria-live="polite">
            {error ? (
              <p className="flex items-start gap-3 text-lg text-destructive">
                <TriangleAlert className="mt-1 size-5 shrink-0" />
                {error}
              </p>
            ) : answer ? (
              <Answer answer={answer} />
            ) : (
              <Progress value={percent} aria-label="Loading" className="h-2 max-w-sm" />
            )}
          </div>
        </div>

        <Tables tables={tables} />
      </main>
    </div>
  )
}
