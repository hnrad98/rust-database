use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use rust_database::database::Database;
use rust_database::disk::RealFolder;
use rust_database::shell;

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
    let folder = RealFolder::open(&arguments.folder)?;
    let mut database = Database::open(Box::new(folder))?;
    if database.removed() > 0 {
        eprintln!(
            "The last save was unfinished, so it was removed ({} bytes)",
            database.removed()
        );
    }

    shell::start(&mut database)?;
    Ok(())
}
