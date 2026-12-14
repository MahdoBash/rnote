// SPDX-License-Identifier: GPL-3.0-or-later
//! Literal Unicode search. Keep source byte offsets for Piet and OCR boxes.
use std::ops::Range;
pub type Bounds = [f64; 4];

#[derive(Default)]
pub struct Folded {
    text: String,
    spans: Vec<(usize, usize, usize)>,
}

impl Folded {
    pub fn new(input: &str) -> Self {
        let mut out = Self::default();
        for (i, c) in input.char_indices() {
            if matches!(c, '\u{640}' | '\u{64b}'..='\u{65f}' | '\u{670}' | '\u{200e}' | '\u{200f}') {
                if let Some(span) = out.spans.last_mut() { span.2 = i + c.len_utf8(); }
                continue;
            }
            if c.is_whitespace() && out.text.ends_with(' ') { continue; }
            out.spans.push((out.text.len(), i, i + c.len_utf8()));
            match c {
                c if c.is_whitespace() => out.text.push(' '),
                'أ' | 'إ' | 'آ' | 'ٱ' => out.text.push('ا'),
                '٠'..='٩' => out.text.push((b'0' + (c as u32 - '٠' as u32) as u8) as char),
                '’' | '‘' => out.text.push('\''),
                '‐' | '‑' | '–' => out.text.push('-'),
                _ => out.text.extend(c.to_lowercase()),
            }
        }
        out
    }

    pub fn query(input: &str) -> String {
        Self::new(input).text.trim().to_owned()
    }

    pub fn ranges<'a>(&'a self, query: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        self.text.match_indices(query).filter_map(move |(start, s)| {
            if s.is_empty() { return None; }
            let first = self.spans.partition_point(|p| p.0 <= start) - 1;
            let last = self.spans.partition_point(|p| p.0 < start + s.len()) - 1;
            Some(self.spans[first].1..self.spans[last].2)
        })
    }
}

pub fn union(a: Bounds, b: Bounds) -> Bounds {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

pub struct Words {
    folded: Folded,
    boxes: Vec<(Range<usize>, Bounds, Vec<String>)>,
}

impl Words {
    pub fn new(words: Vec<(Bounds, Vec<String>)>) -> Self {
        let mut text = String::new();
        let mut boxes = Vec::new();
        for (b, values) in words {
            let mut values = values.iter().map(|s|s.trim()).filter(|s| !s.is_empty());
            let Some(first) = values.next() else { continue };
            if !text.is_empty() { text.push(' '); }
            let start = text.len();
            text.push_str(first);
            boxes.push((start..text.len(), b, values.map(Folded::query).collect()));
        }
        Self { folded: Folded::new(&text), boxes }
    }

    pub fn matches(&self, query: &str) -> Vec<Bounds> {
        if query.is_empty() { return vec![]; }
        let mut results = vec![];
        for r in self.folded.ranges(query) {
            let start = self.boxes.partition_point(|(span, ..)| span.end <= r.start);
            let end = self.boxes.partition_point(|(span, ..)| span.start < r.end);
            if let Some(b) = self.boxes[start..end].iter().map(|item| item.1).reduce(union) {
                if results.last() != Some(&b) { results.push(b); }
            }
        }
        for (_, b, alternatives) in &self.boxes {
            if alternatives.iter().any(|s| s == query) && !results.contains(b) {
                results.push(*b);
            }
        }
        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn typed_offsets() {
        let input = "🙂 Learn   more\nLearn MORE أَلـف ١٢";
        let text = Folded::new(input);
        let matches: Vec<_> = text.ranges("learn more").map(|i| &input[i]).collect();
        assert_eq!(matches, ["Learn   more","Learn MORE"]);
        assert_eq!(&input[text.ranges("الف 12").next().unwrap()], "أَلـف ١٢");
        assert!(text.ranges("").next().is_none());
    }
    #[test]
    fn handwriting_and_phrases() {
        let a = [0.,0.,12.,9.];
        let b = [15.,1.,25.,10.];
        let words = Words::new(vec![(a,vec!["Heart".into(),"Heat".into()]),(b,vec!["rate".into()])]);
        assert_eq!(words.matches("heart rate"), [union(a,b)]);
        assert_eq!(words.matches("heat"), [a]);
        assert_eq!(words.matches("rat"), [b]);
        assert!(words.matches(".*").is_empty());
    }
}
