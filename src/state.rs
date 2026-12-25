//! The state of one hints session and what each key does. No Wayland in here, so it can be tested.

use crate::actions::Actions;
use crate::labels;

pub const COLS: &str = "asdfghjklqwert";
pub const ROWS: &str = "uiopzxcv";
pub const SUB: [&str; 3] = ["qwe", "asd", "zxc"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Links,
    Blocks,
    Words,
    Scroll,
    Grid,
}

impl Mode {
    /// The name of the page script for this mode.
    pub fn script(self) -> &'static str {
        match self {
            Mode::Links => "links",
            Mode::Blocks => "blocks",
            Mode::Words => "words",
            Mode::Scroll => "scroll",
            Mode::Grid => "grid",
        }
    }
}

/// A rectangle (x, y, w, h) on the monitor, with the text behind it where the scan knows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub rect: [f64; 4],
    pub text: Option<String>,
}

/// Where targets come from (a browser tab, or text read from the screen) and what picking one needs from it.
pub trait Source {
    /// Text from word `a` to word `b` of the last words scan.
    fn copy_range(&mut self, a: usize, b: usize) -> Result<String, String>;
    /// Make scroll section `i` the one scrolling acts on.
    fn select_section(&mut self, i: usize) -> Result<(), String>;
    fn close(&mut self) {}
}

pub type Found = (Box<dyn Source>, Vec<Item>);
pub type Scan<'a> = Box<dyn FnMut(Mode) -> Option<Found> + 'a>;

/// The mode has no targets and no fallback (scroll mode on a page with nothing to scroll).
#[derive(Debug, PartialEq)]
pub struct NothingToDo;

#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    pub label: String,
    pub rect: [f64; 4],
}

pub struct State<'a> {
    pub w: f64,
    pub h: f64,
    pub mode: Mode,
    pub targets: Option<Vec<Target>>,
    pub texts: Vec<String>,
    pub typed: String,
    /// Words mode: index of the first picked word.
    pub start: Option<usize>,
    /// Grid mode.
    pub rect: [f64; 4],
    pub refine: bool,
    scan: Scan<'a>,
    act: Box<dyn Actions + 'a>,
    page: Option<Box<dyn Source>>,
}

impl<'a> State<'a> {
    pub fn new(
        mode: Mode,
        size: (f64, f64),
        scan: Scan<'a>,
        act: Box<dyn Actions + 'a>,
    ) -> Result<State<'a>, NothingToDo> {
        let mut st = State {
            w: size.0,
            h: size.1,
            mode,
            targets: None,
            texts: vec![],
            typed: String::new(),
            start: None,
            rect: [0.0, 0.0, size.0, size.1],
            refine: false,
            scan,
            act,
            page: None,
        };
        if mode != Mode::Grid {
            st.load(mode)?;
        }
        Ok(st)
    }

    pub fn close(&mut self) {
        if let Some(p) = self.page.as_mut() {
            p.close();
        }
        self.page = None;
    }

    fn load(&mut self, kind: Mode) -> Result<(), NothingToDo> {
        self.typed.clear();
        self.start = None;
        let Some((source, items)) = (self.scan)(kind) else {
            if kind == Mode::Scroll {
                self.act.notify("hints: nothing to scroll");
                return Err(NothingToDo);
            }
            self.targets = None;
            self.mode = Mode::Grid;
            return Ok(());
        };
        self.close();
        self.mode = kind;
        self.page = Some(source);
        let labs = labels::make(items.len(), labels::LINKS);
        self.targets = Some(
            items
                .iter()
                .zip(labs)
                .map(|(it, label)| Target {
                    label,
                    rect: it.rect,
                })
                .collect(),
        );
        self.texts = items
            .iter()
            .map(|it| it.text.clone().unwrap_or_default())
            .collect();
        Ok(())
    }

    // keys ------------------------------------------------------------------------------------

    /// Handle one key press; true when the overlay should close. `name` is the key's name ("Escape", "Return",
    /// "BackSpace", "Tab", "space", or anything else), `ch` its printable character if it has one.
    pub fn key(&mut self, name: &str, ch: Option<char>) -> bool {
        match name {
            "Escape" | "space" => return true,
            "Return" => {
                if self.mode == Mode::Words
                    && let Some(s) = self.start
                {
                    self.copy_range(s, s);
                }
                return true;
            }
            "BackSpace" => {
                self.typed.pop();
            }
            "Tab" => match self.mode {
                Mode::Links => {
                    self.targets = None;
                    self.typed.clear();
                    self.mode = Mode::Grid;
                }
                Mode::Blocks | Mode::Words => {
                    let next = if self.mode == Mode::Blocks {
                        Mode::Words
                    } else {
                        Mode::Blocks
                    };
                    let _ = self.load(next);
                }
                _ => {}
            },
            _ => {
                if let Some(c) = ch {
                    if self.targets.is_some() {
                        return self.type_label(c);
                    } else if !self.refine {
                        self.grid_cell(c);
                    } else {
                        self.grid_refine(c);
                    }
                }
            }
        }
        false
    }

    fn type_label(&mut self, c: char) -> bool {
        self.typed.push(c);
        let targets = self.targets.as_ref().expect("labels are shown");
        if !targets.iter().any(|t| t.label.starts_with(&self.typed)) {
            self.typed.clear();
        } else if self.typed.chars().count() == targets[0].label.chars().count() {
            let typed = self.typed.clone();
            if let Some(i) = targets.iter().position(|t| t.label == typed) {
                return self.pick(i);
            }
        }
        false
    }

    /// Act on target `i`; true when the mode is finished.
    fn pick(&mut self, i: usize) -> bool {
        let [x, y, w, h] = self.targets.as_ref().unwrap()[i].rect;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        match self.mode {
            Mode::Scroll => {
                if let Some(Err(e)) = self.page.as_mut().map(|p| p.select_section(i)) {
                    self.act.notify(&format!("hints: {e}"));
                }
                self.act.move_to(cx, cy);
            }
            Mode::Links => self.act.move_to(cx, cy),
            Mode::Blocks => {
                let text = self.texts[i].clone();
                self.act.copy(&text);
            }
            _ => {
                let Some(start) = self.start else {
                    self.start = Some(i);
                    self.typed.clear();
                    return false;
                };
                self.copy_range(start.min(i), start.max(i));
            }
        }
        true
    }

    fn copy_range(&mut self, a: usize, b: usize) {
        match self.page.as_mut().map(|p| p.copy_range(a, b)) {
            Some(Ok(text)) => self.act.copy(&text),
            Some(Err(e)) => self.act.notify(&format!("hints: {e}")),
            None => {}
        }
    }

    fn grid_cell(&mut self, c: char) {
        self.typed.push(c);
        let n = self.typed.chars().count();
        if n == 1 && !COLS.contains(c) {
            self.typed.clear();
        } else if n == 2 {
            let mut it = self.typed.chars();
            let (col, row) = (it.next().unwrap(), it.next().unwrap());
            if let (Some(i), Some(j)) = (COLS.find(col), ROWS.find(row)) {
                let (cw, ch) = (self.w / COLS.len() as f64, self.h / ROWS.len() as f64);
                self.rect = [i as f64 * cw, j as f64 * ch, cw, ch];
                self.act
                    .move_to(self.rect[0] + cw / 2.0, self.rect[1] + ch / 2.0);
                self.refine = true;
            }
            self.typed.clear();
        }
    }

    fn grid_refine(&mut self, c: char) {
        for (j, row) in SUB.iter().enumerate() {
            if let Some(i) = row.find(c) {
                let [x0, y0, w, h] = self.rect;
                self.rect = [
                    x0 + i as f64 * w / 3.0,
                    y0 + j as f64 * h / 3.0,
                    w / 3.0,
                    h / 3.0,
                ];
                self.act.move_to(
                    self.rect[0] + self.rect[2] / 2.0,
                    self.rect[1] + self.rect[3] / 2.0,
                );
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    #[derive(Default)]
    pub struct Log {
        pub moves: Vec<(f64, f64)>,
        pub copied: Vec<String>,
        pub notes: Vec<String>,
        pub ranges: Vec<(usize, usize)>,
        pub sections: Vec<usize>,
        pub closed: usize,
        pub scans: Vec<Mode>,
    }

    struct FakeActions(Rc<RefCell<Log>>);

    impl Actions for FakeActions {
        fn move_to(&mut self, x: f64, y: f64) {
            self.0.borrow_mut().moves.push((x, y));
        }
        fn copy(&mut self, text: &str) {
            self.0.borrow_mut().copied.push(text.to_string());
        }
        fn notify(&mut self, message: &str) {
            self.0.borrow_mut().notes.push(message.to_string());
        }
    }

    struct FakeSource {
        log: Rc<RefCell<Log>>,
        text: Result<String, String>,
    }

    impl Source for FakeSource {
        fn copy_range(&mut self, a: usize, b: usize) -> Result<String, String> {
            self.log.borrow_mut().ranges.push((a, b));
            self.text.clone()
        }
        fn select_section(&mut self, i: usize) -> Result<(), String> {
            self.log.borrow_mut().sections.push(i);
            Ok(())
        }
        fn close(&mut self) {
            self.log.borrow_mut().closed += 1;
        }
    }

    pub fn session(
        mode: Mode,
        items: Option<Vec<Item>>,
        text: &str,
    ) -> (State<'static>, Rc<RefCell<Log>>) {
        session_with(mode, items, Ok(text.to_string()), (1000.0, 800.0))
    }

    fn session_with(
        mode: Mode,
        items: Option<Vec<Item>>,
        text: Result<String, String>,
        size: (f64, f64),
    ) -> (State<'static>, Rc<RefCell<Log>>) {
        let log = Rc::new(RefCell::new(Log::default()));
        let (l1, l2) = (log.clone(), log.clone());
        let scan: Scan<'static> = Box::new(move |kind| {
            l1.borrow_mut().scans.push(kind);
            items.clone().map(|its| {
                (
                    Box::new(FakeSource {
                        log: l1.clone(),
                        text: text.clone(),
                    }) as Box<dyn Source>,
                    its,
                )
            })
        });
        let st = State::new(mode, size, scan, Box::new(FakeActions(l2)));
        (st.unwrap_or_else(|_| panic!("nothing to do")), log)
    }

    fn rects(rs: &[[f64; 4]]) -> Vec<Item> {
        rs.iter()
            .map(|r| Item {
                rect: *r,
                text: None,
            })
            .collect()
    }

    fn texts(items: &[(&str, f64)]) -> Vec<Item> {
        items
            .iter()
            .map(|(t, y)| Item {
                rect: [10.0, *y, 100.0, 20.0],
                text: Some(t.to_string()),
            })
            .collect()
    }

    fn type_keys(st: &mut State, s: &str) -> bool {
        let mut last = false;
        for c in s.chars() {
            last = st.key(&c.to_string(), Some(c));
        }
        last
    }

    fn items3() -> Vec<Item> {
        texts(&[("one", 10.0), ("two", 50.0), ("three", 90.0)])
    }

    // links
    #[test]
    fn label_moves_pointer_to_target_centre_and_closes() {
        let (mut st, log) = session(
            Mode::Links,
            Some(rects(&[
                [10.0, 10.0, 100.0, 20.0],
                [200.0, 50.0, 40.0, 40.0],
            ])),
            "",
        );
        let labels: Vec<_> = st
            .targets
            .as_ref()
            .unwrap()
            .iter()
            .map(|t| t.label.clone())
            .collect();
        assert_eq!(labels, ["a", "s"]);
        assert!(type_keys(&mut st, "s"));
        assert_eq!(log.borrow().moves, [(220.0, 70.0)]);
    }

    #[test]
    fn wrong_letter_resets_and_backspace_edits() {
        let (mut st, log) = session(
            Mode::Links,
            Some(rects(&vec![[0.0, 0.0, 10.0, 10.0]; 25])),
            "",
        ); // two-letter labels
        assert_eq!(st.targets.as_ref().unwrap()[0].label, "aa");
        st.key("z", Some('z'));
        assert_eq!(st.typed, "");
        st.key("a", Some('a'));
        assert_eq!(st.typed, "a");
        st.key("BackSpace", None);
        assert_eq!(st.typed, "");
        assert!(log.borrow().moves.is_empty());
    }

    #[test]
    fn escape_space_and_return_close() {
        for name in ["Escape", "space", "Return"] {
            let (mut st, _) = session(Mode::Links, Some(items3()), "");
            assert!(st.key(name, None), "{name}");
        }
    }

    #[test]
    fn falls_back_to_grid_when_nothing_found_and_tab_goes_to_grid() {
        let (st, _) = session(Mode::Links, None, "");
        assert_eq!((st.mode, st.targets.is_none()), (Mode::Grid, true));
        let (mut st, _) = session(Mode::Links, Some(items3()), "");
        st.key("Tab", None);
        assert_eq!((st.mode, st.targets.is_none()), (Mode::Grid, true));
    }

    // blocks and words
    #[test]
    fn block_label_copies_its_text() {
        let (mut st, log) = session(Mode::Blocks, Some(items3()), "");
        assert!(type_keys(&mut st, "s"));
        assert_eq!(log.borrow().copied, ["two"]);
    }

    #[test]
    fn word_range_uses_start_and_end_in_either_order() {
        for (first, second) in [("a", "d"), ("d", "a")] {
            let (mut st, log) = session(Mode::Words, Some(items3()), "picked text");
            assert!(!type_keys(&mut st, first));
            assert_eq!(st.start, Some("asd".find(first).unwrap()));
            assert!(type_keys(&mut st, second));
            assert_eq!(log.borrow().copied, ["picked text"]);
            assert_eq!(log.borrow().ranges, [(0, 2)]);
        }
    }

    #[test]
    fn enter_after_start_copies_single_word() {
        let (mut st, log) = session(Mode::Words, Some(items3()), "word");
        type_keys(&mut st, "s");
        assert!(st.key("Return", None));
        assert_eq!(log.borrow().copied, ["word"]);
        assert_eq!(log.borrow().ranges, [(1, 1)]);
    }

    #[test]
    fn enter_without_a_start_just_closes() {
        let (mut st, log) = session(Mode::Words, Some(items3()), "");
        assert!(st.key("Return", None));
        assert!(log.borrow().copied.is_empty() && log.borrow().ranges.is_empty());
    }

    #[test]
    fn tab_switches_between_blocks_and_words_and_reloads() {
        let (mut st, log) = session(Mode::Blocks, Some(items3()), "");
        st.key("Tab", None);
        st.key("Tab", None);
        assert_eq!(
            log.borrow().scans,
            [Mode::Blocks, Mode::Words, Mode::Blocks]
        );
        assert_eq!(log.borrow().closed, 2); // the previous source is closed when a new one replaces it
    }

    #[test]
    fn source_failure_is_reported_not_raised() {
        let (mut st, log) = session_with(
            Mode::Words,
            Some(items3()),
            Err("gone".into()),
            (1000.0, 800.0),
        );
        type_keys(&mut st, "a");
        type_keys(&mut st, "s");
        assert_eq!(log.borrow().notes, ["hints: gone"]);
    }

    // scroll
    #[test]
    fn scroll_pick_selects_the_section_and_moves_the_pointer_onto_it() {
        let (mut st, log) = session(
            Mode::Scroll,
            Some(rects(&[[0.0, 0.0, 500.0, 400.0], [0.0, 0.0, 100.0, 400.0]])),
            "",
        );
        assert!(type_keys(&mut st, "s"));
        assert_eq!(log.borrow().sections, [1]);
        assert_eq!(log.borrow().moves, [(50.0, 200.0)]);
    }

    #[test]
    fn nothing_to_scroll_is_an_error() {
        let scan: Scan<'static> = Box::new(|_| None);
        let log = Rc::new(RefCell::new(Log::default()));
        let r = State::new(
            Mode::Scroll,
            (1.0, 1.0),
            scan,
            Box::new(FakeActions(log.clone())),
        );
        assert!(matches!(r, Err(NothingToDo)));
        assert_eq!(log.borrow().notes, ["hints: nothing to scroll"]);
    }

    // grid
    #[test]
    fn grid_two_keys_then_ninths() {
        let (mut st, log) = session_with(Mode::Grid, None, Ok(String::new()), (1400.0, 800.0));
        assert!(!type_keys(&mut st, "au"));
        assert!(st.refine);
        assert_eq!(log.borrow().moves.last(), Some(&(50.0, 50.0))); // cell (0,0) of 14x8 is 100x100
        st.key("e", Some('e')); // top right ninth
        let (x, y) = *log.borrow().moves.last().unwrap();
        assert!(
            (x - (100.0 * 2.0 / 3.0 + 100.0 / 6.0)).abs() < 1e-9 && (y - 100.0 / 6.0).abs() < 1e-9
        );
    }

    #[test]
    fn grid_unknown_first_key_is_dropped_and_modifiers_do_nothing() {
        let (mut st, log) = session_with(Mode::Grid, None, Ok(String::new()), (1000.0, 800.0));
        st.key("z", Some('z'));
        assert_eq!(st.typed, "");
        type_keys(&mut st, "au");
        st.key("Shift_L", None); // no printable key: must not refine
        assert_eq!(log.borrow().moves.len(), 1);
    }
}
