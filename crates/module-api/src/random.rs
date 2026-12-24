/// Reproducible random numbers. Each tick starts a new stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RandomV1(u64);

impl RandomV1 {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The SplitMix64 generator.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    /// A whole number from 0 up to, but not including, `end`. Returns 0 for an
    /// empty range.
    pub fn below(&mut self, end: u32) -> u32 {
        ((u128::from(self.next_u64()) * u128::from(end)) >> 64) as u32
    }

    /// A number from 0 up to, but not including, 1.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1_u64 << 53) as f64
    }
}
