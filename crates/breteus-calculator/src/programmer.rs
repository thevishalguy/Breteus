//! Whole numbers of a fixed width in four bases, with the operations of processors.

type Res<T> = Result<T, String>;
const WORDS: [&str; 11] = ["AND", "OR", "XOR", "NOT", "NAND", "NOR", "LSH", "RSH", "ROL", "ROR", "MOD"];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Width { pub bits: u32, pub signed: bool }
impl Width {
    pub fn mask(self) -> u64 { if self.bits == 64 { u64::MAX } else { (1 << self.bits) - 1 } }
    /// The number that the bits stand for.
    pub fn number(self, v: u64) -> i128 { let v = v & self.mask(); if self.signed && v >> (self.bits - 1) & 1 == 1 { i128::from(v) - (1i128 << self.bits) } else { i128::from(v) } }
}

#[derive(Clone, Debug, PartialEq)]
enum Token { Num(u64), Op(&'static str) }

fn tokens(text: &str, base: u32, w: Width) -> Res<Vec<Token>> {
    const SIGNS: [(&str, &str); 19] = [("<<", "LSH"), (">>", "RSH"), ("&", "AND"), ("|", "OR"), ("^", "XOR"), ("~", "NOT"), ("+", "+"), ("-", "-"), ("−", "-"), ("*", "*"), ("×", "*"), ("/", "/"), ("÷", "/"), ("%", "MOD"), ("(", "("), (")", ")"), ("<", "LSH"), (">", "RSH"), ("!", "NOT")];
    let mut out: Vec<Token> = Vec::new();
    let mut rest = text.trim_start();
    // Digits of the number before, which goes on after a space: 1111 0000.
    let mut open: Option<String> = None;
    while !rest.is_empty() {
        let n = rest.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest.len());
        let word = rest[..n].to_uppercase();
        if n == 0 {
            let (sign, op) = SIGNS.iter().find(|s| rest.starts_with(s.0)).ok_or_else(|| format!("“{}” is not understood here", rest.chars().next().unwrap_or(' ')))?;
            out.push(Token::Op(op));
            open = None;
            rest = rest[sign.len()..].trim_start();
            continue;
        }
        rest = rest[n..].trim_start();
        if let Some(op) = WORDS.iter().find(|o| **o == word) { out.push(Token::Op(op)); open = None; continue; }
        let (digits, base) = match (word.get(..2), base) { (Some("0X"), _) => (&word[2..], 16), (Some("0O"), _) => (&word[2..], 8), (Some("0B"), b) if b != 16 => (&word[2..], 2), _ => (&word[..], base) };
        let digits = match open.take() { Some(before) => { out.pop(); before + digits } None => digits.to_string() };
        let v = u128::from_str_radix(&digits, base).map_err(|_| format!("“{word}” is not {} number", match base { 16 => "a hexadecimal", 10 => "a decimal", 8 => "an octal", _ => "a binary" }))?;
        // In decimal a signed number may be as large as its lowest negative one, for the minus before it.
        if v > u128::from(w.mask()) { return Err(format!("{word} does not fit into {} bits", w.bits)); }
        out.push(Token::Num(v as u64));
        open = Some(digits);
    }
    Ok(out)
}

struct Reader { t: Vec<Token>, at: usize, w: Width, depth: u32 }
impl Reader {
    fn op(&mut self, among: &[&'static str]) -> Option<&'static str> { match self.t.get(self.at) { Some(Token::Op(o)) if among.contains(o) => { self.at += 1; Some(o) } _ => None } }

    /// The loosest operators first, as in C.
    fn level(&mut self, level: usize) -> Res<u64> {
        const LEVELS: [&[&str]; 6] = [&["OR", "NOR"], &["XOR"], &["AND", "NAND"], &["LSH", "RSH", "ROL", "ROR"], &["+", "-"], &["*", "/", "MOD"]];
        if level == LEVELS.len() { return self.unary(); }
        let mut a = self.level(level + 1)?;
        while let Some(op) = self.op(LEVELS[level]) { let b = self.level(level + 1)?; a = apply(op, a, b, self.w)?; }
        Ok(a)
    }
    fn unary(&mut self) -> Res<u64> {
        self.depth += 1;
        if self.depth > 200 { return Err("Too many brackets inside each other".into()); }
        let v = match self.op(&["-", "NOT", "+"]) { Some("-") => self.unary()?.wrapping_neg(), Some("NOT") => !self.unary()?, Some(_) => self.unary()?, None => match self.t.get(self.at).cloned() {
            Some(Token::Num(v)) => { self.at += 1; v }
            Some(Token::Op("(")) => { self.at += 1; let v = self.level(0)?; if self.op(&[")"]).is_none() && self.at < self.t.len() { return Err("“)” is missing".into()); } v }
            Some(Token::Op(o)) => return Err(format!("“{o}” is not expected here")),
            None => return Err("Something is missing at the end".into()),
        } };
        self.depth -= 1;
        Ok(v & self.w.mask())
    }
}

fn apply(op: &str, a: u64, b: u64, w: Width) -> Res<u64> {
    let (x, y) = (w.number(a), w.number(b));
    let turn = (b % u64::from(w.bits)) as u32;
    let rol = |n: u32| if n == 0 { a } else { a << n | a >> (w.bits - n) };
    Ok(match op {
        "AND" => a & b, "NAND" => !(a & b), "OR" => a | b, "NOR" => !(a | b), "XOR" => a ^ b,
        "+" => a.wrapping_add(b), "-" => a.wrapping_sub(b), "*" => a.wrapping_mul(b),
        "/" | "MOD" if b == 0 => return Err("Cannot divide by zero".into()),
        "/" => (x / y) as u64, "MOD" => (x % y) as u64,
        // Shifting by the whole width leaves nothing, or the sign.
        "LSH" => if b >= u64::from(w.bits) { 0 } else { a << b },
        "RSH" => (x >> b.min(127)) as u64,
        "ROL" => rol(turn), _ => rol((w.bits - turn) % w.bits),
    } & w.mask())
}

pub fn evaluate(text: &str, base: u32, w: Width) -> Res<u64> {
    if text.len() > 2000 { return Err("This is too long".into()); }
    let mut r = Reader { t: tokens(text, base, w)?, at: 0, w, depth: 0 };
    if r.t.is_empty() { return Ok(0); }
    let v = r.level(0)?;
    if r.at < r.t.len() { return Err("This cannot be read to its end".into()); }
    Ok(v)
}

/// The number in a base, its digits in groups.
pub fn show(v: u64, base: u32, w: Width) -> String {
    let v = v & w.mask();
    let (sign, text, group) = match base { 16 => ("", format!("{v:X}"), 4), 8 => ("", format!("{v:o}"), 3), 2 => ("", format!("{v:b}"), 4), _ => { let n = w.number(v); (if n < 0 { "−" } else { "" }, n.unsigned_abs().to_string(), 3) } };
    let first = text.len() % group;
    let mut out = String::from(sign);
    for (i, c) in text.chars().enumerate() { if i > 0 && i % group == first % group { out.push(' '); } out.push(c); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const W64: Width = Width { bits: 64, signed: true };
    const B: Width = Width { bits: 8, signed: true };

    #[test]
    fn bases_and_operators() {
        for (t, base, r) in [("FF AND 0F", 16, 15), ("0xff & 15", 10, 15), ("1010 XOR 0110", 2, 12), ("1 << 4 | 1", 10, 17), ("10 OR 7", 8, 15), ("2+3*4", 10, 14), ("7 MOD 4", 10, 3), ("1111 0000 >> 100", 2, 15), ("0b101 + 1", 10, 6), ("(1+2)*3", 10, 9), ("B1 + 1", 16, 0xB2), ("0B1", 16, 0xB1), ("", 10, 0)] { assert_eq!(evaluate(t, base, W64), Ok(r), "{t}"); }
        assert_eq!(evaluate("NOT 0", 10, B), Ok(255));
        assert_eq!(evaluate("5 NAND 3", 10, B), Ok(254));
        assert_eq!(evaluate("0 NOR 0", 10, B), Ok(255));
        assert_eq!(evaluate("81 ROL 1", 16, B), Ok(3));
        assert_eq!(evaluate("81 ROR 1", 16, B), Ok(0xC0));
        assert_eq!(evaluate("81 ROL 8", 16, B), Ok(0x81));
    }

    #[test]
    fn widths_and_signs() {
        assert_eq!(show(evaluate("127+1", 10, B).unwrap(), 10, B), "−128");
        assert_eq!(show(evaluate("127+1", 10, Width { bits: 8, signed: false }).unwrap(), 10, Width { bits: 8, signed: false }), "128");
        assert_eq!(show(evaluate("-128", 10, B).unwrap(), 10, B), "−128");
        assert_eq!(show(evaluate("-7/2", 10, B).unwrap(), 10, B), "−3");
        assert_eq!(show(evaluate("-8 >> 1", 10, B).unwrap(), 10, B), "−4");
        assert_eq!(evaluate("1 << 64", 10, W64), Ok(0));
        assert_eq!(evaluate("-1 >> 200", 10, W64), Ok(u64::MAX));
        assert_eq!(show(u64::MAX, 16, W64), "FFFF FFFF FFFF FFFF");
        assert_eq!(show(i64::MIN as u64, 10, W64), "−9 223 372 036 854 775 808");
        assert_eq!(show(5, 2, W64), "101");
        assert_eq!(show(0b11010, 2, W64), "1 1010");
    }

    #[test]
    fn mistakes() {
        for (t, base, part) in [("256", 10, "fit"), ("12", 2, "binary"), ("G", 16, "hexadecimal"), ("1/0", 10, "zero"), ("1+", 10, "missing"), ("AND 3", 10, "not expected"), ("(1", 10, ""), ("1)", 10, "end"), ("2.5", 10, "understood")] {
            match evaluate(t, base, B) { Err(e) => assert!(e.contains(part) && !part.is_empty(), "{t}: {e}"), Ok(_) => assert!(part.is_empty(), "{t}") }
        }
        assert!(evaluate(&"(".repeat(1900), 10, B).is_err() && evaluate(&"-".repeat(1900), 10, B).is_err());
    }
}
