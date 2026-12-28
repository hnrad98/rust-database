//! The number of cores may change how long an answer takes, but never the answer.

use rust_database::database::{Answer, Database};
use rust_database::disk::RealFolder;
use rust_database::statement;
use rust_database::value::Value;

const QUESTIONS: [&str; 6] = [
    "select * from sales where price < 5",
    "select id from sales where item = 'item 7' limit 5",
    "select price, id from sales order by price desc limit 100",
    "select item, count(*), sum(price), max(day) from sales group by item",
    "select day, item, min(id), avg(price) from sales group by day, item",
    "select item, count(*) from sales group by item order by count(*) limit 30",
];

#[test]
fn the_number_of_cores_changes_no_answer() {
    let folder = tempfile::tempdir().unwrap();
    let mut random = fastrand::Rng::with_seed(1);
    let mut database = Database::open(Box::new(RealFolder::open(folder.path()).unwrap())).unwrap();
    run(
        &mut database,
        "create table sales (id int, item text, price decimal(10,2), day int)",
    );
    for file in 0..20 {
        let mut rows = String::new();
        for row in 0..500 {
            let id = file * 500 + row;
            let (item, day) = (random.u32(0..300), random.u32(1..=7));
            let (euros, cents) = (random.u32(0..20), random.u32(0..100));
            rows += &format!("{id},item {item},{euros}.{cents:02},{day}\n");
        }
        let path = folder.path().join("sales.csv");
        std::fs::write(&path, rows).unwrap();
        run(
            &mut database,
            &format!("copy sales from '{}'", path.display()),
        );
    }
    drop(database);

    let answers = |cores| {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(cores);
        pool.build().unwrap().install(|| {
            let folder = RealFolder::open(folder.path()).unwrap();
            let mut database = Database::open(Box::new(folder)).unwrap();
            QUESTIONS.map(|question| run(&mut database, question))
        })
    };
    let one = answers(1);
    assert!(one.iter().all(|rows| !rows.is_empty()));
    for cores in [2, 8] {
        assert_eq!(answers(cores), one, "{cores} cores");
    }
}

fn run(database: &mut Database, sql: &str) -> Vec<Vec<Value>> {
    match database.run(&statement::read(sql).unwrap()[0]).unwrap() {
        Answer::Rows { rows, .. } => rows,
        _ => Vec::new(),
    }
}
