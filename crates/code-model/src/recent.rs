//! What was read of something that stands still, for as long as there is room for it.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::mem;

/// Values by what they were asked for, up to a weight.
///
/// When there is no room for another one, those go that nobody asked for since it was half full.
/// What is asked for all the time stays. It is for one thread.
#[derive(Debug)]
pub struct Recent<K, V> {
    /// The most that both halves weigh together.
    most: usize,
    weigh: fn(&V) -> usize,
    halves: RefCell<Halves<K, V>>,
}

#[derive(Debug)]
struct Halves<K, V> {
    /// What was asked for since the other half was filled.
    young: BTreeMap<K, V>,
    /// What the young ones weigh.
    weight: usize,
    old: BTreeMap<K, V>,
}

impl<K: Ord, V: Clone> Recent<K, V> {
    /// Room for values that weigh so much together. A single one that is heavier than half of it is
    /// kept all the same, until the next one comes.
    pub const fn new(most: usize, weigh: fn(&V) -> usize) -> Self {
        Self {
            most,
            weigh,
            halves: RefCell::new(Halves {
                young: BTreeMap::new(),
                weight: 0,
                old: BTreeMap::new(),
            }),
        }
    }

    /// The value of a key, which is read when it is not here.
    ///
    /// # Errors
    /// Those of reading it. Nothing is kept then.
    pub fn or_read<E>(&self, key: K, read: impl FnOnce() -> Result<V, E>) -> Result<V, E> {
        if let Some(known) = self.get(&key) {
            return Ok(known);
        }
        let value = read()?;
        self.put(key, value.clone());
        Ok(value)
    }

    fn get(&self, key: &K) -> Option<V> {
        let mut halves = self.halves.borrow_mut();
        if let Some(known) = halves.young.get(key) {
            return Some(known.clone());
        }
        let (key, value) = halves.old.remove_entry(key)?;
        drop(halves);
        self.put(key, value.clone());
        Some(value)
    }

    fn put(&self, key: K, value: V) {
        let weight = (self.weigh)(&value);
        let mut halves = self.halves.borrow_mut();
        if halves.weight.saturating_add(weight) > self.most / 2 {
            halves.old = mem::take(&mut halves.young);
            halves.weight = 0;
        }
        halves.weight = halves.weight.saturating_add(weight);
        halves.young.insert(key, value);
    }
}
