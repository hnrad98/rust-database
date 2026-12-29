//! A disk in memory that forgets, the way a real one does when the power goes out.

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};

use rust_database::folder::{DiskFile, Folder};

const SECTOR: usize = 512;

/// The database owns one of these, and the test keeps another to the same disk.
#[derive(Clone)]
pub struct PretendDisk(Arc<Mutex<State>>);

struct State {
    /// The files have a number, because their names can change.
    files: Vec<File>,
    names: BTreeMap<String, usize>,
    synced_names: BTreeMap<String, usize>,
    /// What happened to the names since the last sync.
    name_changes: Vec<NameChange>,
    /// The power goes out after this many steps.
    steps_left: usize,
    random: fastrand::Rng,
}

/// Keeps apart what is written and what is synced.
#[derive(Default)]
struct File {
    written: Vec<u8>,
    synced: Vec<u8>,
}

#[derive(Clone)]
enum NameChange {
    Add(String, usize),
    Remove(String),
    Rename {
        from: String,
        to: String,
        file: usize,
    },
}

impl PretendDisk {
    pub fn new(seed: u64) -> PretendDisk {
        PretendDisk(Arc::new(Mutex::new(State {
            files: Vec::new(),
            names: BTreeMap::new(),
            synced_names: BTreeMap::new(),
            name_changes: Vec::new(),
            steps_left: usize::MAX,
            random: fastrand::Rng::with_seed(seed),
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    pub fn cut_power_after(&self, steps: usize) {
        self.state().steps_left = steps;
    }

    pub fn keep_power(&self) {
        self.state().steps_left = usize::MAX;
    }

    /// Everything that wasn't synced is kept, lost, or partly turned into nonsense.
    pub fn cut_power(&self) {
        let mut state = self.state();
        let State {
            files,
            names,
            synced_names,
            name_changes,
            random,
            ..
        } = &mut *state;

        *names = synced_names.clone();
        for change in name_changes.drain(..) {
            if random.bool() {
                change.apply(names);
            }
        }
        *synced_names = names.clone();
        for file in files {
            file.cut_power(random);
        }
        state.steps_left = usize::MAX;
    }

    pub fn length(&self, name: &str) -> usize {
        let state = self.state();
        state.files[state.names[name]].written.len()
    }

    pub fn flip_bit(&self, name: &str, position: usize) {
        let mut state = self.state();
        let file = state.names[name];
        let bit = state.random.u8(0..8);
        state.files[file].written[position] ^= 1 << bit;
    }

    pub fn lose(&self, name: &str) {
        self.state().names.remove(name);
    }
}

impl NameChange {
    fn apply(&self, names: &mut BTreeMap<String, usize>) {
        match self {
            NameChange::Add(name, file) => {
                names.insert(name.clone(), *file);
            }
            NameChange::Remove(name) => {
                names.remove(name);
            }
            NameChange::Rename { from, to, file } => {
                names.remove(from);
                names.insert(to.clone(), *file);
            }
        }
    }
}

impl File {
    fn cut_power(&mut self, random: &mut fastrand::Rng) {
        match random.u8(0..3) {
            0 => {}
            1 => self.written = self.synced.clone(),
            _ => self.damage_unsynced(random),
        }
        self.synced = self.written.clone();
    }

    /// One sector at a time.
    fn damage_unsynced(&mut self, random: &mut fastrand::Rng) {
        // There's nothing after the synced part if the file was made shorter.
        let mut position = self.synced.len().min(self.written.len());
        let end = random.usize(position..=self.written.len());
        self.written.truncate(end);
        while position < end {
            let next = ((position / SECTOR + 1) * SECTOR).min(end);
            match random.u8(0..3) {
                0 => {}
                1 => self.written[position..next].fill(0),
                _ => random.fill(&mut self.written[position..next]),
            }
            position = next;
        }
    }
}

impl State {
    fn step(&mut self) -> io::Result<()> {
        if self.steps_left == 0 {
            return Err(io::Error::other("the power is out"));
        }
        self.steps_left -= 1;
        Ok(())
    }

    fn find(&self, name: &str) -> io::Result<usize> {
        let missing = || io::Error::new(io::ErrorKind::NotFound, "no such file");
        self.names.get(name).copied().ok_or_else(missing)
    }

    fn change_names(&mut self, change: NameChange) {
        change.apply(&mut self.names);
        self.name_changes.push(change);
    }
}

impl Folder for PretendDisk {
    fn names(&self) -> io::Result<Vec<String>> {
        Ok(self.state().names.keys().cloned().collect())
    }

    fn open(&self, name: &str) -> io::Result<Box<dyn DiskFile>> {
        let file = self.state().find(name)?;
        let disk = self.clone();
        Ok(Box::new(OpenFile { disk, file }))
    }

    fn create(&self, name: &str) -> io::Result<Box<dyn DiskFile>> {
        let mut state = self.state();
        state.step()?;
        let file = match state.find(name) {
            Ok(file) => {
                state.files[file].written.clear();
                file
            }
            Err(_) => {
                state.files.push(File::default());
                let file = state.files.len() - 1;
                state.change_names(NameChange::Add(name.to_string(), file));
                file
            }
        };
        let disk = self.clone();
        Ok(Box::new(OpenFile { disk, file }))
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        let mut state = self.state();
        state.step()?;
        let file = state.find(from)?;
        state.change_names(NameChange::Rename {
            from: from.to_string(),
            to: to.to_string(),
            file,
        });
        Ok(())
    }

    fn remove(&self, name: &str) -> io::Result<()> {
        let mut state = self.state();
        state.step()?;
        state.find(name)?;
        state.change_names(NameChange::Remove(name.to_string()));
        Ok(())
    }

    fn sync(&self) -> io::Result<()> {
        let mut state = self.state();
        state.step()?;
        state.synced_names = state.names.clone();
        state.name_changes.clear();
        Ok(())
    }
}

struct OpenFile {
    disk: PretendDisk,
    file: usize,
}

impl DiskFile for OpenFile {
    fn read_all(&mut self) -> io::Result<Vec<u8>> {
        Ok(self.disk.state().files[self.file].written.clone())
    }

    fn read_part(&self, position: u64, length: usize) -> io::Result<Vec<u8>> {
        let state = self.disk.state();
        let start = position as usize;
        let part = state.files[self.file].written.get(start..start + length);
        part.map(<[u8]>::to_vec)
            .ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut state = self.disk.state();
        if state.steps_left == 0 {
            // The power went out halfway through writing.
            let part = state.random.usize(0..=bytes.len());
            state.files[self.file].written.extend(&bytes[..part]);
        }
        state.step()?;
        state.files[self.file].written.extend(bytes);
        Ok(())
    }

    fn sync(&mut self) -> io::Result<()> {
        let mut state = self.disk.state();
        state.step()?;
        let file = &mut state.files[self.file];
        file.synced = file.written.clone();
        Ok(())
    }

    fn truncate(&mut self, length: usize) -> io::Result<()> {
        let mut state = self.disk.state();
        state.step()?;
        state.files[self.file].written.truncate(length);
        Ok(())
    }
}
