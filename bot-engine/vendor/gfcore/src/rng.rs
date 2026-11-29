//! CPython-compatible integer-seeded MT19937 and the draws used by our engine.
//! See THIRD_PARTY_NOTICES.md for the original MT algorithm's license.

#[derive(Clone)]
pub struct Rng {
    words: [u32; 624],
    index: usize,
}

impl Rng {
    pub fn seeded(seed: u64) -> Self {
        let mut r = Self {
            words: [0; 624],
            index: 624,
        };
        r.words[0] = 19650218;
        for i in 1..624 {
            r.words[i] = 1812433253u32
                .wrapping_mul(r.words[i - 1] ^ (r.words[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        let keys = if seed > u32::MAX as u64 {
            vec![seed as u32, (seed >> 32) as u32]
        } else {
            vec![seed as u32]
        };
        let (mut i, mut j) = (1, 0);
        for _ in 0..624 {
            r.words[i] = (r.words[i]
                ^ (r.words[i - 1] ^ (r.words[i - 1] >> 30)).wrapping_mul(1664525))
            .wrapping_add(keys[j])
            .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i == 624 {
                r.words[0] = r.words[623];
                i = 1;
            }
            if j == keys.len() {
                j = 0;
            }
        }
        for _ in 0..623 {
            r.words[i] = (r.words[i]
                ^ (r.words[i - 1] ^ (r.words[i - 1] >> 30)).wrapping_mul(1566083941))
            .wrapping_sub(i as u32);
            i += 1;
            if i == 624 {
                r.words[0] = r.words[623];
                i = 1;
            }
        }
        r.words[0] = 0x80000000;
        r
    }
    fn word(&mut self) -> u32 {
        if self.index == 624 {
            for i in 0..624 {
                let y = (self.words[i] & 0x80000000) | (self.words[(i + 1) % 624] & 0x7fffffff);
                self.words[i] = self.words[(i + 397) % 624]
                    ^ (y >> 1)
                    ^ if y & 1 != 0 { 0x9908b0df } else { 0 };
            }
            self.index = 0;
        }
        let mut y = self.words[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c5680;
        y ^= (y << 15) & 0xefc60000;
        y ^= y >> 18;
        y
    }
    pub fn random(&mut self) -> f64 {
        let a = self.word() >> 5;
        let b = self.word() >> 6;
        (a as f64 * 67108864.0 + b as f64) / 9007199254740992.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        assert!(n > 0 && n <= u32::MAX as usize);
        let bits = usize::BITS - n.leading_zeros();
        loop {
            let v = (self.word() >> (32 - bits)) as usize;
            if v < n {
                return v;
            }
        }
    }
    pub fn sample3(&mut self, values: &[usize]) -> Vec<usize> {
        self.sample_small(values, 3)
    }
    /// CPython random.sample pool/set algorithm for sample sizes at most 3.
    /// Its crossover is 21 for both existing sample3 and Apocalypse sample2.
    pub fn sample_small(&mut self, values: &[usize], count: usize) -> Vec<usize> {
        assert!(count <= 3);
        let n = values.len();
        let k = n.min(count);
        let mut out = vec![];
        if n <= 21 {
            let mut pool = values.to_vec();
            for i in 0..k {
                let j = self.below(n - i);
                out.push(pool[j]);
                pool[j] = pool[n - i - 1];
            }
        } else {
            while out.len() < k {
                let v = values[self.below(n)];
                if !out.contains(&v) {
                    out.push(v);
                }
            }
        }
        out
    }
}
