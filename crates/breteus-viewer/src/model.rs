//! 3D models: reads Wavefront (.obj), Collada (.dae) and USD (.usdz, .usdc, .usda) into plain triangles.
use openusd::{sdf::Value, usd::{Prim, Stage}};
use std::{collections::HashMap, path::Path};

pub type Point = [f32; 3];
/// Row vectors, as USD uses them: a point is multiplied from the left.
type Matrix = [[f64; 4]; 4];

#[derive(Clone, Debug, Default)]
pub struct Model { pub triangles: Vec<[Point; 3]>, pub parts: usize }

const LIMIT: usize = 2_000_000;
const ONE: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]];

fn times(a: &Matrix, b: &Matrix) -> Matrix { std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| a[r][k] * b[k][c]).sum())) }
fn moved(p: Point, m: &Matrix) -> Point { let p = p.map(f64::from); std::array::from_fn(|c| (p[0] * m[0][c] + p[1] * m[1][c] + p[2] * m[2][c] + m[3][c]) as f32) }
fn translation(t: [f64; 3]) -> Matrix { let mut m = ONE; m[3][..3].copy_from_slice(&t); m }
fn scaling(s: [f64; 3]) -> Matrix { let mut m = ONE; for i in 0..3 { m[i][i] = s[i]; } m }
/// Turn around an axis by degrees.
fn rotation(axis: [f64; 3], degrees: f64) -> Matrix {
    let length = axis.iter().map(|a| a * a).sum::<f64>().sqrt().max(1e-12);
    let [x, y, z] = axis.map(|a| a / length);
    let (s, c) = degrees.to_radians().sin_cos();
    let t = 1. - c;
    [[t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0.], [t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0.], [t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0.], [0., 0., 0., 1.]]
}

impl Model {
    /// Add one flat face with any number of corners.
    fn face(&mut self, corners: &[Point]) {
        for i in 2..corners.len() { if self.triangles.len() < LIMIT { self.triangles.push([corners[0], corners[i - 1], corners[i]]); } }
    }
    fn done(self) -> Result<Self, String> { if self.triangles.is_empty() { Err("There is no surface in this model.".into()) } else { Ok(self) } }
}

pub fn read(path: &Path, ending: &str) -> Result<Model, String> {
    match ending {
        "obj" => obj(&String::from_utf8_lossy(&std::fs::read(path).map_err(|e| e.to_string())?)),
        "dae" => dae(&std::fs::read_to_string(path).map_err(|e| e.to_string())?),
        _ => usd(path),
    }
}

fn obj(text: &str) -> Result<Model, String> {
    let (mut points, mut model): (Vec<Point>, _) = (Vec::new(), Model { parts: 0, ..Model::default() });
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("v") => { let v: Vec<f32> = words.take(3).filter_map(|w| w.parse().ok()).collect(); if let [x, y, z] = v[..] { points.push([x, y, z]); } }
            Some("o" | "g") => model.parts += 1,
            Some("f") => {
                // Counted from 1; negative numbers count back from the latest point.
                let at = |w: &str| { let n: i64 = w.split('/').next()?.parse().ok()?; points.get(if n < 0 { points.len() as i64 + n } else { n - 1 } as usize).copied() };
                let corners: Vec<Point> = words.filter_map(at).collect();
                model.face(&corners);
            }
            _ => {}
        }
    }
    model.parts = model.parts.max(1);
    model.done()
}

fn dae(text: &str) -> Result<Model, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    let ids: HashMap<&str, roxmltree::Node> = doc.descendants().filter_map(|n| Some((n.attribute("id")?, n))).collect();
    let target = |n: roxmltree::Node, a: &str| n.attribute(a).and_then(|s| ids.get(s.trim_start_matches('#')).copied());
    let numbers = |n: Option<roxmltree::Node>| -> Vec<f64> { n.and_then(|n| n.text()).unwrap_or_default().split_whitespace().filter_map(|w| w.parse().ok()).collect() };
    let child = |n: roxmltree::Node<'_, '_>, name: &str| n.children().find(|c| c.has_tag_name(name)).map(|c| c.id());
    let mut model = Model::default();

    let geometry = |g: roxmltree::Node, m: &Matrix, model: &mut Model| {
        for shape in g.descendants().filter(|n| ["triangles", "polylist", "polygons"].contains(&n.tag_name().name())) {
            let inputs: Vec<_> = shape.children().filter(|c| c.has_tag_name("input")).collect();
            let offset = |i: &roxmltree::Node| i.attribute("offset").and_then(|o| o.parse::<usize>().ok()).unwrap_or(0);
            let step = inputs.iter().map(offset).max().unwrap_or(0) + 1;
            let Some(vertex) = inputs.iter().find(|i| i.attribute("semantic") == Some("VERTEX")) else { continue };
            let source = target(*vertex, "source").and_then(|v| v.children().find(|c| c.attribute("semantic") == Some("POSITION"))).and_then(|p| target(p, "source"));
            let values = numbers(source.and_then(|s| s.children().find(|c| c.has_tag_name("float_array"))));
            let points: Vec<Point> = values.chunks_exact(3).map(|c| moved([c[0] as f32, c[1] as f32, c[2] as f32], m)).collect();
            let counts: Vec<usize> = numbers(child(shape, "vcount").and_then(|i| doc.get_node(i))).iter().map(|n| *n as usize).collect();
            let polygons = shape.has_tag_name("polygons");
            for p in shape.children().filter(|c| c.has_tag_name("p")) {
                let corners: Vec<Option<Point>> = numbers(Some(p)).chunks_exact(step).map(|c| points.get(c[offset(vertex)] as usize).copied()).collect();
                let mut rest = &corners[..];
                let mut sizes = counts.iter().copied();
                while !rest.is_empty() {
                    let n = if polygons { rest.len() } else if counts.is_empty() { 3 } else { sizes.next().unwrap_or(rest.len()) }.clamp(1, rest.len());
                    model.face(&rest[..n].iter().flatten().copied().collect::<Vec<_>>());
                    rest = &rest[n..];
                }
            }
        }
        model.parts += 1;
    };

    // Each node carries its own movement and that of its parents.
    let mut stack: Vec<(roxmltree::Node, Matrix, usize)> = doc.descendants().filter(|n| n.has_tag_name("visual_scene")).map(|n| (n, ONE, 0)).collect();
    while let Some((node, mut m, depth)) = stack.pop() {
        for c in node.children().filter(|c| c.is_element()) {
            let v = numbers(Some(c));
            let own = match (c.tag_name().name(), v.len()) {
                // Collada writes matrices for column vectors.
                ("matrix", 16) => Some(std::array::from_fn(|r| std::array::from_fn(|k| v[k * 4 + r]))),
                ("translate", 3) => Some(translation([v[0], v[1], v[2]])),
                ("scale", 3) => Some(scaling([v[0], v[1], v[2]])),
                ("rotate", 4) => Some(rotation([v[0], v[1], v[2]], v[3])),
                _ => None,
            };
            if let Some(o) = own { m = times(&o, &m); }
        }
        for c in node.children() {
            if depth > 64 { break; }
            match c.tag_name().name() { "node" => stack.push((c, m, depth + 1)), "instance_node" => if let Some(n) = target(c, "url") { stack.push((n, m, depth + 1)) }, "instance_geometry" => if let Some(g) = target(c, "url") { geometry(g, &m, &mut model) }, _ => {} }
        }
    }
    if model.triangles.is_empty() { for g in doc.descendants().filter(|n| n.has_tag_name("geometry")) { geometry(g, &ONE, &mut model); } }
    model.done()
}

fn usd(path: &Path) -> Result<Model, String> {
    let stage = Stage::open(&path.to_string_lossy()).map_err(|e| e.to_string())?;
    let mut model = Model::default();
    let mut stack: Vec<(Prim, Matrix)> = stage.prim(openusd::sdf::Path::abs_root()).children().map_err(|e| e.to_string())?.into_iter().map(|p| (p, ONE)).collect();
    while let Some((prim, parent)) = stack.pop() {
        let value = |name: &str| prim.attribute(name).get::<Value>().ok().flatten();
        let mut own = ONE;
        // The first operation in the list is the outermost one.
        if let Some(Value::TokenVec(order)) = value("xformOpOrder") { for op in &order { own = times(&operation(op.as_str(), value(op.as_str())), &own); } }
        let m = times(&own, &parent);
        if prim.type_name().ok().flatten().is_some_and(|t| t.as_str() == "Mesh") {
            let points: Vec<Point> = match value("points") { Some(Value::Vec3fVec(v)) => v.iter().map(|p| moved([p.x, p.y, p.z], &m)).collect(), _ => Vec::new() };
            if let (Some(Value::IntVec(counts)), Some(Value::IntVec(corners))) = (value("faceVertexCounts"), value("faceVertexIndices")) {
                let mut rest = &corners[..];
                for n in counts {
                    let n = (n.max(0) as usize).min(rest.len());
                    model.face(&rest[..n].iter().filter_map(|i| points.get(*i as usize).copied()).collect::<Vec<_>>());
                    rest = &rest[n..];
                }
            }
            model.parts += 1;
        }
        stack.extend(prim.children().unwrap_or_default().into_iter().map(|p| (p, m)));
    }
    model.done()
}

fn operation(name: &str, value: Option<Value>) -> Matrix {
    let three = |v: &Value| match v { Value::Vec3f(v) => Some([v.x, v.y, v.z].map(f64::from)), Value::Vec3d(v) => Some([v.x, v.y, v.z]), _ => None };
    let one = |v: &Value| match v { Value::Float(f) => Some(f64::from(*f)), Value::Double(d) => Some(*d), _ => None };
    let Some(v) = value else { return ONE };
    match name.split(':').nth(1).unwrap_or_default() {
        "translate" => three(&v).map(translation),
        "scale" => three(&v).map(scaling),
        "rotateX" => one(&v).map(|d| rotation([1., 0., 0.], d)),
        "rotateY" => one(&v).map(|d| rotation([0., 1., 0.], d)),
        "rotateZ" => one(&v).map(|d| rotation([0., 0., 1.], d)),
        "rotateXYZ" => three(&v).map(|d| times(&times(&rotation([1., 0., 0.], d[0]), &rotation([0., 1., 0.], d[1])), &rotation([0., 0., 1.], d[2]))),
        "orient" => match v { Value::Quatf(q) => { let (w, x, y, z) = (f64::from(q.w), f64::from(q.x), f64::from(q.y), f64::from(q.z)); Some(rotation([x, y, z], 2. * w.clamp(-1., 1.).acos().to_degrees())) } _ => None },
        "transform" => match v { Value::Matrix4d(m) => Some(std::array::from_fn(|r| std::array::from_fn(|c| m.0[r * 4 + c]))), _ => None },
        _ => None,
    }.unwrap_or(ONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wavefront() {
        let m = obj("o cube\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1/1 2/2 3/3 4/4\nf -4 -3 -2\nf 9 9 9\n").unwrap();
        assert_eq!((m.triangles.len(), m.parts), (3, 1));
        assert!(obj("v 0 0 0\n").is_err());
    }

    #[test]
    fn collada_moves_its_nodes() {
        let m = dae(r##"<COLLADA><library_geometries><geometry id="g"><mesh><source id="s"><float_array id="a" count="9">0 0 0 1 0 0 0 1 0</float_array></source><vertices id="v"><input semantic="POSITION" source="#s"/></vertices>
            <triangles count="1"><input semantic="VERTEX" source="#v" offset="0"/><input semantic="NORMAL" source="#n" offset="1"/><p>0 0 1 0 2 0</p></triangles></mesh></geometry></library_geometries>
            <library_visual_scenes><visual_scene><node><translate>5 0 0</translate><scale>2 2 2</scale><instance_geometry url="#g"/></node></visual_scene></library_visual_scenes></COLLADA>"##).unwrap();
        assert_eq!(m.triangles, [[[5., 0., 0.], [7., 0., 0.], [5., 2., 0.]]]);
    }

    #[test]
    fn usd_text() {
        let f = std::env::temp_dir().join(format!("breteus-{}.usda", std::process::id()));
        std::fs::write(&f, "#usda 1.0\ndef Xform \"a\" {\n double3 xformOp:translate = (0, 0, 3)\n uniform token[] xformOpOrder = [\"xformOp:translate\"]\n def Mesh \"m\" {\n int[] faceVertexCounts = [4]\n int[] faceVertexIndices = [0, 1, 2, 3]\n point3f[] points = [(0,0,0), (1,0,0), (1,1,0), (0,1,0)]\n }\n}\n").unwrap();
        let m = usd(&f);
        std::fs::remove_file(f).unwrap();
        let m = m.unwrap();
        assert_eq!(m.triangles.len(), 2);
        assert_eq!(m.triangles[0][0], [0., 0., 3.]);
    }

    #[test]
    fn turning() {
        let p = moved([1., 0., 0.], &rotation([0., 0., 2.], 90.));
        assert!((p[0]).abs() < 1e-6 && (p[1] - 1.).abs() < 1e-6);
    }
}
