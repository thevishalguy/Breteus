//! Matching, file index and calculator behind the search box.
use std::{collections::VecDeque, fs, path::{Path, PathBuf}};

/// Higher is better; `None` when the letters do not appear in order.
pub fn score(query: &str, text: &str) -> Option<i32> {
    let (mut q, t) = (query.to_lowercase(), text.to_lowercase());
    if q.is_empty() { return Some(0); }
    // "mark text" also finds MarkText.
    if !t.contains(&q) { q.retain(|c| !c.is_whitespace()); }
    if let Some(at) = t.find(&q) {
        let word_start = at == 0 || !t[..at].ends_with(char::is_alphanumeric);
        return Some(1000 - t.len() as i32 + if at == 0 { 500 } else if word_start { 250 } else { 0 });
    }
    let (mut total, mut last) = (0, None::<usize>);
    let chars: Vec<char> = t.chars().collect();
    for c in q.chars() {
        let from = last.map_or(0, |l| l + 1);
        let at = from + chars[from..].iter().position(|x| *x == c)?;
        total += if last.is_some_and(|l| at == l + 1) { 20 } else if at == 0 || !chars[at - 1].is_alphanumeric() { 15 } else { 1 };
        last = Some(at);
    }
    (total >= 12 * q.chars().count() as i32).then_some(total)
}

/// Non-hidden files under `root`, nearest first. Build output and dependency folders are skipped.
pub fn index(root: &Path) -> Vec<PathBuf> {
    const LIMIT: usize = 60_000;
    let (mut files, mut queue) = (Vec::new(), VecDeque::from([(root.to_path_buf(), 0)]));
    while let Some((dir, depth)) = queue.pop_front() {
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with('.') || ["node_modules", "target", "__pycache__"].contains(&&*name) { continue; }
            // file_type does not follow links, so link loops cannot trap the walk.
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() && depth < 10 { queue.push_back((e.path(), depth + 1)); }
            files.push(e.path());
            if files.len() >= LIMIT { return files; }
        }
    }
    files
}

pub fn calculate(text: &str) -> Option<f64> {
    if !text.contains(|c: char| "+-*/^%(".contains(c)) || !text.contains(|c: char| c.is_ascii_digit()) { return None; }
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.len() > 200 { return None; }
    let mut p = Parser { chars, at: 0 };
    let v = p.sum()?;
    (p.at == p.chars.len() && v.is_finite()).then_some(v)
}

struct Parser { chars: Vec<char>, at: usize }
impl Parser {
    fn eat(&mut self, options: &str) -> Option<char> {
        let c = *self.chars.get(self.at)?;
        options.contains(c).then(|| { self.at += 1; c })
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(op) = self.eat("+-") { let r = self.product()?; if op == '+' { v += r } else { v -= r } }
        Some(v)
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        while let Some(op) = self.eat("*/%") { let r = self.unary()?; match op { '*' => v *= r, '/' => v /= r, _ => v %= r } }
        Some(v)
    }
    fn unary(&mut self) -> Option<f64> {
        if self.eat("-").is_some() { return Some(-self.unary()?); }
        let base = self.atom()?;
        if self.eat("^").is_some() { return Some(base.powf(self.unary()?)); }
        Some(base)
    }
    fn atom(&mut self) -> Option<f64> {
        if self.eat("(").is_some() { let v = self.sum()?; self.eat(")")?; return Some(v); }
        let start = self.at;
        while self.chars.get(self.at).is_some_and(|c| c.is_ascii_digit() || *c == '.') { self.at += 1; }
        self.chars[start..self.at].iter().collect::<String>().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculator() {
        for (t, v) in [("2+3*4", 14.0), ("(2+3)*4", 20.0), ("-2^2", -4.0), ("2^3^2", 512.0), ("10 / 4", 2.5), ("7%4", 3.0), ("1-2-3", -4.0)] {
            assert_eq!(calculate(t), Some(v), "{t}");
        }
        for t in ["", "42", "1/0", "2+", "(1+2", "1+2)", "a+1", "c++"] { assert_eq!(calculate(t), None, "{t}"); }
    }

    #[test]
    fn ranking() {
        assert!(score("term", "Terminal").unwrap() > score("term", "Long Terminal").unwrap());
        assert!(score("gc", "Google Chrome").is_some());
        assert!(score("xyz", "Terminal").is_none());
        assert!(score("é", "Café").is_some());
    }
}
