use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use rust_database::database::Database;
use rust_database::disk::LogFile;
use rust_database::shell;
use rustyline::DefaultEditor;
use rustyline::error::ReadlineError;

/// A small database that keeps its data in one folder.
#[derive(Parser)]
#[command(version, after_help = "Example: rust-database shop")]
struct Arguments {
    /// The folder with the data. It's made if it doesn't exist
    folder: PathBuf,
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    match run(arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Arguments) -> Result<(), Box<dyn Error>> {
    let file = LogFile::open(&arguments.folder)?;
    let mut database = Database::open(Box::new(file))?;
    if database.removed() > 0 {
        eprintln!(
            "The last save was unfinished, so it was removed ({} bytes)",
            database.removed()
        );
    }

    let mut editor = DefaultEditor::new()?;
    loop {
        let line = match editor.readline("> ") {
            Ok(line) => line,
            Err(ReadlineError::Interrupted) => continue,
            Err(ReadlineError::Eof) => return Ok(()),
            Err(error) => return Err(error.into()),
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
