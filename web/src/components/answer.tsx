import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { count, isDate, milliseconds, number } from '@/format'
import { cn } from '@/lib/utils'
import type { Answer as Found } from '@/messages'

export function Answer({ answer }: { answer: Found }) {
  const { message, columns, cells } = answer
  const shown = columns.length ? cells.length / columns.length : 0
  const rows = Array.from({ length: shown }, (_, row) =>
    cells.slice(row * columns.length, (row + 1) * columns.length),
  )

  return (
    <section aria-label="Answer">
      <p className="flex flex-wrap items-baseline gap-x-3">
        <span className="font-mono text-7xl tracking-tighter sm:text-8xl">
          {milliseconds(answer.time)}
        </span>
        <span className="text-3xl sm:text-4xl">ms</span>
        <span className="ml-3 text-lg text-muted-foreground">
          {message ?? size(answer.rows, shown)}
        </span>
      </p>
      {columns.length > 0 && (
        <Table className="mt-8 text-base">
          <TableHeader>
            <TableRow className="hover:bg-transparent">
              {columns.map((column, i) => (
                <TableHead
                  key={i}
                  className={cn(
                    'px-4 first:pl-0 last:pr-0 font-normal text-muted-foreground',
                    column.isNumber && 'text-right',
                  )}
                >
                  {column.name}
                </TableHead>
              ))}
            </TableRow>
          </TableHeader>
          <TableBody>
            {rows.map((row, i) => (
              <TableRow key={i} className="hover:bg-transparent">
                {row.map((cell, j) => (
                  <TableCell
                    key={j}
                    className={cn(
                      'px-4 py-2.5 first:pl-0 last:pr-0',
                      columns[j].isNumber && 'text-right',
                      (columns[j].isNumber || isDate(cell)) && 'font-mono text-[15px]',
                    )}
                  >
                    {columns[j].isNumber ? number(cell) : cell}
                  </TableCell>
                ))}
              </TableRow>
            ))}
          </TableBody>
        </Table>
      )}
    </section>
  )
}

function size(rows: number, shown: number) {
  return rows > shown ? `First ${shown} of ${count(rows, 'row')}` : count(rows, 'row')
}
