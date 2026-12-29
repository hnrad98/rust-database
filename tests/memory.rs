//! The database without a disk.

use std::fs;

use rust_database::database::{Answer, Database};
use rust_database::disk::RealFolder;
use rust_database::error::Error;
use rust_database::folder::Folder;
use rust_database::memory::MemoryFolder;
use rust_database::statement;
use rust_database::value::Value;

fn run(database: &mut Database, sql: &str) -> Result<Vec<Vec<Value>>, Error> {
    let mut last = Vec::new();
    for statement in statement::read(sql)? {
        if let Answer::Rows { rows, .. } = database.run(&statement)? {
            last = rows;
        }
    }
    Ok(last)
}

/// Seven rows in blocks of four, so some are in a column file and some in the log.
fn fill(folder: Box<dyn Folder>) -> Database {
    let mut database = Database::with_blocks(folder, 4).unwrap();
    run(&mut database, "CREATE TABLE sales (id INT, item TEXT);").unwrap();
    for id in 0..7 {
        let sql = format!("INSERT INTO sales VALUES ({id}, 'item {id}');");
        run(&mut database, &sql).unwrap();
    }
    database
}

const QUESTION: &str = "SELECT id, item FROM sales WHERE id > 1 ORDER BY id DESC;";

#[test]
fn it_works_without_a_disk() {
    let mut database = fill(Box::new(MemoryFolder::default()));
    let rows = run(&mut database, QUESTION).unwrap();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0][1], Value::Text("item 6".into()));
}

#[test]
fn files_from_a_disk_can_be_used_in_memory() {
    let place = tempfile::tempdir().unwrap();
    let mut on_disk = fill(Box::new(RealFolder::open(place.path()).unwrap()));

    let folder = MemoryFolder::default();
    for entry in fs::read_dir(place.path()).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        folder.add(&name, fs::read(entry.path()).unwrap());
    }
    let mut in_memory = Database::with_blocks(Box::new(folder), 4).unwrap();
    assert_eq!(run(&mut in_memory, QUESTION), run(&mut on_disk, QUESTION));
}

#[test]
fn a_file_that_is_too_short_is_reported() {
    let folder = MemoryFolder::default();
    folder.add("short", vec![1, 2, 3]);
    let file = folder.open("short").unwrap();
    assert_eq!(file.read_part(1, 2).unwrap(), [2, 3]);
    assert!(file.read_part(2, 2).is_err());
    assert!(file.read_part(4, 1).is_err());
    assert!(folder.open("missing").is_err());
}
