//! Kills the real program while it saves, and checks what's left.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use rust_database::database::Database;
use rust_database::disk::LogFile;
use rust_database::statement;
use rust_database::value::Value;

const LINES: usize = 40;

#[test]
fn killed_30_times() {
    kill_while_saving(30);
}

#[test]
#[ignore = "takes about a minute"]
fn killed_1000_times() {
    kill_while_saving(1000);
}

fn kill_while_saving(times: usize) {
    let folder = tempfile::tempdir().unwrap();
    let mut random = fastrand::Rng::with_seed(1);
    let mut database = open(folder.path());
    let create = statement::read("CREATE TABLE sales (id INT, item TEXT)").unwrap();
    database.run(&create[0]).unwrap();
    drop(database);

    let mut rows = 0;
    let mut unconfirmed = 0;
    for _ in 0..times {
        let wait = Duration::from_micros(random.u64(0..60_000));
        let confirmed = add_until_killed(folder.path(), rows, wait, &mut random);
        let found = count_rows(folder.path());

        // The last row may be saved without the program getting to say so.
        let expected = rows + confirmed;
        assert!(found >= expected, "{expected} confirmed, {found} found");
        assert!(found <= expected + 1, "{expected} confirmed, {found} found");
        unconfirmed += found - expected;
        rows = found;
    }
    println!("{times} kills, {rows} rows, {unconfirmed} saved but not confirmed");
    assert!(rows > times);
}

/// Returns how many rows the program confirmed before it was killed.
fn add_until_killed(
    folder: &Path,
    first: usize,
    wait: Duration,
    random: &mut fastrand::Rng,
) -> usize {
    let mut program = Command::new(env!("CARGO_BIN_EXE_rust-database"))
        .arg(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = String::new();
    for id in first..first + LINES {
        let item = "x".repeat(random.usize(0..1000));
        lines.push_str(&format!("INSERT INTO sales VALUES ({id}, '{item}');\n"));
    }
    let mut input = program.stdin.take().unwrap();
    input.write_all(lines.as_bytes()).unwrap();

    sleep(wait);
    program.kill().unwrap();
    program.wait().unwrap();

    let mut output = String::new();
    let mut printed = program.stdout.take().unwrap();
    printed.read_to_string(&mut output).unwrap();
    output.matches("Added 1 row to sales\n").count()
}

/// Checks that the rows are 0, 1, 2 and so on, so none is missing or doubled.
fn count_rows(folder: &Path) -> usize {
    let database = open(folder);
    let rows = database.table("sales").unwrap().rows();
    for (position, row) in rows.iter().enumerate() {
        assert_eq!(row[0], Value::Int(position as i64));
    }
    rows.len()
}

fn open(folder: &Path) -> Database {
    let file = LogFile::open(folder).unwrap();
    Database::open(Box::new(file)).unwrap()
}
