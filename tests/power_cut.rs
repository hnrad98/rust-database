//! Cuts the power on a pretend disk, and checks what's left.

use std::cell::RefCell;
use std::io;
use std::rc::Rc;

use rust_database::database::Database;
use rust_database::disk::Disk;
use rust_database::error::Error;
use rust_database::statement;
use rust_database::value::Value;

const CREATE: &str = "CREATE TABLE sales (id INT, item TEXT)";
const SECTOR: usize = 512;

/// Keeps apart what is written and what is synced. After a power cut, everything that
/// wasn't synced is kept, lost, or partly turned into nonsense, one sector at a time.
struct PretendDisk {
    written: Vec<u8>,
    synced: Vec<u8>,
    /// The power goes out after this many steps.
    steps_left: usize,
    random: fastrand::Rng,
}

impl PretendDisk {
    fn new(seed: u64) -> PretendDisk {
        PretendDisk {
            written: Vec::new(),
            synced: Vec::new(),
            steps_left: usize::MAX,
            random: fastrand::Rng::with_seed(seed),
        }
    }

    fn step(&mut self) -> io::Result<()> {
        if self.steps_left == 0 {
            return Err(io::Error::other("the power is out"));
        }
        self.steps_left -= 1;
        Ok(())
    }

    fn cut_power(&mut self) {
        match self.random.u8(0..3) {
            0 => {}
            1 => self.written = self.synced.clone(),
            _ => self.damage_unsynced(),
        }
        self.synced = self.written.clone();
        self.steps_left = usize::MAX;
    }

    fn damage_unsynced(&mut self) {
        // There's nothing after the synced part if the file was made shorter.
        let mut position = self.synced.len().min(self.written.len());
        let end = self.random.usize(position..=self.written.len());
        self.written.truncate(end);
        while position < end {
            let next = ((position / SECTOR + 1) * SECTOR).min(end);
            match self.random.u8(0..3) {
                0 => {}
                1 => self.written[position..next].fill(0),
                _ => self.random.fill(&mut self.written[position..next]),
            }
            position = next;
        }
    }
}

/// The database owns one of these, and the test keeps another to the same disk.
#[derive(Clone)]
struct SharedDisk(Rc<RefCell<PretendDisk>>);

impl Disk for SharedDisk {
    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        Ok(self.0.borrow().written.clone())
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut disk = self.0.borrow_mut();
        if disk.steps_left == 0 {
            // The power went out halfway through writing.
            let part = disk.random.usize(0..=bytes.len());
            disk.written.extend(&bytes[..part]);
        }
        disk.step()?;
        disk.written.extend(bytes);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        let mut disk = self.0.borrow_mut();
        disk.step()?;
        disk.synced = disk.written.clone();
        Ok(())
    }

    fn truncate(&mut self, length: usize) -> io::Result<()> {
        let mut disk = self.0.borrow_mut();
        disk.step()?;
        disk.written.truncate(length);
        Ok(())
    }
}

fn open(disk: &SharedDisk) -> Result<Database, Error> {
    Database::open(Box::new(disk.clone()))
}

fn run(database: &mut Database, sql: &str) -> Result<(), Error> {
    database.run(&statement::read(sql)?[0])?;
    Ok(())
}

fn add(database: &mut Database, id: usize, random: &mut fastrand::Rng) -> Result<(), Error> {
    let item = "x".repeat(random.usize(0..700));
    run(
        database,
        &format!("INSERT INTO sales VALUES ({id}, '{item}')"),
    )
}

/// Checks that the rows are 0, 1, 2 and so on, so none is missing or doubled.
fn count_rows(database: &Database) -> usize {
    let rows = database.table("sales").unwrap().rows();
    for (position, row) in rows.iter().enumerate() {
        assert_eq!(row[0], Value::Int(position as i64));
    }
    rows.len()
}

#[test]
fn no_confirmed_row_is_lost_in_10_000_power_cuts() {
    let mut random = fastrand::Rng::with_seed(1);
    let mut removed = 0;
    let mut unconfirmed = 0;
    for seed in 0..1000 {
        let disk = SharedDisk(Rc::new(RefCell::new(PretendDisk::new(seed))));
        let mut created = false;
        let mut rows = 0;

        for _ in 0..10 {
            disk.0.borrow_mut().steps_left = random.usize(0..16);
            let mut confirmed = rows;
            if let Ok(mut database) = open(&disk) {
                if !created {
                    created = run(&mut database, CREATE).is_ok();
                }
                while created && add(&mut database, confirmed, &mut random).is_ok() {
                    confirmed += 1;
                }
            }
            // Sometimes only the program dies. Then what it left behind is shown to the
            // user first, and may not disappear after that.
            disk.0.borrow_mut().steps_left = usize::MAX;
            if created && random.bool() {
                confirmed = count_rows(&open(&disk).unwrap());
            }
            disk.0.borrow_mut().cut_power();

            let database = open(&disk).expect("a power cut isn't damage");
            removed += (database.removed() > 0) as usize;
            if !created {
                created = database.table("sales").is_ok();
                continue;
            }
            rows = count_rows(&database);
            assert!(rows >= confirmed, "{confirmed} confirmed, {rows} found");
            assert!(rows <= confirmed + 1, "{confirmed} confirmed, {rows} found");
            unconfirmed += rows - confirmed;
        }
    }
    println!("{removed} unfinished saves removed, {unconfirmed} rows saved but not confirmed");
    assert!(removed > 1000);
    assert!(unconfirmed > 100);
}

#[test]
fn one_wrong_bit_in_older_saves_is_always_reported() {
    let mut random = fastrand::Rng::with_seed(2);
    for seed in 0..2000 {
        let disk = SharedDisk(Rc::new(RefCell::new(PretendDisk::new(seed))));
        let mut database = open(&disk).unwrap();
        run(&mut database, CREATE).unwrap();
        for id in 0..5 {
            add(&mut database, id, &mut random).unwrap();
        }
        let older = disk.0.borrow().written.len();
        add(&mut database, 5, &mut random).unwrap();

        let position = random.usize(0..older);
        disk.0.borrow_mut().written[position] ^= 1 << random.u8(0..8);
        let error = open(&disk).err();
        assert!(matches!(error, Some(Error::Damaged(_) | Error::NotALog)));
    }
}

#[test]
fn after_a_failed_save_nothing_more_is_saved() {
    let mut random = fastrand::Rng::with_seed(3);
    let disk = SharedDisk(Rc::new(RefCell::new(PretendDisk::new(3))));
    let mut database = open(&disk).unwrap();
    run(&mut database, CREATE).unwrap();
    add(&mut database, 0, &mut random).unwrap();

    disk.0.borrow_mut().steps_left = 0;
    assert!(add(&mut database, 1, &mut random).is_err());
    disk.0.borrow_mut().steps_left = usize::MAX;
    let error = add(&mut database, 1, &mut random).unwrap_err();
    assert_eq!(error, Error::SaveFailedBefore);
    assert_eq!(count_rows(&database), 1);

    let mut database = open(&disk).unwrap();
    add(&mut database, 1, &mut random).unwrap();
    assert_eq!(count_rows(&open(&disk).unwrap()), 2);
}
