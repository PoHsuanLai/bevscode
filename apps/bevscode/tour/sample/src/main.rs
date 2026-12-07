use std::collections::HashMap;

/// A point on the plane.
#[derive(Debug, Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

impl Point {
    /// The straight-line distance to `other`.
    fn distance(&self, other: &Point) -> f64 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

fn main() {
    let origin = Point { x: 0.0, y: 0.0 };
    let p = Point { x: 3.0, y: 4.0 };
    let mut names: HashMap<String, Point> = HashMap::new();
    names.insert("p".to_string(), p);
    let unused = 5;
    let d: i32 = origin.distance(&p);
    println!("{d}");
}
