use std::net::IpAddr;

/// Address family. Tracked separately because one link can be fast over native IPv6
/// and slow over translated IPv4.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family {
    V4,
    V6,
}

impl Family {
    pub const ALL: [Family; 2] = [Family::V4, Family::V6];

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn of(addr: &IpAddr) -> Family {
        match addr {
            IpAddr::V4(_) => Family::V4,
            IpAddr::V6(_) => Family::V6,
        }
    }
}

/// A per-family pair of values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PerFamily<T>(pub [T; 2]);

impl<T: Copy> PerFamily<T> {
    pub fn splat(v: T) -> Self {
        Self([v, v])
    }
}

impl<T> std::ops::Index<Family> for PerFamily<T> {
    type Output = T;
    fn index(&self, f: Family) -> &T {
        &self.0[f.idx()]
    }
}

impl<T> std::ops::IndexMut<Family> for PerFamily<T> {
    fn index_mut(&mut self, f: Family) -> &mut T {
        &mut self.0[f.idx()]
    }
}
