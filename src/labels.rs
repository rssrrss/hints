//! Short labels for hint targets.

pub const LINKS: &str = "asdfghjklqwertyuiop";

/// `count` labels of one fixed length (1, 2 or 3 letters), so none is a prefix of another.
pub fn make(count: usize, alphabet: &str) -> Vec<String> {
    let letters: Vec<char> = alphabet.chars().collect();
    let n = letters.len();
    let len = if count <= n {
        1
    } else if count <= n * n {
        2
    } else {
        3
    };
    (0..count)
        .map(|mut i| {
            // the i-th word of the given length in lexicographic order, like itertools.product
            let mut word = vec![' '; len];
            for slot in (0..len).rev() {
                word[slot] = letters[i % n];
                i /= n;
            }
            word.into_iter().collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn lengths() {
        let n = LINKS.chars().count();
        for (count, len) in [(1, 1), (n, 1), (n + 1, 2), (n * n, 2), (n * n + 1, 3)] {
            let labels = make(count, LINKS);
            assert_eq!(labels.len(), count);
            assert!(labels.iter().all(|l| l.chars().count() == len), "{count}");
        }
    }

    #[test]
    fn unique_and_prefix_free() {
        let labels = make(300, LINKS);
        assert_eq!(labels.iter().collect::<HashSet<_>>().len(), 300);
        for a in &labels {
            for b in &labels {
                assert!(a == b || !b.starts_with(a.as_str()), "{a} prefixes {b}");
            }
        }
    }

    #[test]
    fn order_matches_a_nested_loop() {
        assert_eq!(&make(21, LINKS)[..3], ["aa", "as", "ad"]);
        assert_eq!(make(21, LINKS)[19], "sa");
        assert_eq!(&make(3, LINKS), &["a", "s", "d"]);
    }
}
