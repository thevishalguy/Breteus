//! What the lines of the graph lab mean: curves, areas, points, functions, sliders and values, as in online graphing calculators.
use crate::{expr::{Angle, Cmp, Code, Function, Node, Scope, read, split}, plot::Kind};

#[derive(Debug)]
pub enum Meaning {
    Nothing,
    Draw(Kind),
    /// A result without a picture.
    Value(f64),
    /// `a = 3`: a name that can be changed with a slider.
    Slider(f64),
    /// Names that have no value yet.
    Missing(Vec<String>),
    Wrong(String),
}

const AXES: [&str; 4] = ["x", "y", "t", "theta"];

/// `f(x) = …` or `a = …`: the name, its parameters and the text behind the equals sign.
fn definition(line: &str) -> Option<(String, Vec<String>, &str)> {
    let (left, right) = line.split_once('=')?;
    if right.starts_with('=') || left.ends_with(['<', '>', '≤', '≥']) { return None; }
    let left = left.trim();
    let (name, params) = match left.split_once('(') { Some((n, p)) => (n.trim(), p.trim().strip_suffix(')')?.split(',').map(|p| p.trim().to_string()).collect()), None => (left, Vec::new()) };
    // One letter, perhaps with an index: a, f, a_1.
    let ok = |n: &str| { let mut c = n.chars(); c.next().is_some_and(char::is_alphabetic) && match c.next() { None => true, Some('_') => n.len() > 2 && c.all(char::is_alphanumeric), _ => false } };
    if !ok(name) || !params.iter().all(|p| ok(p) || p == "theta") { return None; }
    // y = 2x and r = 3 are curves, and e and π keep their values.
    if ["x", "y", "r", "t", "e", "π", "θ", "τ", "φ"].contains(&name) { return None; }
    Some((name.into(), params, right))
}

/// `(a, b)`: the texts of both parts.
fn pair(text: &str) -> Option<(&str, &str)> {
    let inner = text.trim().strip_prefix('(')?.strip_suffix(')')?;
    // (1,2)(3,4) is not one pair.
    let mut depth = 0;
    for c in inner.chars() { match c { '(' => depth += 1, ')' => depth -= 1, _ => {} } if depth < 0 { return None; } }
    match split(inner)[..] { [a, b] => Some((a, b)), _ => None }
}

pub fn understand(lines: &[String], angle: Angle) -> Vec<Meaning> {
    let mut scope = Scope::new(angle);
    let definitions: Vec<_> = lines.iter().map(|l| definition(l)).collect();
    let functions: Vec<String> = definitions.iter().flatten().filter(|d| !d.1.is_empty()).map(|d| d.0.clone()).collect();
    let is_function = |n: &str| functions.iter().any(|f| f == n);
    let mut wrong: Vec<Option<String>> = vec![None; lines.len()];
    let mut open: Vec<(usize, String, Node)> = Vec::new();
    for (i, d) in definitions.iter().enumerate() {
        let Some((name, params, right)) = d else { continue };
        if definitions[..i].iter().flatten().any(|e| e.0 == *name) { wrong[i] = Some(format!("{name} is defined twice")); continue; }
        match read(right, &is_function) {
            Err(e) => wrong[i] = Some(e),
            Ok(r) if !r.signs.is_empty() => wrong[i] = Some("One = is enough here".into()),
            Ok(mut r) => { let body = r.sides.remove(0); if params.is_empty() { open.push((i, name.clone(), body)); } else { scope.functions.insert(name.clone(), Function { params: params.clone(), body }); } }
        }
    }
    // Values may use each other in any order, so this goes round until nothing new comes out.
    loop {
        let before = open.len();
        open.retain(|(_, name, body)| match scope.compile(body, &[]) { Ok(c) => { scope.values.insert(name.clone(), c.eval(&mut Vec::new())); false } Err(_) => true });
        if open.is_empty() || open.len() == before { break; }
    }
    lines.iter().enumerate().map(|(i, line)| {
        if let Some(e) = &wrong[i] { return Meaning::Wrong(e.clone()); }
        let line = line.trim();
        if line.is_empty() || line.starts_with(['"', '#']) { return Meaning::Nothing; }
        meaning(line, definitions[i].as_ref(), &scope, &is_function).unwrap_or_else(|m| m)
    }).collect()
}

/// Both results are meanings; the error is one that ends the search early.
fn meaning(line: &str, definition: Option<&(String, Vec<String>, &str)>, scope: &Scope, is_function: &dyn Fn(&str) -> bool) -> Result<Meaning, Meaning> {
    let wrong = |e: String| Meaning::Wrong(e);
    let missing = |names: &[String], places: &[&str]| -> Result<(), Meaning> {
        let m: Vec<String> = names.iter().filter(|n| !places.contains(&n.as_str()) && !scope.values.contains_key(*n)).cloned().collect();
        if m.is_empty() { Ok(()) } else if let Some(a) = m.iter().find(|n| AXES.contains(&n.as_str()) || *n == "r") { Err(Meaning::Wrong(format!("“{a}” does not fit here"))) } else { Err(Meaning::Missing(m)) }
    };
    let compile = |n: &Node, places: &[&str]| -> Result<Code, Meaning> {
        let mut names = Vec::new();
        n.names(&mut names);
        missing(&names, places)?;
        scope.compile(n, &places.iter().map(|p| p.to_string()).collect::<Vec<_>>()).map_err(wrong)
    };

    if let Some((name, params, _)) = definition {
        if params.is_empty() {
            let r = read(line.split_once('=').expect("it is a definition").1, is_function).map_err(wrong)?;
            let plain = match &r.sides[0] { Node::Num(v) => Some(*v), Node::Neg(n) => if let Node::Num(v) = **n { Some(-v) } else { None }, _ => None };
            if let Some(v) = plain { return Ok(Meaning::Slider(v)); }
            compile(&r.sides[0], &[])?;
            return Ok(scope.values.get(name).map_or_else(|| Meaning::Wrong(format!("{name} depends on itself")), |v| Meaning::Value(*v)));
        }
        let body = &scope.functions[name].body;
        let places: Vec<&str> = params.iter().map(String::as_str).collect();
        let code = compile(body, &places)?;
        // Whatever its variable is called, one of them makes a curve.
        return Ok(if params.len() == 1 { Meaning::Draw(Kind::Y(code)) } else { Meaning::Nothing });
    }

    // Points, or a point that runs with t. A condition in braces behind it sets the range.
    if line.starts_with('(') {
        let (points, range) = match line.rfind('{') { Some(i) if line.ends_with('}') && i > 0 => (line[..i].trim(), Some(&line[i + 1..line.len() - 1])), _ => (line, None) };
        let pairs: Option<Vec<_>> = split(points).into_iter().map(pair).collect();
        if let Some(pairs) = pairs {
            let part = |t: &str| read(t, is_function).map_err(wrong).and_then(|mut r| if r.signs.is_empty() { Ok(r.sides.remove(0)) } else { Err(Meaning::Wrong("A point takes two numbers".into())) });
            let nodes = pairs.iter().map(|(a, b)| Ok((part(a)?, part(b)?))).collect::<Result<Vec<_>, Meaning>>()?;
            let uses_t = |n: &Node| { let mut names = Vec::new(); n.names(&mut names); names.iter().any(|n| n == "t") };
            if let [(a, b)] = &nodes[..] && (uses_t(a) || uses_t(b)) {
                let mut from_to = (0.0, 1.0);
                if let Some(text) = range {
                    let r = read(text, is_function).map_err(wrong)?;
                    let [low, Node::Name(t), high] = &r.sides[..] else { return Err(Meaning::Wrong("Write the range as {0 < t < 5}".into())) };
                    if t != "t" || !r.signs.iter().all(|s| matches!(s, Cmp::Lt | Cmp::Le)) { return Err(Meaning::Wrong("Write the range as {0 < t < 5}".into())); }
                    from_to = (compile(low, &[])?.eval(&mut Vec::new()), compile(high, &[])?.eval(&mut Vec::new()));
                }
                return Ok(Meaning::Draw(Kind::Param(compile(a, &["t"])?, compile(b, &["t"])?, from_to)));
            }
            if range.is_none() {
                let all = nodes.iter().map(|(a, b)| Ok((compile(a, &[])?.eval(&mut Vec::new()), compile(b, &[])?.eval(&mut Vec::new())))).collect::<Result<Vec<_>, Meaning>>()?;
                return Ok(Meaning::Draw(Kind::Points(all)));
            }
        }
    }

    let r = read(line, is_function).map_err(wrong)?;
    let mut names = Vec::new();
    r.names(&mut names);
    let has = |n: &str| names.iter().any(|m| m == n);
    let side = |i: usize| { let mut n = Vec::new(); r.sides[i].names(&mut n); n };
    if r.signs.is_empty() {
        let n = &r.sides[0];
        if has("x") && has("y") { return Err(Meaning::Wrong("Add = to make an equation".into())); }
        if has("x") { return Ok(Meaning::Draw(Kind::Y(compile(n, &["x"])?))); }
        if has("theta") { return Ok(Meaning::Draw(Kind::Polar(compile(n, &["theta"])?, TURNS))); }
        return Ok(Meaning::Value(compile(n, &[])?.eval(&mut Vec::new())));
    }
    if r.signs == [Cmp::Eq] {
        let alone = |i: usize, n: &str| r.sides[i] == Node::Name(n.into()) && !side(1 - i).iter().any(|m| m == n);
        for i in [0, 1] {
            let other = &r.sides[1 - i];
            if alone(i, "y") { return Ok(Meaning::Draw(Kind::Y(compile(other, &["x"])?))); }
            if alone(i, "r") && !scope.values.contains_key("r") { return Ok(Meaning::Draw(Kind::Polar(compile(other, &["theta"])?, TURNS))); }
        }
        for i in [0, 1] { if alone(i, "x") { return Ok(Meaning::Draw(Kind::X(compile(&r.sides[1 - i], &["y"])?))); } }
    }
    if !has("x") && !has("y") { missing(&names, &[])?; return Err(Meaning::Wrong("There is no x or y to draw".into())); }
    let sides = r.sides.iter().map(|s| compile(s, &["x", "y"])).collect::<Result<Vec<_>, Meaning>>()?;
    Ok(Meaning::Draw(Kind::Relation(sides, r.signs)))
}

/// Six turns are enough for every rose and a fair piece of a spiral.
const TURNS: (f64, f64) = (0.0, 12.0 * std::f64::consts::PI);

pub const EXAMPLES: [(&str, &[&str]); 7] = [
    ("Sliders", &["y = a sin(b x + c)", "a = 2", "b = 1", "c = 0"]),
    ("Circle and ring", &["x^2 + y^2 = 9", "4 < (x-5)^2 + y^2 < 6"]),
    ("Heart", &["(x^2 + y^2 - 5)^3 = 5 x^2 y^3"]),
    ("Rose", &["r = 4 sin(k theta)", "k = 5"]),
    ("Curve with t", &["(4 sin(3t), 3 cos(2t)) {0 < t < 2pi}"]),
    ("Slope of a function", &["f(x) = x^3/8 - x", "y = f'(x)", "y = f'(a)(x - a) + f(a)", "a = 1", "(a, f(a))"]),
    ("Function in pieces", &["y = {x < -1: -x - 2, x < 1: x^3, 2 - x}", "y < -3 {-4 < x < 4}"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(lines: &[&str]) -> Vec<String> {
        understand(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>(), Angle::Rad).into_iter().map(|m| match m {
            Meaning::Nothing => "-".into(), Meaning::Value(v) => format!("={v}"), Meaning::Slider(v) => format!(":{v}"), Meaning::Missing(n) => format!("?{}", n.join(",")), Meaning::Wrong(e) => format!("!{e}"),
            Meaning::Draw(k) => match k { Kind::Y(c) => format!("y(2)={}", c.at(2.0)), Kind::X(c) => format!("x(2)={}", c.at(2.0)), Kind::Polar(c, _) => format!("r(0)={}", c.at(0.0)), Kind::Param(a, b, r) => format!("p(0)={},{} {}..{}", a.at(0.0), b.at(0.0), r.0, r.1.round()), Kind::Points(p) => format!("{p:?}"), Kind::Relation(s, c) => format!("{} sides {c:?} {}", s.len(), s[0].at2(1.0, 2.0)) },
        }).collect()
    }

    #[test]
    fn lines_mean_what_people_expect() {
        for (line, m) in [("y=2x+1", "y(2)=5"), ("x^2", "y(2)=4"), ("x = y^2", "x(2)=4"), ("x=3", "x(2)=3"), ("x^2+y^2=9", "2 sides [Eq] 5"), ("y<x", "2 sides [Lt] 2"), ("1<x^2+y^2<4", "3 sides [Lt, Lt] 1"), ("(1,2)", "[(1.0, 2.0)]"), ("(1,2),(3,2*2)", "[(1.0, 2.0), (3.0, 4.0)]"),
            ("r=2cos theta", "r(0)=2"), ("r = 3", "r(0)=3"), ("(cos t, sin t)", "p(0)=1,0 0..1"), ("(cos t, sin t){0<t<2pi}", "p(0)=1,0 0..6"), ("2+3", "=5"), ("", "-"), ("\"a note", "-"), ("a x", "?a"), ("y=a x+b_1", "?a,b_1"), ("(1+2)*3", "=9"), ("(x-1)(x+1)", "y(2)=3"), ("y=x^2{0<x<3}", "y(2)=4"), ("2y=x", "x(2)=4"), ("2y=x+1", "2 sides [Eq] 4")] { assert_eq!(kinds(&[line]), [m], "{line}"); }
        for bad in ["x+y", "y=t", "3=4", "y=2+", "(cos t, 1){t>1}"] { assert!(kinds(&[bad])[0].starts_with('!'), "{bad}: {:?}", kinds(&[bad])); }
    }

    #[test]
    fn lines_use_each_other() {
        assert_eq!(kinds(&["y=a x", "a=b+1", "b=2"]), ["y(2)=6", "=3", ":2"]);
        assert_eq!(kinds(&["f(x)=x^2", "g(u)=f(u)+c", "c=-1", "g(3)", "h(a,b)=a+b", "y=h(x,1)"]), ["y(2)=4", "y(2)=3", ":-1", "=8", "-", "y(2)=3"]);
        assert!(kinds(&["a=1", "a=2"])[1].contains("twice"));
        assert!(kinds(&["a=b", "b=a"])[0].starts_with(['!', '?']));
        assert!(kinds(&["f(x)=f(x)"])[0].contains("itself"));
    }

    #[test]
    fn the_examples_work() {
        for (name, lines) in EXAMPLES { for (l, k) in lines.iter().zip(kinds(lines)) { assert!(!k.starts_with(['!', '?', '-']), "{name}: {l}: {k}"); } }
    }
}
