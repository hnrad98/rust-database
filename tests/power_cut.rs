//! Cuts the power on a pretend disk, and checks what's left.

mod pretend_disk;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use pretend_disk::PretendDisk;
use rust_database::database::{Answer, Database};
use rust_database::error::Error;
use rust_database::folder::Folder;
use rust_database::statement;
use rust_database::value::Value;

/// So small that rows move to a column file all the time.
const BLOCK_ROWS: usize = 4;

/// Two tables, because moving the rows of one must leave the other alone.
const TABLES: [&str; 2] = ["sales", "returns"];

fn open(disk: &PretendDisk) -> Result<Database, Error> {
    Database::with_blocks(Box::new(disk.clone()), BLOCK_ROWS)
}

fn run(database: &mut Database, sql: &str) -> Result<Answer, Error> {
    database.run(&statement::read(sql)?[0])
}

fn create(database: &mut Database, table: &str) -> Result<Answer, Error> {
    run(
        database,
        &format!("CREATE TABLE {table} (id INT, item TEXT)"),
    )
}

fn insert(
    database: &mut Database,
    table: &str,
    first: usize,
    count: usize,
) -> Result<Answer, Error> {
    let rows: Vec<_> = (first..first + count)
        .map(|id| format!("({id}, '{}')", item(id)))
        .collect();
    let sql = format!("INSERT INTO {table} VALUES {}", rows.join(", "));
    run(database, &sql)
}

fn copy(
    database: &mut Database,
    table: &str,
    first: usize,
    count: usize,
    folder: &Path,
) -> Result<Answer, Error> {
    let lines: Vec<_> = (first..first + count)
        .map(|id| format!("{id},{}\n", item(id)))
        .collect();
    let path = folder.join("rows.csv");
    fs::write(&path, lines.concat()).unwrap();
    run(database, &format!("COPY {table} FROM '{}'", path.display()))
}

/// Longer for some rows than for others, and up to more than one sector.
fn item(id: usize) -> String {
    format!("{id}x").repeat(1 + id * 7 % 150)
}

/// Checks that the rows are 0, 1, 2 and so on, so none is missing, doubled or changed.
fn count_rows(database: &mut Database, table: &str) -> usize {
    let answer = run(
        database,
        &format!("SELECT id, item FROM {table} ORDER BY id"),
    );
    let Ok(Answer::Rows { rows, .. }) = answer else {
        panic!("{answer:?}");
    };
    for (id, row) in rows.iter().enumerate() {
        assert_eq!(*row, [Value::Int(id as i64), Value::Text(item(id))]);
    }
    rows.len()
}

fn count_both(database: &mut Database) -> [usize; 2] {
    TABLES.map(|table| count_rows(database, table))
}

/// Adds rows to both tables until the power goes out. Returns how many rows each has
/// then, and how many it would have if the last statement was saved after all.
fn add_until_it_fails(
    database: &mut Database,
    mut rows: [usize; 2],
    csv_folder: &Path,
    random: &mut fastrand::Rng,
) -> ([usize; 2], [usize; 2]) {
    loop {
        let table = random.usize(0..2);
        let first = rows[table];
        let count = random.usize(1..4);
        let result = match random.u8(0..4) {
            0 => copy(database, TABLES[table], first, count, csv_folder),
            _ => insert(database, TABLES[table], first, count),
        };
        let before = rows;
        rows[table] += count;
        if result.is_err() {
            return (before, rows);
        }
    }
}

#[test]
fn no_confirmed_row_is_lost_in_10_000_power_cuts() {
    let csv_folder = tempfile::tempdir().unwrap();
    let mut random = fastrand::Rng::with_seed(1);
    let mut removed = 0;
    let mut unconfirmed = 0;
    let mut leftovers = 0;
    for seed in 0..1000 {
        let disk = PretendDisk::new(seed);
        let mut database = open(&disk).unwrap();
        for table in TABLES {
            create(&mut database, table).unwrap();
        }
        drop(database);
        let mut rows = [0, 0];

        for _ in 0..10 {
            disk.cut_power_after(random.usize(0..40));
            let (mut confirmed, mut one_more) = (rows, rows);
            if let Ok(mut database) = open(&disk) {
                (confirmed, one_more) =
                    add_until_it_fails(&mut database, rows, csv_folder.path(), &mut random);
            }
            // Sometimes only the program dies. Then what it left behind is shown to the
            // user first, and nothing may change after that.
            disk.keep_power();
            if random.bool() {
                let shown = count_both(&mut open(&disk).unwrap());
                assert!(shown == confirmed || shown == one_more);
                (confirmed, one_more) = (shown, shown);
            }
            disk.cut_power();

            let files_before = disk.names().unwrap().len();
            let mut database = open(&disk).expect("a power cut isn't damage");
            leftovers += (disk.names().unwrap().len() < files_before) as usize;
            removed += (database.removed() > 0) as usize;

            // The last statement may be saved without the database getting to say so.
            // Then all of its rows are there.
            rows = count_both(&mut database);
            assert!(
                rows == confirmed || rows == one_more,
                "{confirmed:?} or {one_more:?}, {rows:?} found"
            );
            unconfirmed += (rows != confirmed) as usize;
        }
    }
    println!("{removed} unfinished saves, {unconfirmed} statements saved but not confirmed");
    println!("{leftovers} times a file was left over and removed");
    // Otherwise the power never went out at the interesting moments.
    assert!(removed > 500);
    assert!(unconfirmed > 100);
    assert!(leftovers > 1000);
}

/// Changes random rows, and makes the same change to `rows`, which has the id of each row
/// and how often it was changed.
fn change(
    database: &mut Database,
    rows: &mut BTreeMap<i64, i64>,
    random: &mut fastrand::Rng,
) -> Result<Answer, Error> {
    let next = rows.last_key_value().map_or(0, |(id, _)| id + 1);
    let from = random.i64(0..=next);
    let to = from + random.i64(0..6);
    let sql = match random.u8(0..4) {
        0 | 1 => {
            let new = next..next + random.i64(1..4);
            rows.extend(new.clone().map(|id| (id, 0)));
            let values: Vec<_> = new.map(|id| format!("({id}, 0)")).collect();
            format!("INSERT INTO sales VALUES {}", values.join(", "))
        }
        2 => {
            rows.range_mut(from..=to).for_each(|(_, count)| *count += 1);
            format!("UPDATE sales SET changed = changed + 1 WHERE id BETWEEN {from} AND {to}")
        }
        _ => {
            rows.retain(|id, _| !(from..=to).contains(id));
            format!("DELETE FROM sales WHERE id BETWEEN {from} AND {to}")
        }
    };
    run(database, &sql)
}

fn changed_rows(database: &mut Database) -> BTreeMap<i64, i64> {
    let answer = run(database, "SELECT id, changed FROM sales");
    let Ok(Answer::Rows { rows, .. }) = answer else {
        panic!("{answer:?}");
    };
    let mut found = BTreeMap::new();
    for row in &rows {
        let [Value::Int(id), Value::Int(changed)] = row[..] else {
            panic!("{row:?}");
        };
        assert_eq!(found.insert(id, changed), None, "row {id} is there twice");
    }
    found
}

#[test]
fn no_confirmed_change_is_lost_in_10_000_power_cuts() {
    let mut random = fastrand::Rng::with_seed(4);
    let mut unconfirmed = 0;
    let mut smaller = 0;
    for seed in 0..1000 {
        let disk = PretendDisk::new(seed);
        let sql = "CREATE TABLE sales (id INT, changed INT)";
        run(&mut open(&disk).unwrap(), sql).unwrap();
        let mut rows = BTreeMap::new();

        for _ in 0..10 {
            let in_files_before = rows_in_files(&disk);
            disk.cut_power_after(random.usize(0..80));
            let mut one_more = rows.clone();
            if let Ok(mut database) = open(&disk) {
                let error = loop {
                    match change(&mut database, &mut one_more, &mut random) {
                        Ok(_) => rows = one_more.clone(),
                        Err(error) => break error,
                    }
                };
                assert!(matches!(error, Error::Disk(_)), "{error}");
            }
            disk.cut_power();

            // The last change may be saved without the database getting to say so. Then all
            // of it is there.
            let found = changed_rows(&mut open(&disk).expect("a power cut isn't damage"));
            assert!(
                found == rows || found == one_more,
                "{rows:?} or {one_more:?}, {found:?} found"
            );
            unconfirmed += (found != rows) as usize;
            rows = found;
            smaller += (rows_in_files(&disk) < in_files_before) as usize;
        }
    }
    println!(
        "{unconfirmed} changes saved but not confirmed, {smaller} times the files got smaller"
    );
    assert!(unconfirmed > 100);
    assert!(smaller > 100);
}

/// A disk can fail without the power going out, for example because it's full. Then the
/// database goes on with what it has.
#[test]
fn a_failing_disk_loses_no_confirmed_change() {
    let mut random = fastrand::Rng::with_seed(5);
    let mut went_on = 0;
    for seed in 0..2000 {
        let disk = PretendDisk::new(seed);
        let mut database = open(&disk).unwrap();
        run(&mut database, "CREATE TABLE sales (id INT, changed INT)").unwrap();
        let mut rows = BTreeMap::new();
        for _ in 0..random.usize(5..15) {
            change(&mut database, &mut rows, &mut random).unwrap();
        }

        disk.cut_power_after(random.usize(0..20));
        let mut one_more = rows.clone();
        while change(&mut database, &mut one_more, &mut random).is_ok() {
            rows = one_more.clone();
        }
        disk.keep_power();
        for _ in 0..5 {
            assert_eq!(changed_rows(&mut database), rows);
            let mut after = rows.clone();
            match change(&mut database, &mut after, &mut random) {
                Ok(_) => (rows, one_more) = (after.clone(), after),
                Err(error) => assert_eq!(error, Error::SaveFailedBefore),
            }
            went_on += (rows == one_more) as usize;
        }
        drop(database);
        let found = changed_rows(&mut open(&disk).unwrap());
        assert!(found == rows || found == one_more);
    }
    println!("{went_on} changes after a failure");
    assert!(went_on > 1000);
}

#[test]
fn changing_one_row_again_and_again_takes_no_more_space() {
    let disk = PretendDisk::new(0);
    let mut database = open(&disk).unwrap();
    create(&mut database, "sales").unwrap();
    insert(&mut database, "sales", 0, 1).unwrap();
    for _ in 0..500 {
        run(&mut database, "UPDATE sales SET item = 'fig'").unwrap();
    }
    assert!(disk.length("changes.log") < 2000);
}

/// Also counts the deleted ones that are still there.
fn rows_in_files(disk: &PretendDisk) -> usize {
    let database = open(disk).unwrap();
    let files = database.table("sales").unwrap().files();
    files.iter().map(|stored| stored.file.row_count()).sum()
}

/// The first steps of a database, before anything is in it.
#[test]
fn a_power_cut_while_creating_a_table_leaves_all_or_nothing() {
    for seed in 0..1000 {
        let disk = PretendDisk::new(seed);
        disk.cut_power_after(seed as usize % 7);
        let result = open(&disk).and_then(|mut database| create(&mut database, "sales"));
        disk.cut_power();

        let mut database = open(&disk).expect("a power cut isn't damage");
        if database.table("sales").is_ok() {
            assert_eq!(count_rows(&mut database, "sales"), 0);
        } else {
            assert!(result.is_err());
        }
    }
}

/// A database with rows in column files and in the log.
fn filled(seed: u64) -> PretendDisk {
    let disk = PretendDisk::new(seed);
    let mut database = open(&disk).unwrap();
    create(&mut database, "sales").unwrap();
    for id in 0..7 {
        insert(&mut database, "sales", id, 1).unwrap();
    }
    disk
}

#[test]
fn one_wrong_bit_in_older_saves_is_always_reported() {
    let mut random = fastrand::Rng::with_seed(2);
    for seed in 0..2000 {
        let disk = filled(seed);
        let older = disk.length("changes.log");
        insert(&mut open(&disk).unwrap(), "sales", 7, 1).unwrap();

        disk.flip_bit("changes.log", random.usize(0..older));
        let error = open(&disk).err();
        assert!(matches!(error, Some(Error::Damaged(_) | Error::NotALog)));
    }
}

#[test]
fn one_wrong_bit_in_a_column_file_is_always_reported() {
    let mut random = fastrand::Rng::with_seed(3);
    for seed in 0..2000 {
        let disk = filled(seed);
        disk.flip_bit("1.columns", random.usize(0..disk.length("1.columns")));
        let mut database = open(&disk).unwrap();
        let error = run(&mut database, "SELECT * FROM sales").err();
        assert!(matches!(error, Some(Error::DamagedColumn { .. })));
    }
}

#[test]
fn a_question_only_reads_its_own_columns() {
    let disk = filled(4);
    // The file starts with the ids, and the items come after them.
    disk.flip_bit("1.columns", 0);
    let mut database = open(&disk).unwrap();
    assert!(run(&mut database, "SELECT item FROM sales").is_ok());
    assert!(run(&mut database, "SELECT id FROM sales").is_err());
    assert!(run(&mut database, "SELECT item FROM sales WHERE id * 2 > 0").is_err());
    assert!(run(&mut database, "SELECT item FROM sales WHERE 2 * id > 0").is_err());
    assert!(run(&mut database, "SELECT item FROM sales WHERE NOT id IS NULL").is_err());
    assert!(run(&mut database, "SELECT item FROM sales ORDER BY id").is_err());
    assert!(run(&mut database, "SELECT max(item) FROM sales GROUP BY item").is_ok());
    assert!(run(&mut database, "SELECT max(id + 1) FROM sales").is_err());
    assert!(run(&mut database, "SELECT count(*) FROM sales GROUP BY id").is_err());
}

#[test]
fn a_question_skips_blocks_without_a_match() {
    let disk = filled(4);
    // Damages the first block, with the ids 0 to 3.
    disk.flip_bit("1.columns", 0);
    let mut database = open(&disk).unwrap();
    for condition in ["id > 3", "3 < id", "id = 5", "id > 9 OR id BETWEEN 4 AND 6"] {
        let sql = format!("SELECT count(*) FROM sales WHERE {condition}");
        assert!(run(&mut database, &sql).is_ok(), "{condition}");
    }
    for condition in [
        "id >= 3",
        "4 > id",
        "id <> 5",
        "id > 9 OR id = 3",
        "NOT id > 3",
    ] {
        let sql = format!("SELECT count(*) FROM sales WHERE {condition}");
        assert!(run(&mut database, &sql).is_err(), "{condition}");
    }
}

#[test]
fn what_the_log_knows_is_not_read_from_the_file() {
    let disk = filled(4);
    for position in 0..disk.length("1.columns") {
        disk.flip_bit("1.columns", position);
    }
    let mut database = open(&disk).unwrap();
    let known = "count(*), min(id), max(id), max(id) - min(id)";
    let answer = run(&mut database, &format!("SELECT {known} FROM sales")).unwrap();
    let Answer::Rows { rows, .. } = answer else {
        panic!("not an answer with rows")
    };
    assert_eq!(rows, [[7, 0, 6, 6].map(Value::Int)]);

    for sql in [
        "SELECT count(id) FROM sales",
        "SELECT max(item) FROM sales",
        "SELECT max(-id) FROM sales",
        "SELECT count(*), sum(id) FROM sales",
        "SELECT count(*) FROM sales WHERE id >= 0",
        "SELECT max(id) FROM sales GROUP BY item",
    ] {
        assert!(run(&mut database, sql).is_err(), "{sql}");
    }
}

#[test]
fn a_missing_file_is_reported() {
    let disk = filled(4);
    disk.lose("1.columns");
    let error = open(&disk).err();
    assert_eq!(error, Some(Error::MissingFile("1.columns".to_string())));

    let disk = filled(4);
    disk.lose("changes.log");
    let error = open(&disk).err();
    assert_eq!(error, Some(Error::MissingFile("changes.log".to_string())));
}

#[test]
fn after_a_failed_save_nothing_more_is_saved() {
    let disk = PretendDisk::new(5);
    let mut database = open(&disk).unwrap();
    create(&mut database, "sales").unwrap();
    insert(&mut database, "sales", 0, 1).unwrap();

    disk.cut_power_after(0);
    assert!(insert(&mut database, "sales", 1, 1).is_err());
    disk.keep_power();
    let error = insert(&mut database, "sales", 1, 1).unwrap_err();
    assert_eq!(error, Error::SaveFailedBefore);
    assert_eq!(count_rows(&mut database, "sales"), 1);

    let mut database = open(&disk).unwrap();
    insert(&mut database, "sales", 1, 1).unwrap();
    assert_eq!(count_rows(&mut open(&disk).unwrap(), "sales"), 2);
}

/// Every step of moving rows fails once. The database must go on as if nothing happened,
/// or refuse to save, but never lose or double a row.
#[test]
fn moving_rows_can_fail_at_every_step() {
    for steps in 0..20 {
        let disk = PretendDisk::new(6);
        let mut database = open(&disk).unwrap();
        create(&mut database, "sales").unwrap();
        insert(&mut database, "sales", 0, BLOCK_ROWS).unwrap();

        disk.cut_power_after(steps);
        let mut rows = BLOCK_ROWS;
        rows += insert(&mut database, "sales", rows, 1).is_ok() as usize;
        disk.keep_power();
        assert_eq!(count_rows(&mut database, "sales"), rows);
        rows += insert(&mut database, "sales", rows, 1).is_ok() as usize;
        assert_eq!(count_rows(&mut database, "sales"), rows);

        let found = count_rows(&mut open(&disk).unwrap(), "sales");
        assert!(found == rows || found == rows + 1, "{found} of {rows}");
    }
}
