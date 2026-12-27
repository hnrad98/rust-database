use rust_database::database::Database;
use rust_database::shell;
use rustyline::DefaultEditor;
use rustyline::error::ReadlineError;

fn main() -> Result<(), ReadlineError> {
    let mut database = Database::new();
    let mut editor = DefaultEditor::new()?;

    loop {
        let line = match editor.readline("> ") {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => return Ok(()),
            Err(error) => return Err(error),
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line == "quit" {
            return Ok(());
        }

        editor.add_history_entry(line)?;
        match shell::run(&mut database, line) {
            Ok(output) => println!("{output}"),
            Err(error) => eprintln!("{error}"),
        }
    }
}
