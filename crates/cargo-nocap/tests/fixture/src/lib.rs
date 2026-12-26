//! Laws whose verdicts are known. `cli.rs` runs `cargo nocap test` on them.
#![cfg(test)]

use nocap::law;

#[cfg(feature = "good")]
mod good {
    use super::law;

    #[law]
    fn max_is_an_upper_bound(a: u64, b: u64) -> bool {
        a.max(b) >= a
    }

    #[law(when(!list.is_empty()))]
    fn sorting_keeps_the_length(mut list: Vec<u8>) -> bool {
        let before = list.len();
        list.sort();
        list.len() == before
    }

    #[law]
    fn types_with_commas_and_arrows(
        pair: (Option<i64>, Result2<bool, char>),
        f: Always<fn(u8) -> u8>,
    ) -> bool {
        let _ = pair;
        (f.0)(1) == 1
    }

    type Result2<A, B> = (A, B);

    #[derive(Debug)]
    struct Always<T>(T);

    impl nocap::Value for Always<fn(u8) -> u8> {
        fn draw(_: &mut nocap::Source) -> Self {
            Self(|x| x)
        }
    }

    #[test]
    fn an_ordinary_test_is_not_a_law() {}
}

#[cfg(feature = "bad")]
mod bad {
    use super::law;

    #[law]
    fn sums_are_small(list: Vec<u32>) -> bool {
        list.iter().map(|&x| u64::from(x)).sum::<u64>() < 1000
    }

    #[law]
    fn addition_fits(a: u8, b: u8) -> bool {
        a + b >= a
    }

    #[derive(Debug)]
    struct Unmade;

    impl nocap::Value for Unmade {
        fn draw(source: &mut nocap::Source) -> Self {
            assert!(source.up_to(9) < 5, "too high");
            Self
        }
    }

    #[law]
    fn values_cannot_be_made(_a: Unmade) -> bool {
        true
    }

    #[law(when(a != a))]
    fn never_applies(a: u8) -> bool {
        a == 0
    }
}

#[cfg(feature = "abort")]
mod abort {
    use super::law;

    #[law]
    fn ends_the_process(a: u8) -> bool {
        if a > 0 {
            std::process::abort();
        }
        true
    }
}
