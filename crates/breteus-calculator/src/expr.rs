//! The maths of every mode: reads what people type (`2x sin x`, `|x|`, `5!`, `200+10%`, `{x<0: -x, x}`) and computes it.
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Angle { Rad, Deg, Grad }
impl Angle {
    /// One unit in radians.
    fn unit(self) -> f64 { match self { Self::Rad => 1.0, Self::Deg => std::f64::consts::PI / 180.0, Self::Grad => std::f64::consts::PI / 200.0 } }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmp { Eq, Lt, Le, Gt, Ge }
impl Cmp {
    pub fn holds(self, a: f64, b: f64) -> bool { match self { Self::Eq => a == b, Self::Lt => a < b, Self::Le => a <= b, Self::Gt => a > b, Self::Ge => a >= b } }
}

/// As typed: names are still names.
#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Num(f64),
    Name(String),
    Neg(Box<Node>), Add(Box<Node>, Box<Node>), Sub(Box<Node>, Box<Node>), Mul(Box<Node>, Box<Node>), Div(Box<Node>, Box<Node>), Pow(Box<Node>, Box<Node>),
    /// Of the number before it after plus and minus, otherwise hundredths.
    Percent(Box<Node>), Factorial(Box<Node>),
    /// Function, how many times differentiated, arguments.
    Call(String, u32, Vec<Node>),
    /// Conditions with their values; the last value stands for everything else.
    Cases(Vec<(Relation, Node)>, Option<Box<Node>>),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Relation { pub sides: Vec<Node>, pub signs: Vec<Cmp> }

type Res<T> = Result<T, String>;

// ---- Reading ----

#[derive(Clone, Debug, PartialEq)]
enum Token { Num(f64), Name(String), Op(char), Cmp(Cmp) }

const CONSTANTS: [(&str, f64); 5] = [("pi", std::f64::consts::PI), ("e", std::f64::consts::E), ("tau", std::f64::consts::TAU), ("phi", 1.618_033_988_749_895), ("infinity", f64::INFINITY)];
/// Other spellings of the same thing.
const ALIASES: [(&str, &str); 14] = [("arcsin", "asin"), ("arccos", "acos"), ("arctan", "atan"), ("arsinh", "asinh"), ("arcosh", "acosh"), ("artanh", "atanh"), ("infty", "infinity"), ("ceiling", "ceil"), ("signum", "sign"), ("average", "mean"), ("ncr", "nCr"), ("npr", "nPr"), ("total", "add"), ("integral", "int")];

/// π is not exact in a computer, so that sin π comes out as 1.2e-16. Such a rest counts as nothing.
fn rest(v: f64, x: f64) -> f64 { if v.abs() < 4e-16 * x.abs().max(1.0) { 0.0 } else { v } }
fn sin(x: f64) -> f64 { if x.abs() < 1e-9 { x } else { rest(x.sin(), x) } }
fn cos(x: f64) -> f64 { rest(x.cos(), x) }

fn one(name: &str) -> Option<fn(f64) -> f64> {
    Some(match name {
        "sin" => sin, "cos" => cos, "tan" => |x| sin(x) / cos(x), "sec" => |x| 1.0 / cos(x), "csc" => |x| 1.0 / sin(x), "cot" => |x| cos(x) / sin(x),
        "asin" => f64::asin, "acos" => f64::acos, "atan" => f64::atan, "asec" => |x| (1.0 / x).acos(), "acsc" => |x| (1.0 / x).asin(), "acot" => |x| std::f64::consts::FRAC_PI_2 - x.atan(),
        "sinh" => f64::sinh, "cosh" => f64::cosh, "tanh" => f64::tanh, "asinh" => f64::asinh, "acosh" => f64::acosh, "atanh" => f64::atanh,
        "ln" => f64::ln, "exp" => f64::exp, "sqrt" => f64::sqrt, "cbrt" => f64::cbrt, "abs" => f64::abs, "floor" => f64::floor, "ceil" => f64::ceil, "round" => f64::round, "trunc" => f64::trunc,
        "sign" => |x| if x == 0.0 || x.is_nan() { x } else { x.signum() }, "gamma" => gamma, "fact" => |x| gamma(x + 1.0),
        _ => return None,
    })
}
/// Smallest and largest number of arguments, and the function.
fn many(name: &str) -> Option<(usize, usize, fn(&[f64]) -> f64)> {
    const ANY: usize = 1000;
    Some(match name {
        "log" => (1, 2, |a| if a.len() == 1 { a[0].log10() } else { a[0].ln() / a[1].ln() }),
        "min" => (1, ANY, |a| a.iter().copied().fold(f64::INFINITY, f64::min)), "max" => (1, ANY, |a| a.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
        "add" => (1, ANY, |a| a.iter().sum()), "mean" => (1, ANY, |a| a.iter().sum::<f64>() / a.len() as f64),
        "median" => (1, ANY, |a| { let mut s = a.to_vec(); s.sort_by(f64::total_cmp); let n = s.len(); if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 } }),
        "stdev" => (2, ANY, |a| { let m = a.iter().sum::<f64>() / a.len() as f64; (a.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (a.len() - 1) as f64).sqrt() }),
        "mod" => (2, 2, |a| a[0] - a[1] * (a[0] / a[1]).floor()), "root" => (2, 2, |a| root(a[1], a[0])), "atan2" => (2, 2, |a| a[0].atan2(a[1])), "hypot" => (2, 2, |a| a[0].hypot(a[1])),
        "gcd" => (2, 2, |a| gcd(a[0], a[1])), "lcm" => (2, 2, |a| if a[0] == 0.0 || a[1] == 0.0 { 0.0 } else { (a[0] * a[1]).abs() / gcd(a[0], a[1]) }),
        "nCr" => (2, 2, |a| choose(a[0], a[1])), "nPr" => (2, 2, |a| choose(a[0], a[1]) * gamma(a[1] + 1.0)),
        _ => return None,
    })
}
/// They take an expression, the name that runs in it, and the range.
const RUNNING: [&str; 3] = ["sum", "prod", "int"];
const MOST_ARGS: usize = 1000;

fn gcd(a: f64, b: f64) -> f64 {
    if a.fract() != 0.0 || b.fract() != 0.0 || a.abs() > 9e15 || b.abs() > 9e15 { return f64::NAN; }
    let (mut a, mut b) = (a.abs(), b.abs());
    while b > 0.0 { (a, b) = (b, a % b); }
    a
}
fn choose(n: f64, k: f64) -> f64 {
    if n.fract() != 0.0 || k.fract() != 0.0 || n < 0.0 || k < 0.0 { return f64::NAN; }
    if k > n { return 0.0; }
    let k = k.min(n - k);
    if k > 1e6 { return f64::INFINITY; }
    (1..=k as u64).fold(1.0, |p, i| (p * (n - k + i as f64) / i as f64 * 1e6).round() / 1e6)
}
/// Odd roots of negative numbers are real.
fn root(x: f64, n: f64) -> f64 { if x < 0.0 && n.fract() == 0.0 && n % 2.0 != 0.0 { -(-x).powf(1.0 / n) } else { x.powf(1.0 / n) } }
fn gamma(x: f64) -> f64 {
    if x.fract() == 0.0 {
        if x <= 0.0 { return f64::NAN; }
        if x > 171.0 { return f64::INFINITY; }
        return (2..x as u32).fold(1.0, |p, i| p * f64::from(i));
    }
    if x < 0.5 { return std::f64::consts::PI / ((std::f64::consts::PI * x).sin() * gamma(1.0 - x)); }
    // Lanczos' approximation.
    const G: [f64; 9] = [0.999_999_999_999_809_9, 676.520_368_121_885_1, -1_259.139_216_722_402_8, 771.323_428_777_653_1, -176.615_029_162_140_6, 12.507_343_278_686_905, -0.138_571_095_265_720_12, 9.984_369_578_019_572e-6, 1.505_632_735_149_311_6e-7];
    let x = x - 1.0;
    let sum = G.iter().enumerate().skip(1).fold(G[0], |s, (i, g)| s + g / (x + i as f64));
    let t = x + 7.5;
    std::f64::consts::TAU.sqrt() * t.powf(x + 0.5) * (-t).exp() * sum
}
fn power(a: f64, b: f64) -> f64 {
    if a >= 0.0 || b.fract() == 0.0 { return a.powf(b); }
    // x^(1/3) and x^(2/3) have a value for negative x; look for a small odd denominator.
    for d in [3.0, 5.0, 7.0, 9.0] { let n = b * d; if (n - n.round()).abs() < 1e-12 { let r = (-a).powf(b); return if n.round() % 2.0 == 0.0 { r } else { -r }; } }
    f64::NAN
}

fn known(name: &str) -> bool { one(name).is_some() || many(name).is_some() || RUNNING.contains(&name) || name == "random" }

fn split_name(word: &str, names: &dyn Fn(&str) -> bool, out: &mut Vec<Token>) {
    // `sinx`, `xy` and `2pir` are several names written together. The longest one that means something comes first.
    let chars: Vec<char> = word.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        let len = (2..=chars.len() - at).rev().find(|n| { let w: String = chars[at..at + n].iter().collect(); names(&w) || known(&w) || ALIASES.iter().any(|a| a.0 == w) || CONSTANTS.iter().any(|c| c.0 == w) || w == "theta" || w == "ans" }).unwrap_or(1);
        let w: String = chars[at..at + len].iter().collect();
        out.push(Token::Name(ALIASES.iter().find(|a| a.0 == w).map_or(w, |a| a.1.into())));
        at += len;
    }
}

fn tokens(text: &str, names: &dyn Fn(&str) -> bool) -> Res<Vec<Token>> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        let next = c.get(i + 1).copied().unwrap_or(' ');
        match c[i] {
            ch if ch.is_whitespace() => i += 1,
            '0'..='9' | '.' => {
                let from = i;
                while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.') { i += 1; }
                // 2e5 and 2e-5 are numbers, but 2e is two times e.
                if i < c.len() && (c[i] == 'e' || c[i] == 'E') {
                    let sign = usize::from(c.get(i + 1).is_some_and(|s| "+-−".contains(*s)));
                    if c.get(i + 1 + sign).is_some_and(char::is_ascii_digit) { i += 1 + sign; while i < c.len() && c[i].is_ascii_digit() { i += 1; } }
                }
                let word: String = c[from..i].iter().collect::<String>().replace('−', "-");
                out.push(Token::Num(word.parse().map_err(|_| format!("“{word}” is not a number"))?));
            }
            ch if ch.is_alphabetic() && !"πτφθ".contains(ch) => {
                let from = i;
                while i < c.len() && c[i].is_alphabetic() && !"πτφθ".contains(c[i]) { i += 1; }
                // A name with an index, such as a_1, is one name; log_2 is handled by the reader.
                if c.get(i) == Some(&'_') && c.get(i + 1).is_some_and(|n| n.is_alphanumeric()) && c[from..i].iter().collect::<String>() != "log" {
                    split_name(&c[from..i - 1].iter().collect::<String>(), names, &mut out);
                    let start = i - 1;
                    i += 1;
                    while i < c.len() && c[i].is_alphanumeric() { i += 1; }
                    out.push(Token::Name(c[start..i].iter().collect()));
                } else { split_name(&c[from..i].iter().collect::<String>(), names, &mut out); }
            }
            'π' => { out.push(Token::Name("pi".into())); i += 1 } 'τ' => { out.push(Token::Name("tau".into())); i += 1 } 'φ' => { out.push(Token::Name("phi".into())); i += 1 } 'θ' => { out.push(Token::Name("theta".into())); i += 1 }
            '∞' => { out.push(Token::Name("infinity".into())); i += 1 }
            '<' if next == '=' => { out.push(Token::Cmp(Cmp::Le)); i += 2 } '>' if next == '=' => { out.push(Token::Cmp(Cmp::Ge)); i += 2 }
            '<' => { out.push(Token::Cmp(Cmp::Lt)); i += 1 } '>' => { out.push(Token::Cmp(Cmp::Gt)); i += 1 } '≤' => { out.push(Token::Cmp(Cmp::Le)); i += 1 } '≥' => { out.push(Token::Cmp(Cmp::Ge)); i += 1 } '=' => { out.push(Token::Cmp(Cmp::Eq)); i += 1 }
            '*' if next == '*' => { out.push(Token::Op('^')); i += 2 }
            '×' | '·' | '⋅' => { out.push(Token::Op('*')); i += 1 } '÷' | '∕' => { out.push(Token::Op('/')); i += 1 } '−' | '–' => { out.push(Token::Op('-')); i += 1 }
            '²' => { out.extend([Token::Op('^'), Token::Num(2.0)]); i += 1 } '³' => { out.extend([Token::Op('^'), Token::Num(3.0)]); i += 1 }
            '′' | '’' => { out.push(Token::Op('\'')); i += 1 }
            ch if "+-*/^!%()|{}:,√_'".contains(ch) => { out.push(Token::Op(ch)); i += 1 }
            ch => return Err(format!("“{ch}” is not understood")),
        }
    }
    Ok(out)
}

struct Reader<'a> { t: &'a [Token], at: usize, depth: u32, bars: u32, names: &'a dyn Fn(&str) -> bool }

impl Reader<'_> {
    fn peek(&self) -> Option<&Token> { self.t.get(self.at) }
    fn is(&self, op: char) -> bool { self.peek() == Some(&Token::Op(op)) }
    fn take(&mut self, op: char) -> bool { let yes = self.is(op); self.at += usize::from(yes); yes }
    fn close(&mut self, op: char) -> Res<()> {
        // A missing bracket at the very end is as good as there.
        if self.take(op) || self.at == self.t.len() { Ok(()) } else { Err(format!("“{op}” is missing")) }
    }

    fn relation(&mut self) -> Res<Relation> {
        let mut r = Relation { sides: vec![self.sum()?], signs: Vec::new() };
        while let Some(Token::Cmp(c)) = self.peek().cloned() { self.at += 1; r.signs.push(c); r.sides.push(self.sum()?); }
        Ok(r)
    }

    fn sum(&mut self) -> Res<Node> {
        self.depth += 1;
        if self.depth > 100 { return Err("Too many brackets inside each other".into()); }
        let mut left = self.product()?;
        loop {
            if self.take('+') { left = Node::Add(left.into(), self.product()?.into()); }
            else if self.take('-') { left = Node::Sub(left.into(), self.product()?.into()); }
            else { break; }
        }
        self.depth -= 1;
        Ok(left)
    }

    fn product(&mut self) -> Res<Node> {
        let mut left = self.unary()?;
        loop {
            if self.take('*') { left = Node::Mul(left.into(), self.unary()?.into()); }
            else if self.take('/') { left = Node::Div(left.into(), self.unary()?.into()); }
            else if matches!(self.peek(), Some(Token::Name(n)) if ["mod", "nCr", "nPr"].contains(&n.as_str())) && self.t.get(self.at + 1) != Some(&Token::Op('(')) {
                let Some(Token::Name(n)) = self.peek().cloned() else { unreachable!() };
                self.at += 1;
                left = Node::Call(n, 0, vec![left, self.unary()?]);
            }
            else if self.starts() { left = Node::Mul(left.into(), self.power()?.into()); }
            else { return Ok(left); }
        }
    }

    /// Whether something that can be multiplied without a sign follows.
    fn starts(&self) -> bool {
        match self.peek() { Some(Token::Num(_) | Token::Name(_)) => true, Some(Token::Op(o)) => "({√".contains(*o) || *o == '|' && self.bars == 0, _ => false }
    }

    fn unary(&mut self) -> Res<Node> {
        self.depth += 1;
        if self.depth > 100 { return Err("Too many signs".into()); }
        let n = if self.take('-') { Node::Neg(self.unary()?.into()) } else if self.take('+') { self.unary()? } else { self.power()? };
        self.depth -= 1;
        Ok(n)
    }

    fn power(&mut self) -> Res<Node> {
        let base = self.postfix()?;
        if self.take('^') { return Ok(Node::Pow(base.into(), self.unary()?.into())); }
        Ok(base)
    }

    fn postfix(&mut self) -> Res<Node> {
        let mut n = self.primary()?;
        loop { if self.take('!') { n = Node::Factorial(n.into()); } else if self.take('%') { n = Node::Percent(n.into()); } else { return Ok(n); } }
    }

    /// What a function without brackets applies to: `sin 2x + 1` is sin(2x) + 1.
    fn bare(&mut self) -> Res<Node> {
        if self.take('-') { return Ok(Node::Neg(self.bare()?.into())); }
        self.depth += 1;
        if self.depth > 100 { return Err("Too many functions inside each other".into()); }
        let mut n = self.power()?;
        while self.starts() && !matches!(self.peek(), Some(Token::Name(f)) if known(f) || (self.names)(f)) { n = Node::Mul(n.into(), self.power()?.into()); }
        self.depth -= 1;
        Ok(n)
    }

    fn arguments(&mut self) -> Res<Vec<Node>> {
        let bars = std::mem::take(&mut self.bars);
        let mut a = vec![self.sum()?];
        while self.take(',') { if a.len() == MOST_ARGS { return Err("Too many values".into()); } a.push(self.sum()?); }
        self.close(')')?;
        self.bars = bars;
        Ok(a)
    }

    fn primary(&mut self) -> Res<Node> {
        let token = self.peek().cloned().ok_or("Something is missing at the end")?;
        self.at += 1;
        Ok(match token {
            Token::Num(n) => Node::Num(n),
            Token::Name(name) => return self.named(name),
            Token::Op('(') => { let bars = std::mem::take(&mut self.bars); let n = self.sum()?; self.close(')')?; self.bars = bars; n }
            Token::Op('√') => {
                self.depth += 1;
                if self.depth > 100 { return Err("Too many roots inside each other".into()); }
                let n = self.power()?;
                self.depth -= 1;
                Node::Call("sqrt".into(), 0, vec![n])
            }
            Token::Op('|') => { self.bars += 1; let n = self.sum()?; self.close('|')?; self.bars -= 1; Node::Call("abs".into(), 0, vec![n]) }
            Token::Op('{') => {
                let bars = std::mem::take(&mut self.bars);
                let (mut cases, mut rest) = (Vec::new(), None);
                loop {
                    let mut r = self.relation()?;
                    if r.signs.is_empty() { rest = Some(r.sides.remove(0).into()); break; }
                    let value = if self.take(':') { self.sum()? } else { Node::Num(1.0) };
                    cases.push((r, value));
                    if !self.take(',') { break; }
                }
                self.close('}')?;
                self.bars = bars;
                if cases.is_empty() { return Err("A condition such as {x > 0} is missing".into()); }
                Node::Cases(cases, rest)
            }
            Token::Op(o) => return Err(format!("“{}” is not expected here", match o { '*' => '×', '/' => '÷', o => o })),
            Token::Cmp(_) => return Err("A comparison is not expected here".into()),
        })
    }

    fn named(&mut self, name: String) -> Res<Node> {
        let own = (self.names)(&name);
        if !own && !known(&name) { return Ok(Node::Name(name)); }
        if name == "random" { if self.take('(') { self.close(')')?; } return Ok(Node::Call(name, 0, Vec::new())); }
        let mut primes = 0;
        while own && self.take('\'') { primes += 1; }
        // A user's function named without its argument.
        if own && !self.is('(') { return Err(format!("{name} needs a value: {name}(…)")); }
        let base = if name == "log" && self.take('_') { Some(if self.take('(') { let b = self.sum()?; self.close(')')?; b } else { self.primary()? }) } else { None };
        let mut raise = None;
        let mut name = name;
        if !own && self.take('^') {
            let up = self.unary_simple()?;
            if up == Node::Neg(Node::Num(1.0).into()) && one(&format!("a{name}")).is_some() { name = format!("a{name}"); } else { raise = Some(up); }
        }
        let mut args = if self.take('(') { self.arguments()? } else { vec![self.bare()?] };
        if let Some(b) = base { args.push(b); }
        let call = Node::Call(name, primes, args);
        Ok(match raise { Some(up) => Node::Pow(call.into(), up.into()), None => call })
    }
    fn unary_simple(&mut self) -> Res<Node> { if self.take('-') { Ok(Node::Neg(self.primary()?.into())) } else { self.primary() } }
}

/// Read one line. `functions` tells which names the user has defined as functions, and `names` other names longer than a letter.
pub fn read(text: &str, functions: &dyn Fn(&str) -> bool) -> Res<Relation> {
    // Also bounds how deep the tree can get: a long sum leans to the left all the way.
    if text.len() > 2000 { return Err("This is too long".into()); }
    let t = tokens(text, functions)?;
    if t.is_empty() { return Err(String::new()); }
    let mut r = Reader { t: &t, at: 0, depth: 0, bars: 0, names: functions };
    let out = r.relation()?;
    match r.peek() { None => Ok(out), Some(Token::Op(',')) => Err("A comma is not expected here".into()), Some(Token::Op(')')) => Err("There is one “)” too many".into()), Some(_) => Err("This cannot be read to its end".into()) }
}

/// Split at commas that are not inside brackets.
pub fn split(text: &str) -> Vec<&str> {
    let (mut depth, mut from, mut out) = (0, 0, Vec::new());
    for (i, c) in text.char_indices() { match c { '(' | '{' | '[' => depth += 1, ')' | '}' | ']' => depth -= 1, ',' if depth == 0 => { out.push(&text[from..i]); from = i + 1; } _ => {} } }
    out.push(&text[from..]);
    out
}

impl Node {
    /// Every free name in it.
    pub fn names(&self, out: &mut Vec<String>) {
        match self {
            Self::Num(_) => {}
            Self::Name(n) => if !out.contains(n) && !CONSTANTS.iter().any(|c| c.0 == n) { out.push(n.clone()) },
            Self::Neg(a) | Self::Percent(a) | Self::Factorial(a) => a.names(out),
            Self::Add(a, b) | Self::Sub(a, b) | Self::Mul(a, b) | Self::Div(a, b) | Self::Pow(a, b) => { a.names(out); b.names(out); }
            Self::Call(f, _, args) => {
                let mut inner = Vec::new();
                for a in args { a.names(&mut inner); }
                // The running name of a sum is its own business.
                let bound = if RUNNING.contains(&f.as_str()) { match args.get(1) { Some(Node::Name(n)) => Some(n.clone()), _ => None } } else { None };
                for n in inner { if Some(&n) != bound.as_ref() && !out.contains(&n) { out.push(n); } }
            }
            Self::Cases(c, rest) => { for (r, v) in c { r.names(out); v.names(out); } if let Some(r) = rest { r.names(out); } }
        }
    }
}
impl Relation { pub fn names(&self, out: &mut Vec<String>) { for s in &self.sides { s.names(out); } } }

// ---- Computing ----

/// Ready to run: every name is a number, or a place in the list of running values.
#[derive(Clone, Debug)]
pub enum Code {
    Num(f64), Slot(usize),
    Neg(Box<Code>), Add(Box<Code>, Box<Code>), Sub(Box<Code>, Box<Code>), Mul(Box<Code>, Box<Code>), Div(Box<Code>, Box<Code>), Pow(Box<Code>, Box<Code>),
    /// Function with factors for its argument and its result, which convert angles.
    One(fn(f64) -> f64, f64, f64, Box<Code>),
    Many(fn(&[f64]) -> f64, Vec<Code>),
    /// The user's function: its body has its own places. With the number of derivatives.
    Own(Rc<Code>, u32, Vec<Code>),
    Sum(Box<Code>, Box<Code>, Box<Code>, bool), Integral(Box<Code>, Box<Code>, Box<Code>),
    Cases(Vec<(Vec<Code>, Vec<Cmp>, Code)>, Option<Box<Code>>),
    Random,
}

#[derive(Clone, Debug)]
pub struct Function { pub params: Vec<String>, pub body: Node }

/// What names mean.
pub struct Scope { pub values: HashMap<String, f64>, pub functions: HashMap<String, Function>, pub angle: Angle,
    /// Functions that are ready; `None` while one is being compiled.
    ready: RefCell<HashMap<String, Option<Rc<Code>>>> }
impl Scope { pub fn new(angle: Angle) -> Self { Self { values: HashMap::new(), functions: HashMap::new(), angle, ready: RefCell::default() } } }

impl Scope {
    /// `places` are the names that get their value only when the code runs.
    pub fn compile(&self, n: &Node, places: &[String]) -> Res<Code> { self.go(n, &mut places.to_vec()) }

    fn function(&self, name: &str, f: &Function) -> Res<Rc<Code>> {
        match self.ready.borrow().get(name) { Some(Some(c)) => return Ok(c.clone()), Some(None) => return Err(format!("{name} uses itself")), None => {} }
        self.ready.borrow_mut().insert(name.into(), None);
        let code = self.go(&f.body, &mut f.params.clone());
        self.ready.borrow_mut().remove(name);
        let code = Rc::new(code?);
        self.ready.borrow_mut().insert(name.into(), Some(code.clone()));
        Ok(code)
    }

    fn go(&self, n: &Node, places: &mut Vec<String>) -> Res<Code> {
        let mut two = |a: &Node, b: &Node| -> Res<(Box<Code>, Box<Code>)> { Ok((self.go(a, places)?.into(), self.go(b, places)?.into())) };
        Ok(match n {
            Node::Num(v) => Code::Num(*v),
            Node::Name(name) => match places.iter().rposition(|p| p == name) {
                Some(i) => Code::Slot(i),
                None => Code::Num(self.values.get(name).copied().or_else(|| CONSTANTS.iter().find(|c| c.0 == name).map(|c| c.1)).ok_or_else(|| format!("“{name}” is not defined"))?),
            },
            Node::Neg(a) => Code::Neg(self.go(a, places)?.into()),
            // 200 + 10% is 220, as on every pocket calculator.
            Node::Add(a, b) if matches!(**b, Node::Percent(_)) => { let (a, b) = two(a, b)?; Code::Add(a.clone(), Code::Mul(a, b).into()) }
            Node::Sub(a, b) if matches!(**b, Node::Percent(_)) => { let (a, b) = two(a, b)?; Code::Sub(a.clone(), Code::Mul(a, b).into()) }
            Node::Add(a, b) => { let (a, b) = two(a, b)?; Code::Add(a, b) } Node::Sub(a, b) => { let (a, b) = two(a, b)?; Code::Sub(a, b) }
            Node::Mul(a, b) => { let (a, b) = two(a, b)?; Code::Mul(a, b) } Node::Div(a, b) => { let (a, b) = two(a, b)?; Code::Div(a, b) }
            Node::Pow(a, b) => { let (a, b) = two(a, b)?; Code::Pow(a, b) }
            Node::Percent(a) => Code::Div(self.go(a, places)?.into(), Code::Num(100.0).into()),
            Node::Factorial(a) => Code::One(|x| gamma(x + 1.0), 1.0, 1.0, self.go(a, places)?.into()),
            Node::Cases(cases, rest) => {
                let mut out = Vec::new();
                for (r, v) in cases { let mut sides = Vec::new(); for s in &r.sides { sides.push(self.go(s, places)?); } out.push((sides, r.signs.clone(), self.go(v, places)?)); }
                Code::Cases(out, match rest { Some(r) => Some(self.go(r, places)?.into()), None => None })
            }
            Node::Call(name, primes, args) => {
                if let Some(f) = self.functions.get(name) {
                    if args.len() != f.params.len() { return Err(format!("{name} takes {} value{}", f.params.len(), if f.params.len() == 1 { "" } else { "s" })); }
                    if *primes > 3 || *primes > 0 && args.len() != 1 { return Err(format!("{name} cannot be differentiated like this")); }
                    let body = self.function(name, f)?;
                    let mut a = Vec::new();
                    for x in args { a.push(self.go(x, places)?); }
                    return Ok(Code::Own(body, *primes, a));
                }
                if name == "random" { return Ok(Code::Random); }
                if RUNNING.contains(&name.as_str()) {
                    let [body, Node::Name(run), from, to] = &args[..] else { return Err(format!("Write {name}(n^2, n, 1, 10): the expression, its variable, from, to")) };
                    let (from, to) = (self.go(from, places)?.into(), self.go(to, places)?.into());
                    places.push(run.clone());
                    let body = self.go(body, places);
                    places.pop();
                    let body = body?.into();
                    return Ok(if name == "int" { Code::Integral(body, from, to) } else { Code::Sum(body, from, to, name == "prod") });
                }
                let mut a = Vec::new();
                for x in args { a.push(self.go(x, places)?); }
                if let Some(f) = one(name) {
                    if a.len() != 1 { return Err(format!("{name} takes one value")); }
                    let unit = self.angle.unit();
                    let forward = ["sin", "cos", "tan", "sec", "csc", "cot"].contains(&name.as_str());
                    let back = ["asin", "acos", "atan", "asec", "acsc", "acot"].contains(&name.as_str());
                    // Whole right angles: tan 90° has no value, and sin 180° is 0.
                    let a = Box::new(a.remove(0));
                    if forward && self.angle != Angle::Rad { return Ok(Code::Many(degree_function(name), vec![*a, Code::Num(if self.angle == Angle::Deg { 90.0 } else { 100.0 })])); }
                    return Ok(Code::One(f, 1.0, if back { 1.0 / unit } else { 1.0 }, a));
                }
                let (least, most, f) = many(name).ok_or_else(|| format!("“{name}” is not defined"))?;
                if a.len() < least || a.len() > most { return Err(format!("{name} takes {}", if least == most { format!("{least} values") } else { format!("{least} or more values") })); }
                if name == "atan2" && self.angle != Angle::Rad { return Ok(Code::Div(Code::Many(f, a).into(), Code::Num(self.angle.unit()).into())); }
                Code::Many(f, a)
            }
        })
    }

    /// The value of a line without unknowns.
    pub fn value(&self, text: &str) -> Res<f64> {
        let r = read(text, &|n| self.functions.contains_key(n))?;
        if !r.signs.is_empty() { return Err("Only the graph modes take equations".into()); }
        Ok(self.compile(&r.sides[0], &[])?.eval(&mut Vec::new()))
    }
}

/// Sine and its relatives of an angle given in parts of a right angle, exact at whole ones.
fn degree_function(name: &str) -> fn(&[f64]) -> f64 {
    fn sc(a: &[f64]) -> (f64, f64) {
        let q = a[0] / a[1];
        let turn = q.rem_euclid(4.0);
        if turn.fract() == 0.0 { return [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][turn as usize % 4]; }
        (turn * std::f64::consts::FRAC_PI_2).sin_cos()
    }
    fn over(a: f64, b: f64) -> f64 { if b == 0.0 { f64::NAN } else { a / b } }
    match name { "sin" => |a| sc(a).0, "cos" => |a| sc(a).1, "tan" => |a| { let (s, c) = sc(a); over(s, c) }, "sec" => |a| over(1.0, sc(a).1), "csc" => |a| over(1.0, sc(a).0), _ => |a| { let (s, c) = sc(a); over(c, s) } }
}

/// 0.1 + 0.2 - 0.3 is nothing, not 5.6e-17: what is left of two nearly equal numbers after rounding.
fn settle(sum: f64, a: f64, b: f64) -> f64 { if sum != 0.0 && sum.abs() < 4e-16 * a.abs().max(b.abs()) { 0.0 } else { sum } }

impl Code {
    pub fn eval(&self, s: &mut Vec<f64>) -> f64 {
        match self {
            Self::Num(v) => *v,
            Self::Slot(i) => s[*i],
            Self::Neg(a) => -a.eval(s),
            Self::Add(a, b) => { let (a, b) = (a.eval(s), b.eval(s)); settle(a + b, a, b) }
            Self::Sub(a, b) => { let (a, b) = (a.eval(s), b.eval(s)); settle(a - b, a, b) }
            Self::Mul(a, b) => a.eval(s) * b.eval(s),
            Self::Div(a, b) => a.eval(s) / b.eval(s),
            Self::Pow(a, b) => power(a.eval(s), b.eval(s)),
            Self::One(f, before, after, a) => f(a.eval(s) * before) * after,
            Self::Many(f, a) => {
                let mut few = [0.0; 4];
                if a.len() <= 4 { for (v, c) in few.iter_mut().zip(a) { *v = c.eval(s); } f(&few[..a.len()]) } else { let all: Vec<f64> = a.iter().map(|c| c.eval(s)).collect(); f(&all) }
            }
            Self::Own(body, primes, a) => {
                let mut own: Vec<f64> = a.iter().map(|c| c.eval(s)).collect();
                if *primes == 0 { body.eval(&mut own) } else { derivative(&mut |x| body.eval(&mut vec![x]), own[0], *primes) }
            }
            Self::Sum(body, from, to, product) => {
                let (from, to) = (from.eval(s).round(), to.eval(s).round());
                if !(to - from).is_finite() || to - from > 100_000.0 { return f64::NAN; }
                let mut total = if *product { 1.0 } else { 0.0 };
                let mut n = from;
                while n <= to { s.push(n); let v = body.eval(s); s.pop(); if *product { total *= v } else { total += v } n += 1.0; }
                total
            }
            Self::Integral(body, from, to) => { let (a, b) = (from.eval(s), to.eval(s)); integral(&mut |x| { s.push(x); let v = body.eval(s); s.pop(); v }, a, b) }
            Self::Cases(cases, rest) => {
                for (sides, signs, value) in cases {
                    let mut left = sides[0].eval(s);
                    if signs.iter().zip(&sides[1..]).all(|(sign, side)| { let right = side.eval(s); let ok = sign.holds(left, right); left = right; ok }) { return value.eval(s); }
                }
                rest.as_ref().map_or(f64::NAN, |r| r.eval(s))
            }
            Self::Random => {
                thread_local!(static SEED: std::cell::Cell<u64> = std::cell::Cell::new(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64 | 1)));
                // xorshift64*
                let mut x = SEED.get();
                x ^= x >> 12; x ^= x << 25; x ^= x >> 27;
                SEED.set(x);
                (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
            }
        }
    }
    /// With one running value.
    pub fn at(&self, x: f64) -> f64 { self.eval(&mut vec![x]) }
    #[cfg(test)]
    pub fn at2(&self, x: f64, y: f64) -> f64 { self.eval(&mut vec![x, y]) }
}

pub fn derivative(f: &mut dyn FnMut(f64) -> f64, x: f64, times: u32) -> f64 {
    let size = x.abs().max(1.0);
    match times {
        // Five points: good to about ten digits.
        1 => { let h = 1e-3 * size; (f(x - 2.0 * h) - 8.0 * f(x - h) + 8.0 * f(x + h) - f(x + 2.0 * h)) / (12.0 * h) }
        2 => { let h = 5e-3 * size; (-f(x - 2.0 * h) + 16.0 * f(x - h) - 30.0 * f(x) + 16.0 * f(x + h) - f(x + 2.0 * h)) / (12.0 * h * h) }
        _ => { let h = 2e-2 * size; (f(x + 2.0 * h) - 2.0 * f(x + h) + 2.0 * f(x - h) - f(x - 2.0 * h)) / (2.0 * h * h * h) }
    }
}

/// Simpson's rule, finer where it matters.
pub fn integral(f: &mut dyn FnMut(f64) -> f64, a: f64, b: f64) -> f64 {
    if a == b { return 0.0; }
    if !a.is_finite() || !b.is_finite() { return f64::NAN; }
    // At an end where the function has no value, such as 1/√x at 0, start a hair further in.
    let hair = (b - a) * 1e-12;
    let mut g = |x: f64| { let v = f(x); if v.is_finite() { v } else { let w = f(x + hair); if w.is_finite() { w } else { f(x - hair) } } };
    #[allow(clippy::too_many_arguments)] // Values that are known already are not computed again.
    fn part(g: &mut dyn FnMut(f64) -> f64, a: f64, fa: f64, m: f64, fm: f64, b: f64, fb: f64, whole: f64, eps: f64, depth: u32) -> f64 {
        let (l, r) = ((a + m) / 2.0, (m + b) / 2.0);
        let (fl, fr) = (g(l), g(r));
        let (left, right) = ((m - a) / 6.0 * (fa + 4.0 * fl + fm), (b - m) / 6.0 * (fm + 4.0 * fr + fb));
        let off = left + right - whole;
        if depth == 0 || off.abs() <= 15.0 * eps || !off.is_finite() { return left + right + off / 15.0; }
        part(g, a, fa, l, fl, m, fm, left, eps / 2.0, depth - 1) + part(g, m, fm, r, fr, b, fb, right, eps / 2.0, depth - 1)
    }
    // Several pieces to begin with, so that a wave is not mistaken for a line.
    const PIECES: usize = 32;
    (0..PIECES).map(|i| {
        let (l, r) = (a + (b - a) * i as f64 / PIECES as f64, a + (b - a) * (i + 1) as f64 / PIECES as f64);
        let m = (l + r) / 2.0;
        let (fl, fm, fr) = (g(l), g(m), g(r));
        part(&mut g, l, fl, m, fm, r, fr, (r - l) / 6.0 * (fl + 4.0 * fm + fr), 1e-12, 18)
    }).sum()
}

/// A number as people write it: up to `digits` places that count, without the noise behind them.
pub fn show(v: f64, digits: usize) -> String {
    if v.is_nan() { return "Undefined".into(); }
    if v.is_infinite() { return if v > 0.0 { "∞".into() } else { "−∞".into() }; }
    if v == 0.0 { return "0".into(); }
    let text = format!("{:.*e}", digits - 1, v.abs());
    let (mantissa, exponent) = text.split_once('e').expect("this format has one");
    let exponent: i32 = exponent.parse().expect("a number");
    let trim = |t: &str| if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t.to_string() };
    let sign = if v < 0.0 { "−" } else { "" };
    if !(-6..15).contains(&exponent) { return format!("{sign}{}×10^{}", trim(mantissa), if exponent < 0 { format!("−{}", -exponent) } else { exponent.to_string() }); }
    let places = (digits as i32 - 1 - exponent).max(0) as usize;
    // Rounding once, from the shortened digits, and not a second time from the original.
    let short: f64 = text.parse().expect("just written");
    format!("{sign}{}", trim(&format!("{short:.places$}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(t: &str) -> String { match Scope::new(Angle::Rad).value(t) { Ok(v) => show(v, 12), Err(e) => format!("! {e}") } }
    fn deg(t: &str) -> String { show(Scope::new(Angle::Deg).value(t).unwrap(), 12) }

    #[test]
    fn arithmetic() {
        for (t, r) in [("2+3*4", "14"), ("0.1+0.2", "0.3"), ("0.1+0.2-0.3", "0"), ("2^3^2", "512"), ("-3^2", "−9"), ("(-3)^2", "9"), ("10/4", "2.5"), ("7 mod 3", "1"), ("-7 mod 3", "2"), ("200+10%", "220"), ("200−10%", "180"), ("50%", "0.5"), ("200×10%", "20"),
            ("1/3", "0.333333333333"), ("2^64", "1.84467440737×10^19"), ("1e-9", "1×10^−9"), ("1.5E3", "1500"), ("2(3+4)", "14"), ("(1+2)(3+4", "21"), ("√16+√9", "7"), ("√(2)²", "2"), ("5!", "120"), ("3!!", "720"), ("|−3|+|2|", "5"), ("2|−3|", "6"), ("||−2|−5|", "3"),
            ("8÷2(2+2)", "16"), ("1.84467440737×10^19", "1.84467440737×10^19"), ("−2.5", "−2.5"), ("2**3", "8"), ("(−8)^(1/3)", "−2"), ("3²+4²", "25"), ("999999999999999", "1×10^15"), ("123456789012", "123456789012")] { assert_eq!(v(t), r, "{t}"); }
    }

    #[test]
    fn functions() {
        for (t, r) in [("sin(pi/6)", "0.5"), ("sin pi/2", "0"), ("2sin(0)+1", "1"), ("sin^2(1)+cos^2(1)", "1"), ("sin^-1(1)", "1.57079632679"), ("ln e", "1"), ("log 1000", "3"), ("log_2(8)", "3"), ("log_2 8", "3"), ("log(8,2)", "3"), ("max(1,5,3)", "5"), ("gcd(12,18)", "6"), ("lcm(4,6)", "12"),
            ("nCr(5,2)", "10"), ("5 nCr 2", "10"), ("nPr(5,2)", "20"), ("cbrt(27)", "3"), ("root(3,−8)", "−2"), ("sum(n^2,n,1,10)", "385"), ("prod(n,n,1,5)", "120"), ("int(x^2,x,0,3)", "9"), ("int(sin x,x,0,pi)", "2"), ("gamma(0.5)^2", "3.14159265359"), ("floor(−1.5)", "−2"),
            ("mean(1,2,6)", "3"), ("median(5,1,3,2)", "2.5"), ("2pi", "6.28318530718"), ("πe", "8.53973422267"), ("arctan(1)", "0.785398163397"), ("{2>1: 5, 7}", "5"), ("{1<0: 5, 7}", "7"), ("1/0", "∞"), ("√(−1)", "Undefined"), ("tanh 0", "0")] { assert_eq!(v(t), r, "{t}"); }
        for (t, r) in [("sin 30", "0.5"), ("tan 90", "Undefined"), ("sin 180", "0"), ("cos 60", "0.5"), ("asin 1", "90"), ("tan 45", "1")] { assert_eq!(deg(t), r, "{t}"); }
    }

    #[test]
    fn mistakes_are_explained() {
        for (t, part) in [("2+", "missing"), ("2+*3", "not expected"), ("(2))", "too many"), ("foo", "not defined"), ("2$", "not understood"), ("1.2.3", "not a number"), ("sin(1,2)", "one value"), ("x=2", "equations"), ("sum(3)", "Write")] { let r = v(t); assert!(r.starts_with("! ") && r.contains(part), "{t}: {r}"); }
        // Neither endless nesting nor length ends the program.
        assert!(v(&"(".repeat(5000)).starts_with('!') && v(&"-".repeat(5000)).starts_with('!') && v(&"sin ".repeat(4000)).starts_with('!') && v(&"√".repeat(5000)).starts_with('!') && v(&"2^".repeat(5000)).starts_with('!'));
    }

    #[test]
    fn users_own_names() {
        let mut s = Scope::new(Angle::Rad);
        s.values.insert("a_1".into(), 4.0);
        s.functions.insert("f".into(), Function { params: vec!["x".into()], body: read("x^3", &|_| false).unwrap().sides.remove(0) });
        assert_eq!(show(s.value("f(2)+a_1").unwrap(), 10), "12");
        assert_eq!(show(s.value("f'(2)").unwrap(), 8), "12");
        assert_eq!(show(s.value("f''(2)").unwrap(), 6), "12");
        s.functions.insert("g".into(), Function { params: vec!["x".into()], body: read("g(x)", &|n| n == "g").unwrap().sides.remove(0) });
        assert!(s.value("g(1)").unwrap_err().contains("itself"));
        let mut names = Vec::new();
        read("abx + sum(n b,n,1,3) + sinx", &|_| false).unwrap().names(&mut names);
        assert_eq!(names, ["a", "b", "x"]);
    }

    #[test]
    fn splits_at_outer_commas() { assert_eq!(split("(1,2),(3,4)"), ["(1,2)", "(3,4)"]); }
}
