//! The JavaScript run inside the page, kept as plain .js files next to the sources.

const PRE: &str = include_str!("../js/pre.js");

/// Expression that lists the targets of one kind (links, blocks, words, scroll) in the visible tab.
pub fn scan(kind: &str) -> String {
    let body = match kind {
        "links" => include_str!("../js/links.js"),
        "blocks" => include_str!("../js/blocks.js"),
        "words" => include_str!("../js/words.js"),
        "scroll" => include_str!("../js/scroll.js"),
        other => panic!("no page script for {other}"),
    };
    format!("(() => {{{PRE}{body}}})()")
}

/// A script with {{placeholders}} filled in.
pub fn render(name: &str, values: &[(&str, String)]) -> String {
    let mut s = match name {
        "copy_range" => include_str!("../js/copy_range.js"),
        "safe_point" => include_str!("../js/safe_point.js"),
        "scroll_focus" => include_str!("../js/scroll_focus.js"),
        "calib_install" => include_str!("../js/calib_install.js"),
        "calib_read" => include_str!("../js/calib_read.js"),
        other => panic!("no page script for {other}"),
    }
    .to_string();
    for (key, value) in values {
        s = s.replace(&format!("{{{{{key}}}}}"), value);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_are_self_contained_expressions() {
        for kind in ["links", "blocks", "words", "scroll"] {
            let s = scan(kind);
            assert!(s.starts_with("(() => {") && s.ends_with("})()"), "{kind}");
        }
    }

    #[test]
    fn placeholders_are_filled() {
        let s = render("copy_range", &[("a", "3".into()), ("b", "7".into())]);
        assert!(s.contains("a = w[3], b = w[7]"));
        assert!(!s.contains("{{"));
    }
}
