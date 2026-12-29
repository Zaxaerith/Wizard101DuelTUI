// SPDX-License-Identifier: GPL-3.0-only

pub const MAX_PIPS: u8 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipPool {
    pub white: u8,
    pub power: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PipSpend {
    pub white: u8,
    pub power: u8,
}

impl PipPool {
    pub fn grant_power_pip(&mut self) {
        if self.total() < MAX_PIPS {
            self.power += 1;
        } else if self.white > 0 {
            self.white -= 1;
            self.power += 1;
        }
    }

    pub const fn total(self) -> u8 {
        self.white + self.power
    }
}

pub const fn effective_pips(pool: PipPool, same_school: bool) -> u8 {
    if same_school {
        pool.white + pool.power * 2
    } else {
        pool.total()
    }
}

pub fn spend_pips(pool: &mut PipPool, cost: u8, same_school: bool) -> Option<PipSpend> {
    if effective_pips(*pool, same_school) < cost {
        return None;
    }
    let before = *pool;
    if same_school {
        if pool.white == 0 {
            pool.power -= cost.div_ceil(2);
        } else {
            let white_used = (cost % 2).min(pool.white);
            pool.white -= white_used;
            let remaining = cost - white_used;
            let power_used = (remaining / 2).min(pool.power);
            pool.power -= power_used;
            let residual = remaining - power_used * 2;
            pool.white -= residual;
        }
    } else {
        let white_used = cost.min(pool.white);
        pool.white -= white_used;
        let remaining = cost - white_used;
        pool.power -= remaining;
    }
    Some(PipSpend {
        white: before.white - pool.white,
        power: before.power - pool.power,
    })
}

pub fn spend_all_pips(pool: &mut PipPool) -> Option<PipSpend> {
    if pool.total() == 0 {
        return None;
    }
    let spent = PipSpend {
        white: pool.white,
        power: pool.power,
    };
    *pool = PipPool { white: 0, power: 0 };
    Some(spent)
}

pub const fn can_cast_x(pool: PipPool) -> bool {
    pool.total() > 0
}
