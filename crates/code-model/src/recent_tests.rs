use std::cell::Cell;

use super::recent::Recent;

/// What was asked for of a memory of numbers that weigh as much as they are, and which had to be read.
struct Asked {
    memory: Recent<usize, usize>,
    read: Cell<usize>,
}

impl Asked {
    fn with_room_for(most: usize) -> Self {
        Self {
            memory: Recent::new(most, |weight| *weight),
            read: Cell::new(0),
        }
    }

    /// Whether the value of a key had to be read.
    fn is_read(&self, key: usize, weight: usize) -> bool {
        let before = self.read.get();
        let value = self.memory.or_read(key, || {
            self.read.set(before + 1);
            Ok::<_, ()>(weight)
        });
        assert_eq!(value, Ok(weight));
        self.read.get() > before
    }
}

#[test]
fn what_is_asked_for_all_the_time_stays_when_the_memory_is_full() {
    let asked = Asked::with_room_for(20);
    assert!(asked.is_read(0, 1));
    for key in 1..100 {
        assert!(asked.is_read(key, 1), "{key}");
        assert!(!asked.is_read(0, 1), "{key}");
    }
}

#[test]
fn a_memory_holds_no_more_than_it_has_room_for() {
    let asked = Asked::with_room_for(20);
    for key in 0..30 {
        asked.is_read(key, 4);
    }
    // Looking for the youngest first lets none of the others go before it was looked for.
    let held = (0..30).rev().filter(|key| !asked.is_read(*key, 4)).count();
    assert!((2..=5).contains(&held), "{held}");
}
