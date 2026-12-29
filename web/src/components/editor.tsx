import { PostgreSQL, sql } from '@codemirror/lang-sql'
import { HighlightStyle, syntaxHighlighting } from '@codemirror/language'
import { tags } from '@lezer/highlight'
import CodeMirror, { EditorView, Prec, keymap } from '@uiw/react-codemirror'
import { useMemo } from 'react'
import type { Table } from '@/messages'

const theme = EditorView.theme({
  '&': { backgroundColor: 'transparent', color: 'var(--foreground)', fontSize: '15px' },
  '&.cm-focused': { outline: 'none' },
  '.cm-scroller': { fontFamily: 'var(--font-mono)', lineHeight: '1.7' },
  '.cm-content': { padding: '0', caretColor: 'var(--foreground)' },
  '.cm-line': { padding: '0' },
  '.cm-cursor': { borderLeftColor: 'var(--foreground)' },
  '.cm-tooltip': {
    backgroundColor: 'var(--popover)',
    border: '1px solid var(--border)',
    borderRadius: '12px',
    overflow: 'hidden',
  },
  '.cm-tooltip.cm-tooltip-autocomplete > ul': { fontFamily: 'var(--font-mono)' },
  '.cm-tooltip.cm-tooltip-autocomplete > ul > li[aria-selected]': {
    backgroundColor: 'var(--primary)',
    color: 'var(--primary-foreground)',
  },
})

// SQL's own words step back, so the names and values stand out.
const colours = HighlightStyle.define([
  { tag: [tags.keyword, tags.punctuation, tags.operator], color: 'var(--muted-foreground)' },
])

type Props = {
  value: string
  tables: Table[]
  onChange: (value: string) => void
  onRun: () => void
}

export function Editor({ value, tables, onChange, onRun }: Props) {
  const extensions = useMemo(() => {
    const names = tables.map((table) => [table.name, table.columns.map((column) => column.name)])
    const run = () => {
      onRun()
      return true
    }
    return [
      theme,
      syntaxHighlighting(colours),
      EditorView.lineWrapping,
      EditorView.contentAttributes.of({ 'aria-label': 'SQL' }),
      sql({ dialect: PostgreSQL, schema: Object.fromEntries(names), upperCaseKeywords: true }),
      Prec.highest(keymap.of([{ key: 'Mod-Enter', run }])),
    ]
  }, [tables, onRun])

  return (
    <CodeMirror
      value={value}
      onChange={onChange}
      theme="none"
      extensions={extensions}
      minHeight="7rem"
      indentWithTab={false}
      basicSetup={{
        lineNumbers: false,
        foldGutter: false,
        highlightActiveLine: false,
        syntaxHighlighting: false,
      }}
    />
  )
}
