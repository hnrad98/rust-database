use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Starts the real program, types the lines into it and waits for it to end.
fn type_in(folder: &Path, lines: &str) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_rust-database"))
        .arg(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = program.stdin.take().unwrap();
    input.write_all(lines.as_bytes()).unwrap();
    drop(input);
    program.wait_with_output().unwrap()
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap()
}

/// The time is different on every run, so it's cut off: "3 rows, 0.1 ms" becomes "3 rows".
fn without_times(output: Vec<u8>) -> String {
    let mut lines = String::new();
    for line in text(output).lines() {
        let line = match line.split_once(", ") {
            Some((rows, time)) if time.ends_with(" ms") => rows,
            _ => line,
        };
        lines.push_str(line);
        lines.push('\n');
    }
    lines
}

#[test]
fn creates_fills_and_asks() {
    let folder = tempfile::tempdir().unwrap();
    let output = type_in(
        folder.path(),
        "\
create table sales (id int, item text, price decimal(10,2), sold date);
insert into sales values
  (1, 'apple', 2.5, '2026-12-01'),
  (2, 'pear, green', -10.25, null);
insert into sales (id, sold, price) values (13, '2026-12-03', 1200);
select * from sales;
select item, price * 2 as double from sales
where price > 0
order by price desc;
tables
",
    );

    let expected = "\
Created table sales
Added 2 rows to sales
Added 1 row to sales
 id  item           price  sold
--------------------------------------
  1  apple           2.50  2026-12-01
  2  pear, green   -10.25  NULL
 13  NULL         1200.00  2026-12-03
3 rows
 item    double
----------------
 NULL   2400.00
 apple     5.00
2 rows
 table  rows
-------------
 sales     3
1 table
";
    assert_eq!(without_times(output.stdout), expected);
    assert!(output.stderr.is_empty());
    assert!(output.status.success());
}

#[test]
fn a_refused_line_changes_nothing_and_the_next_one_still_runs() {
    let folder = tempfile::tempdir().unwrap();
    let output = type_in(
        folder.path(),
        "\
create table sales (id int, price decimal(10,2));
create table sales (id int);
insert into sales values (1, 2.505);
insert into sales values (1);
insert into sale values (1, 2.50);
selec * from sales;
select prise from sales;
select id from sales order by id
",
    );

    let errors = "\
There is already a table \"sales\"
Column price in table sales takes decimal(10,2), not \"2.505\"
Wrong number of values for table sales: expected 2, found 1
No table \"sale\"
Can't read this SQL: expected an SQL statement, found selec at line 1, column 1
No column \"prise\" in table sales
The last statement has no ; at the end, so it didn't run
";
    assert_eq!(text(output.stderr), errors);
    assert_eq!(text(output.stdout), "Created table sales\n");
    assert!(output.status.success());
}

#[test]
fn quit_stops_before_the_next_line() {
    let folder = tempfile::tempdir().unwrap();
    let output = type_in(folder.path(), "quit\ntables\n");
    assert!(output.stdout.is_empty());
    assert!(output.status.success());
}

#[test]
fn a_semicolon_inside_quotes_does_not_end_the_statement() {
    let folder = tempfile::tempdir().unwrap();
    let output = type_in(
        folder.path(),
        "\
create table notes (line text);
insert into notes values ('one;
two');
select line from notes where line <> ';' -- all of them;
;
",
    );
    assert_eq!(text(output.stderr), "");
    let output = without_times(output.stdout);
    assert!(output.ends_with(" one;\n two\n1 row\n"), "{output}");
}

#[test]
fn a_very_long_condition_is_refused_and_does_not_crash() {
    let folder = tempfile::tempdir().unwrap();
    let long = vec!["id = 1"; 10_000].join(" and ");
    let output = type_in(
        folder.path(),
        &format!("create table t (id int);\nselect id from t where {long};\ntables\n"),
    );
    let errors = text(output.stderr);
    assert!(
        errors.starts_with("This SQL is too complicated"),
        "{errors}"
    );
    assert!(text(output.stdout).ends_with("1 table\n"));
}

#[test]
fn everything_is_still_there_the_next_time() {
    let folder = tempfile::tempdir().unwrap();
    let shop = folder.path().join("shop");
    let create = "create table sales (id int, item text, price decimal(10,2), sold date);\n";
    let insert = "insert into sales values (1, null, 2.50, '2026-12-01');\n";
    let show = "select * from sales;\n";
    let first = type_in(&shop, &format!("{create}{insert}{show}"));
    let second = type_in(&shop, show);

    let first = without_times(first.stdout);
    let second = without_times(second.stdout);
    assert!(second.contains("1  NULL   2.50  2026-12-01"), "{second}");
    assert!(first.ends_with(&second));
}

#[test]
fn an_unfinished_save_is_removed_and_reported() {
    let folder = tempfile::tempdir().unwrap();
    type_in(
        folder.path(),
        "\
create table sales (id int);
insert into sales values (1);
insert into sales values (2);
",
    );
    let log = folder.path().join("changes.log");
    let bytes = fs::read(&log).unwrap();
    fs::write(&log, &bytes[..bytes.len() - 5]).unwrap();

    let output = type_in(
        folder.path(),
        "insert into sales values (3);\nselect id from sales;\n",
    );
    let errors = text(output.stderr);
    assert!(errors.starts_with("The last save was unfinished, so it was removed"));
    let output = without_times(output.stdout);
    assert!(output.ends_with("  1\n  3\n2 rows\n"), "{output}");
}

#[test]
fn a_file_from_another_program_is_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let log = folder.path().join("changes.log");
    fs::write(&log, "2026-12-01 server started\n").unwrap();

    let output = type_in(folder.path(), "tables\n");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(fs::read(&log).unwrap(), b"2026-12-01 server started\n");
}
