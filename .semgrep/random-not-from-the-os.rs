fn token() -> u64 {
    // ruleid: random-not-from-the-os
    let guessable: u64 = rand::random();
    // ruleid: random-not-from-the-os
    let seeded = rand::rngs::StdRng::seed_from_u64(42);
    // ok: random-not-from-the-os
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).ok();
    u64::from_le_bytes(bytes)
}
