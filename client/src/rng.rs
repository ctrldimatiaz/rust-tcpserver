use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    Get,
    Set,
    Delete,
}

// Minimal xorshift64* PRNG so command/key selection doesn't need an external `rand`
// dependency just for picking a weighted command and a synthetic key per request.
pub struct SimpleRng(u64);

impl SimpleRng {
    pub fn seeded(salt: u64) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1);

        Self((nanos ^ salt.wrapping_mul(0x9E3779B97F4A7C15)).max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    pub fn gen_range(&mut self, upper: u32) -> u32 {
        (self.next_u64() % upper as u64) as u32
    }
}

pub struct WeightedCommands {
    entries: Vec<(CommandKind, u32)>,
    total: u32,
}

impl WeightedCommands {
    pub fn new(entries: Vec<(CommandKind, u32)>) -> Self {
        let total = entries.iter().map(|(_, weight)| weight).sum();
        Self { entries, total }
    }

    pub fn pick(&self, rng: &mut SimpleRng) -> CommandKind {
        let mut roll = rng.gen_range(self.total);

        for (kind, weight) in &self.entries {
            if roll < *weight {
                return *kind;
            }
            roll -= *weight;
        }

        // Unreachable: roll is always < total, the sum of all weights.
        self.entries[0].0
    }
}
