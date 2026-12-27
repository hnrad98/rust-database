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

#[test]
fn creates_fills_and_prints_a_table() {
    let folder = tempfile::tempdir().unwrap();
    let output = type_in(
        folder.path(),
        r#"create sales id:int item:text price:decimal(10,2) sold:date
add sales 1,apple,2.5,2026-12-01
add sales 2,"pear, green",-10.25,
add sales 13,,1200,2026-12-03
show sales
tables
"#,
    );

    let expected = "\
Created table sales
Added 1 row to sales
Added 1 row to sales
Added 1 row to sales
 id  item           price  sold
--------------------------------------
  1  apple           2.50  2026-12-01
  2  pear, green   -10.25  NULL
 13  NULL         1200.00  2026-12-03
3 rows
 table  rows
-------------
 sales     3
1 table
";
    assert_eq!(String::from_utf8(output.stdout).unwrap(), expected);
    assert!(output.stderr.is_empty());
    assert!(output.status.success());
}

#[test]
fn a_refused_line_changes_nothing_and_the_next_one_still_runs() {
    let folder = tempfile::tempdir().unwrap();
    let output = type_in(
        folder.path(),
        "\
create sales id:int price:decimal(10,2)
create sales id:int
add sales 1,2.505
add sales 1
add sale 1,2.50
drop sales
show sales
",
    );

    let errors = "\
There is already a table \"sales\"
Column price in table sales takes decimal(10,2), not \"2.505\"
Wrong number of values for table sales: expected 2, found 1
No table \"sale\"
No command \"drop\". Type help to see them all
";
    assert_eq!(String::from_utf8(output.stderr).unwrap(), errors);
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .ends_with("0 rows\n")
    );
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
fn everything_is_still_there_the_next_time() {
    let folder = tempfile::tempdir().unwrap();
    let shop = folder.path().join("shop");
    let first = type_in(
        &shop,
        "create sales id:int item:text price:decimal(10,2) sold:date\nadd sales 1,,2.50,2026-12-01\nshow sales\n",
    );
    let second = type_in(&shop, "show sales\n");

    let first = String::from_utf8(first.stdout).unwrap();
    let second = String::from_utf8(second.stdout).unwrap();
    assert!(second.contains("1  NULL   2.50  2026-12-01"), "{second}");
    assert!(first.ends_with(&second));
}

#[test]
fn an_unfinished_save_is_removed_and_reported() {
    let folder = tempfile::tempdir().unwrap();
    type_in(
        folder.path(),
        "create sales id:int\nadd sales 1\nadd sales 2\n",
    );
    let log = folder.path().join("changes.log");
    let bytes = fs::read(&log).unwrap();
    fs::write(&log, &bytes[..bytes.len() - 5]).unwrap();

    let output = type_in(folder.path(), "add sales 3\nshow sales\n");
    let errors = String::from_utf8(output.stderr).unwrap();
    assert!(errors.starts_with("The last save was unfinished, so it was removed"));
    let output = String::from_utf8(output.stdout).unwrap();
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
