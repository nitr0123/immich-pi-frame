use crate::immich::Asset;
use crate::rng::Rng;

#[derive(Debug, Clone)]
pub struct Item {
    pub asset: Asset,
    /// Index into the client list, so thumbnails are fetched with the key that
    /// can actually see the asset.
    pub key_idx: usize,
}

/// Shuffled deck that plays every item once before reshuffling, so nothing
/// repeats within a cycle.
pub struct Pool {
    deck: Vec<Item>,
    pos: usize,
    rng: Rng,
}

impl Pool {
    pub fn new(items: Vec<Item>, rng: Rng) -> Self {
        let mut pool = Pool {
            deck: Vec::new(),
            pos: 0,
            rng,
        };
        pool.set_items(items);
        pool
    }

    pub fn set_items(&mut self, mut items: Vec<Item>) {
        self.rng.shuffle(&mut items);
        self.deck = items;
        self.pos = 0;
    }

    pub fn len(&self) -> usize {
        self.deck.len()
    }

    pub fn is_empty(&self) -> bool {
        self.deck.is_empty()
    }

    pub fn next(&mut self) -> Option<&Item> {
        if self.deck.is_empty() {
            return None;
        }
        if self.pos >= self.deck.len() {
            self.rng.shuffle(&mut self.deck);
            self.pos = 0;
        }
        let i = self.pos;
        self.pos += 1;
        Some(&self.deck[i])
    }
}

/// Remove duplicate asset ids, keeping the first occurrence (i.e. the lowest
/// key index wins).
pub fn dedupe(items: Vec<Item>) -> Vec<Item> {
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        if seen.insert(it.asset.id.clone()) {
            out.push(it);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str) -> Item {
        Item {
            asset: Asset {
                id: id.to_string(),
                ..Default::default()
            },
            key_idx: 0,
        }
    }

    #[test]
    fn covers_all_without_repeats_in_a_cycle() {
        let items = (0..5).map(|i| item(&format!("id{i}"))).collect();
        let mut pool = Pool::new(items, Rng::new(123));
        let mut seen = std::collections::HashSet::new();
        for _ in 0..5 {
            let it = pool.next().unwrap();
            assert!(seen.insert(it.asset.id.clone()), "repeat within cycle");
        }
        assert_eq!(seen.len(), 5);
        assert!(pool.next().is_some());
    }

    #[test]
    fn empty_pool() {
        let mut pool = Pool::new(Vec::new(), Rng::new(1));
        assert!(pool.is_empty());
        assert!(pool.next().is_none());
    }

    #[test]
    fn dedupe_keeps_first() {
        let items = vec![
            Item {
                asset: Asset {
                    id: "a".into(),
                    ..Default::default()
                },
                key_idx: 0,
            },
            Item {
                asset: Asset {
                    id: "a".into(),
                    ..Default::default()
                },
                key_idx: 1,
            },
            item("b"),
        ];
        let out = dedupe(items);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].key_idx, 0);
    }
}
