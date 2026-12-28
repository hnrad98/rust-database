//! Kills the database while it saves, loads and moves rows, and checks what's left.

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use rust_database::database::{Answer, Database};
use rust_database::disk::RealFolder;
use rust_database::value::Value;
use rust_database::{shell, statement};

/// So small that rows move to a column file all the time.
const BLOCK_ROWS: usize = 6;

const STATEMENTS: usize = 40;
const FOLDER: &str = "FOLDER_TO_OPEN";

#[test]
fn killed_30_times() {
    kill_while_saving(30);
}

#[test]
#[ignore = "takes about two minutes"]
fn killed_1000_times() {
    kill_while_saving(1000);
}

/// Not a test. It's the program that the tests above start and kill: the same prompt as
/// always, but with small blocks.
#[test]
#[ignore = "only runs when another test starts it"]
fn program_to_kill() {
    if let Ok(folder) = env::var(FOLDER) {
        shell::start(&mut open(Path::new(&folder))).unwrap();
    }
}

fn kill_while_saving(times: usize) {
    let folder = tempfile::tempdir().unwrap();
    let csv_folder = tempfile::tempdir().unwrap();
    let mut random = fastrand::Rng::with_seed(1);
    let mut database = open(folder.path());
    let create = statement::read("CREATE TABLE sales (id INT, item TEXT)").unwrap();
    database.run(&create[0]).unwrap();
    drop(database);

    let mut rows = 0;
    let mut unconfirmed = 0;
    for _ in 0..times {
        let statements = write_statements(rows, csv_folder.path(), &mut random);
        let wait = Duration::from_micros(random.u64(0..120_000));
        let confirmed = run_until_killed(folder.path(), &statements, wait);

        // The last statement may be saved without the program getting to say so.
        let expected = rows + total(&statements[..confirmed]);
        let one_more = rows + total(&statements[..STATEMENTS.min(confirmed + 1)]);
        let found = count_rows(folder.path());
        assert!(
            found == expected || found == one_more,
            "{expected} confirmed, {found} found"
        );
        unconfirmed += found - expected;
        rows = found;
    }
    println!("{times} kills, {rows} rows, {unconfirmed} saved but not confirmed");
    assert!(rows > times);
}

struct Line {
    sql: String,
    rows: usize,
}

fn total(lines: &[Line]) -> usize {
    lines.iter().map(|line| line.rows).sum()
}

/// Some statements add a row or two, and others load a small CSV file.
fn write_statements(first: usize, csv_folder: &Path, random: &mut fastrand::Rng) -> Vec<Line> {
    let mut statements = Vec::new();
    let mut id = first;
    for number in 0..STATEMENTS {
        let rows = random.usize(1..4);
        let ids = id..id + rows;
        let item = "x".repeat(random.usize(1..1000));
        let sql = if random.u8(0..4) == 0 {
            let path = csv_folder.join(format!("{number}.csv"));
            let lines: String = ids.map(|id| format!("{id},{item}\n")).collect();
            fs::write(&path, lines).unwrap();
            format!("COPY sales FROM '{}';\n", path.display())
        } else {
            let values: Vec<_> = ids.map(|id| format!("({id}, '{item}')")).collect();
            format!("INSERT INTO sales VALUES {};\n", values.join(", "))
        };
        statements.push(Line { sql, rows });
        id += rows;
    }
    statements
}

/// Returns how many statements the program confirmed before it was killed.
fn run_until_killed(folder: &Path, statements: &[Line], wait: Duration) -> usize {
    let mut program = Command::new(env::current_exe().unwrap())
        .args(["program_to_kill", "--exact", "--ignored", "--nocapture"])
        .env(FOLDER, folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = program.stdin.take().unwrap();
    for line in statements {
        input.write_all(line.sql.as_bytes()).unwrap();
    }

    sleep(wait);
    program.kill().unwrap();
    program.wait().unwrap();

    let mut output = String::new();
    let mut printed = program.stdout.take().unwrap();
    printed.read_to_string(&mut output).unwrap();
    output.matches(" to sales\n").count()
}

/// Checks that the rows are 0, 1, 2 and so on, so none is missing or doubled.
fn count_rows(folder: &Path) -> usize {
    let question = statement::read("SELECT id FROM sales ORDER BY id").unwrap();
    let Answer::Rows { rows, .. } = open(folder).run(&question[0]).unwrap() else {
        panic!("a question gives rows");
    };
    for (position, row) in rows.iter().enumerate() {
        assert_eq!(row[0], Value::Int(position as i64));
    }
    rows.len()
}

fn open(folder: &Path) -> Database {
    let folder = RealFolder::open(folder).unwrap();
    Database::with_blocks(Box::new(folder), BLOCK_ROWS).unwrap()
}
