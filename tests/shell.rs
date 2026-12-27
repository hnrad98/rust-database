use std::io::Write;
use std::process::{Command, Output, Stdio};

/// Starts the real program, types the lines into it and waits for it to end.
fn type_in(lines: &str) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_rust-database"))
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
    let output = type_in(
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
    let output = type_in(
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
    let output = type_in("quit\ntables\n");
    assert!(output.stdout.is_empty());
    assert!(output.status.success());
}
