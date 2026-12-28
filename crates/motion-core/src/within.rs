//! Tenir une valeur entre deux bornes, sans jamais s'arrêter si elles se croisent.

/// Comme `clamp`, mais des bornes à l'envers ne sont pas une erreur : la plus basse l'emporte.
/// Une étiquette plus large que sa place, un clip plus court que son animation : cela arrive, et ne doit rien fermer.
pub trait Within: Sized {
    fn within(self, lo: Self, hi: Self) -> Self;
}

macro_rules! within {
    ($($t:ty),*) => { $(impl Within for $t {
        #[inline]
        fn within(self, lo: $t, hi: $t) -> $t {
            self.min(hi).max(lo)
        }
    })* };
}
within!(f32, f64, u8, u16, u32, u64, i32, i64, usize, isize);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossed_bounds_are_not_an_error() {
        assert_eq!((5.0f32.within(0.0, 3.0), (-1i64).within(0, 3), 2usize.within(0, 3)), (3.0, 0, 2));
        assert_eq!((5.0f64.within(4.0, 1.0), 0u32.within(4, 1)), (4.0, 4));
        assert_eq!(1.0f64.within(0.1f32 as f64, 0.1), 0.1f32 as f64);
    }
}
