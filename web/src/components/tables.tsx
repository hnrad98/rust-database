import { Info } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover'
import { Table as Columns, TableBody, TableCell, TableRow } from '@/components/ui/table'
import { count } from '@/format'
import type { Table } from '@/messages'

export function Tables({ tables }: { tables: Table[] }) {
  return (
    <aside aria-label="Tables" className="space-y-10">
      {tables.map((table) => (
        <section key={table.name}>
          <div className="flex h-10 items-center gap-1">
            <h2 className="text-lg font-semibold">{table.name}</h2>
            {table.name === 'sales' && <MadeUp />}
            <span className="ml-auto text-muted-foreground">{count(table.rows, 'row')}</span>
          </div>
          <Columns className="mt-3 border-y text-base">
            <TableBody>
              {table.columns.map((column) => (
                <TableRow key={column.name} className="hover:bg-transparent">
                  <TableCell className="px-0">{column.name}</TableCell>
                  <TableCell className="px-0 text-right text-muted-foreground">
                    {column.type.replace(/\(.*/, '')}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Columns>
        </section>
      ))}
    </aside>
  )
}

function MadeUp() {
  return (
    <Popover>
      <PopoverTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="About these sales">
          <Info className="text-muted-foreground" />
        </Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-64 p-4 text-base">
        Made-up sales from 1992 to 1998, derived from TPC-H data
      </PopoverContent>
    </Popover>
  )
}
