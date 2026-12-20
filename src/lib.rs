/*!
Cookie Cutter Export: a VectorCraft WebAssembly exporter plug-in (plug-in ABI v1).

Converts paths in a VectorCraft document into an OpenSCAD cookie cutter model,
reproducing the behaviour of the original Inkscape extension (`svg2cookiecutter.py`).

Paths are classified by their stroke colour (or fill colour if no stroke):
  RED    -> outer wall
  GREEN  -> inner wall
  BLACK  -> inside feature
  other  -> connector

Uses `serde_json` only: no imports, no WASI.
*/

use serde_json::{Value, json};
use std::fmt::Write as _;

const MANIFEST: &str = r#"{
  "id": "org.vccookiecutter.cookiecutter",
  "name": "Cookie Cutter (OpenSCAD)",
  "version": "1.0.0",
  "kind": "exporter",
  "abi": 1,
  "author": "Jonathan",
  "description": "Export paths as an OpenSCAD cookie cutter model (.scad).",
  "extensions": ["scad"],
  "params": {
    "wallHeight": {"type": "number", "min": 0.1, "max": 20, "default": 10, "step": 0.01, "group": "Walls"},
    "minWallThickness": {"type": "number", "min": 0.1, "max": 5, "default": 1, "step": 0.01, "group": "Walls"},
    "maxWallThickness": {"type": "number", "min": 0.1, "max": 8, "default": 2, "step": 0.01, "group": "Walls"},
    "minInsideWallThickness": {"type": "number", "min": 0.1, "max": 5, "default": 1, "step": 0.01, "group": "Walls"},
    "maxInsideWallThickness": {"type": "number", "min": 0.1, "max": 8, "default": 1, "step": 0.01, "group": "Walls"},
    "wallFlareWidth": {"type": "number", "min": 0, "max": 15, "default": 5, "step": 0.01, "group": "Flares"},
    "wallFlareThickness": {"type": "number", "min": 0.1, "max": 5, "default": 2.5, "step": 0.01, "group": "Flares"},
    "insideWallFlareWidth": {"type": "number", "min": 0, "max": 5, "default": 4, "step": 0.01, "group": "Flares"},
    "insideWallFlareThickness": {"type": "number", "min": 0.1, "max": 5, "default": 2.5, "step": 0.01, "group": "Flares"},
    "featureHeight": {"type": "number", "min": 0.1, "max": 12, "default": 8, "step": 0.01, "group": "Features"},
    "minFeatureThickness": {"type": "number", "min": 0.1, "max": 5, "default": 1, "step": 0.01, "group": "Features"},
    "maxFeatureThickness": {"type": "number", "min": 0.1, "max": 8, "default": 3, "step": 0.01, "group": "Features"},
    "connectorThickness": {"type": "number", "min": 0.1, "max": 4, "default": 1.75, "step": 0.01, "group": "Features"},
    "cuttingTaperHeight": {"type": "number", "min": 0, "max": 10, "default": 2.5, "step": 0.01, "group": "Cutting edge"},
    "cuttingEdgeThickness": {"type": "number", "min": 0.01, "max": 3, "default": 0.25, "step": 0.01, "group": "Cutting edge"},
    "demouldingPlateHeight": {"type": "number", "min": 0, "max": 3, "default": 0, "step": 0.01, "group": "Demoulding plate"},
    "demouldingPlateSlack": {"type": "number", "min": 0, "max": 6, "default": 1.5, "step": 0.01, "group": "Demoulding plate"},
    "tolerance": {"type": "number", "min": 0.01, "max": 5, "default": 0.1, "step": 0.01, "group": "Path processing"}
  }
}"#;

#[used]
#[unsafe(link_section = "vc_manifest")]
static MANIFEST_SECTION: [u8; MANIFEST.len()] = section_bytes();

const fn section_bytes<const N: usize>() -> [u8; N] {
    let text = MANIFEST.as_bytes();
    let mut out = [0; N];
    let mut i = 0;
    while i < N {
        out[i] = text[i];
        i += 1;
    }
    out
}

#[unsafe(no_mangle)]
pub extern "C" fn vc_abi_version() -> u32 { 1 }

#[unsafe(no_mangle)]
pub extern "C" fn vc_manifest() -> u64 { pack(MANIFEST.as_bytes()) }

#[unsafe(no_mangle)]
pub extern "C" fn vc_alloc(size: u32) -> u32 {
    let mut block = Vec::<u8>::with_capacity(size as usize);
    let ptr = block.as_mut_ptr();
    std::mem::forget(block);
    ptr as u32
}

/// # Safety
/// The host guarantees both blocks came from `vc_alloc` and hold `*_len` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vc_run(input: *const u8, input_len: u32, params: *const u8, params_len: u32) -> i64 {
    let (input, params) = unsafe {
        (
            std::slice::from_raw_parts(input, input_len as usize),
            std::slice::from_raw_parts(params, params_len as usize),
        )
    };
    let (Ok(doc), Ok(params)) = (
        serde_json::from_slice::<Value>(input),
        serde_json::from_slice::<Value>(params),
    ) else {
        return -1;
    };

    let scad = match generate_scad(&doc, &params) {
        Ok(s) => s,
        Err(e) => return output(&json!({"error": e})),
    };
    let data = base64_encode(scad.as_bytes());
    output(&json!({"dataBase64": data}))
}

fn get_num(params: &Value, key: &str, default: f64) -> f64 {
    params.get(key).and_then(Value::as_f64).unwrap_or(default)
}

// Converts document coordinates into the same millimetre space the original
// Inkscape extension produces from an SVG (px -> mm, Y flipped about the
// artboard's top edge, then X negated).
struct Transform {
    sx: f64,
    tx: f64,
    sy: f64,
    ty: f64,
}

impl Transform {
    fn map(&self, p: [f64; 2]) -> [f64; 2] {
        // VectorCraft stores anchors as f32; the source SVGs use 3 decimals.
        // Rounding first removes f32 artefacts and reproduces the original output.
        let x = (p[0] * 1000.0).round() / 1000.0;
        let y = (p[1] * 1000.0).round() / 1000.0;
        [-(x * self.sx + self.tx), y * self.sy + self.ty]
    }
}

fn unit_to_mm(doc: &Value) -> f64 {
    let root = doc.get("document").unwrap_or(doc);
    match root.get("units").and_then(Value::as_str).unwrap_or("Pixels") {
        "Millimeters" | "Millimetres" | "mm" => 1.0,
        "Centimeters" | "Centimetres" | "cm" => 10.0,
        "Inches" | "in" => 25.4,
        "Points" | "pt" => 25.4 / 72.0,
        "Picas" | "pc" => 12.0 * 25.4 / 72.0,
        _ => 25.4 / 96.0, // Pixels / default
    }
}

fn transform_from_doc(doc: &Value) -> Transform {
    let root = doc.get("document").unwrap_or(doc);
    let scale = unit_to_mm(doc);
    let (x0, y1) = root.get("artboards")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|a| a.get("rect"))
        .map(|r| (g(r, "x0"), g(r, "y1")))
        .unwrap_or((0.0, 792.0));
    // Mirrors parser.py's matrix: [w/vbW, 0, -vbX*w/vbW, 0, -h/vbH, vbY1*h/vbH]
    Transform {
        sx: scale,
        tx: -x0 * scale,
        sy: -scale,
        ty: y1 * scale,
    }
}

fn generate_scad(doc: &Value, params: &Value) -> Result<String, String> {
    let tolerance = get_num(params, "tolerance", 0.1).max(0.001);
    let transform = transform_from_doc(doc);
    // The original extension scales the default stroke width (0.1 user units)
    // once per SVG nesting level (svg/g/path), i.e. px->mm three times.
    let stroke_scale = 0.1 * unit_to_mm(doc).powi(3);
    let mut lines: Vec<Line> = Vec::new();
    let mut path_count: usize = 0;
    let mut min_xy = [f64::INFINITY, f64::INFINITY];
    let mut max_xy = [f64::NEG_INFINITY, f64::NEG_INFINITY];

    collect_objects(doc, &mut |obj| {
        let (Some(obj_type), Some(path)) = (obj.get("type").and_then(Value::as_str), obj.get("path")) else { return; };
        if obj_type != "path" && obj_type != "compound" { return; }

        let (stroke_rgb, stroke_width, has_stroke) = stroke_info(obj);
        let fill_rgb = fill_info(obj);
        let has_fill = fill_rgb.is_some();
        if !has_stroke && !has_fill { return; }

        let subpaths = flatten_path(path, tolerance, &transform);
        let kind = classify(stroke_rgb.as_ref(), fill_rgb.as_ref());
        let sw = stroke_width.unwrap_or(1.0) * stroke_scale;
        for points in subpaths {
            if points.len() < 2 { continue; }
            let name = format!("_{}", path_count);
            path_count += 1;
            let line = match kind {
                Kind::Outer => Line { name: format!("outerWall{}", name), points: points.clone(), kind, has_fill, has_stroke, stroke_width: sw },
                Kind::Inner => Line { name: format!("innerWall{}", name), points: points.clone(), kind, has_fill, has_stroke, stroke_width: sw },
                Kind::Feature => Line { name: format!("feature{}", name), points: points.clone(), kind, has_fill, has_stroke, stroke_width: sw },
                Kind::Connector => Line { name: format!("connector{}", name), points: points.clone(), kind, has_fill, has_stroke: false, stroke_width: sw },
            };
            for p in &line.points {
                if p[0] < min_xy[0] { min_xy[0] = p[0]; }
                if p[1] < min_xy[1] { min_xy[1] = p[1]; }
                if p[0] > max_xy[0] { max_xy[0] = p[0]; }
                if p[1] > max_xy[1] { max_xy[1] = p[1]; }
            }
            lines.push(line);
        }
    });

    if lines.is_empty() {
        return Err("No paths found to export. Draw paths with red (outer), green (inner), or black (feature) strokes.".into());
    }

    let size = (max_xy[0] - min_xy[0]).max(max_xy[1] - min_xy[1]);
    let size_s = format!("{:.3}", size);
    let mut out = String::new();

    // PRELIM (mirrors svg2cookiecutter.py's code list, joined with newlines)
    out.push_str(&PRELIM.replace("$OVERALL_SIZE$", &size_s));
    out.push('\n');
    out.push_str("// data from svg file");
    for line in &lines {
        out.push('\n');
        out.push_str(&line.path_code());
        out.push('\n');
    }

    out.push_str("\n// main modules\nmodule cookieCutter() {");
    for line in &lines {
        out.push('\n');
        out.push_str("  ");
        out.push_str(&line.shapes_code());
    }
    out.push_str("\n}\n");

    // demoulding plate
    out.push('\n');
    out.push_str("module demouldingPlate(){\n");
    out.push_str("  // a plate to help push on the cookie to turn it out\n");
    out.push_str("  render(convexity=10) difference() {\n");
    out.push_str("    linear_extrude(height=demouldingPlateHeight) union() {\n");
    for line in lines.iter().filter(|l| matches!(l.kind, Kind::Outer) && l.has_stroke && !l.has_fill) {
        let _ = writeln!(out, "      polygon(points={});", line.name);
    }
    out.push_str("    }\n");
    out.push_str("    translate([0,0,-0.01]) linear_extrude(height=demouldingPlateHeight+0.02) union() {\n");
    for line in &lines {
        if line.has_stroke {
            let _ = writeln!(out, "      ribbon({},thickness=demouldingPlateSlack+{});", line.name, line.width_expr());
        } else {
            let _ = writeln!(out, "      ribbon({},thickness=demouldingPlateSlack);", line.name);
        }
    }
    for line in lines.iter().filter(|l| !matches!(l.kind, Kind::Outer) && l.has_fill) {
        let _ = writeln!(out, "      polygon(points={});", line.name);
    }
    out.push_str("    }\n  }\n}\n");

    out.push('\n');
    out.push_str("////////////////////////////////////////////////////////////////////////////////");
    out.push_str("\n// final call, use main modules\n");
    let _ = writeln!(out, "translate([{:.3}*scale + wallFlareWidth/2,  {:.3}*scale + wallFlareWidth/2,0])", -min_xy[0], -min_xy[1]);
    out.push_str("  cookieCutter();\n\n");
    out.push_str("// translate([-40,15,0]) cylinder(h=wallHeight+10,d=5,$fn=20); // handle\n");
    out.push_str("if (demouldingPlateHeight>0)\n");
    out.push_str("  mirror([1,0,0])\n");
    let _ = writeln!(out, "    translate([{:.3}*scale + wallFlareWidth/2,  {:.3}*scale + wallFlareWidth/2,0])", -min_xy[0], -min_xy[1]);
    out.push_str("      demouldingPlate();\n");

    Ok(out)
}
#[derive(Clone, Copy)]
enum Kind { Outer, Inner, Feature, Connector }

struct Line {
    name: String,
    points: Vec<[f64; 2]>,
    kind: Kind,
    has_fill: bool,
    has_stroke: bool,
    stroke_width: f64,
}

impl Line {
    fn width_expr(&self) -> String {
        let w = format!("{:.3}", self.stroke_width);
        match self.kind {
            Kind::Outer => format!("wallThickness({})", w),
            Kind::Inner => format!("insideWallThickness({})", w),
            Kind::Feature => format!("featureThickness({})", w),
            Kind::Connector => "connectorThickness".into(),
        }
    }
    fn height_expr(&self) -> &'static str {
        match self.kind {
            Kind::Outer | Kind::Inner => "wallHeight",
            Kind::Feature | Kind::Connector => "featureHeight",
        }
    }
    fn path_code(&self) -> String {
        let mut s = String::new();
        let _ = write!(s, "{} = scale * [", self.name);
        for (i, p) in self.points.iter().enumerate() {
            if i > 0 { s.push(','); }
            let _ = write!(s, "[{:.3},{:.3}]", p[0], p[1]);
        }
        s.push_str("];");
        s
    }
    fn shapes_code(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.has_stroke {
            parts.push(format!("wall({},{},{});", self.name, self.height_expr(), self.width_expr()));
            match self.kind {
                Kind::Outer => parts.push(format!("  outerFlare({});", self.name)),
                Kind::Inner => parts.push(format!("  innerFlare({});", self.name)),
                _ => {}
            }
        }
        if self.has_fill {
            let fill_h = match self.kind {
                Kind::Outer | Kind::Inner => "wallHeight",
                Kind::Feature => "featureHeight",
                Kind::Connector => "connectorThickness",
            };
            parts.push(format!("  fill({},{});", self.name, fill_h));
        }
        parts.join("\n")
    }
}

// ---- Color classification ----
fn classify(stroke: Option<&ColorInfo>, fill: Option<&ColorInfo>) -> Kind {
    // Original: checks fill first? Actually it checks: isRed(fill) or isRed(stroke) etc.
    let cands: Vec<&ColorInfo> = [fill, stroke].into_iter().flatten().collect();
    for c in &cands { if is_red(c) { return Kind::Outer; } }
    for c in &cands { if is_green(c) { return Kind::Inner; } }
    for c in &cands { if is_black(c) { return Kind::Feature; } }
    for c in &cands { if is_blue_or_cyan(c) { return Kind::Connector; } }
    Kind::Connector
}
fn is_red(c: &ColorInfo) -> bool {
    if let Some([cc, m, y, _k]) = c.cmyk {
        // CMYK red: C near 0, M+Y high (VectorCraft standard Red / Bright Red)
        return cc < 0.2 && m > 0.5 && y > 0.5;
    }
    let rgb = c.rgb;
    rgb[0] >= 0.4 && (rgb[1] + rgb[2]) < rgb[0] * 0.25
}
fn is_green(c: &ColorInfo) -> bool {
    if let Some([cc, m, y, _k]) = c.cmyk {
        // CMYK green: M near 0, C+Y both significant (VectorCraft standard Green / Bright Green)
        return m < 0.2 && cc > 0.3 && y > 0.3;
    }
    let rgb = c.rgb;
    rgb[1] >= 0.4 && (rgb[0] + rgb[2]) < rgb[1] * 0.25
}
fn is_black(c: &ColorInfo) -> bool {
    if let Some([cc, m, y, k]) = c.cmyk {
        // CMYK black: K dominates, CMY negligible (VectorCraft standard Black)
        return k >= 0.75 && cc < 0.2 && m < 0.2 && y < 0.2;
    }
    let rgb = c.rgb;
    (rgb[0] + rgb[1] + rgb[2]) < 0.2
}

fn is_blue_or_cyan(c: &ColorInfo) -> bool {
    if let Some([cc, m, y, _k]) = c.cmyk {
        // CMYK cyan/blue: C dominant, Y low (VectorCraft standard Cyan; also Blue)
        return y < 0.2 && cc > 0.4 && m < 0.5
            || (y < 0.2 && cc > 0.3 && m > 0.3);
    }
    let rgb = c.rgb;
    // Blue: blue channel is max and above threshold
    // Cyan: green and blue both high, red low
    let is_blue = rgb[2] >= 0.4 && rgb[2] > rgb[0] && rgb[2] > rgb[1];
    let is_cyan = rgb[1] >= 0.3 && rgb[2] >= 0.3 && rgb[0] < 0.3;
    is_blue || is_cyan
}


#[derive(Clone, Copy)]
struct ColorInfo {
    rgb: [f64; 3],
    cmyk: Option<[f64; 4]>, // (c,m,y,k)
}

fn stroke_info(obj: &Value) -> (Option<ColorInfo>, Option<f64>, bool) {
    let Some(strokes) = obj.get("strokes").and_then(Value::as_array) else { return (None, None, false); };
    // use topmost visible-ish stroke; take first non-null
    for s in strokes.iter().rev() {
        if s.is_null() { continue; }
        let width = s.get("width").and_then(Value::as_f64);
        let paint = s.get("paint");
        let color = extract_color(paint);
        return (color, width, true);
    }
    (None, None, false)
}
fn fill_info(obj: &Value) -> Option<ColorInfo> {
    let fills = obj.get("fills").and_then(Value::as_array)?;
    for f in fills.iter().rev() {
        if f.is_null() { continue; }
        if let Some(c) = extract_color(f.get("paint")) { return Some(c); }
    }
    None
}

fn extract_color(paint: Option<&Value>) -> Option<ColorInfo> {
    let p = paint?;
    // paint can be {"type":"solid","color":{...}} or sometimes color directly
    let color = p.get("color").unwrap_or(p);
    let model = color.get("model").and_then(Value::as_str)?;
    match model {
        "rgb" => Some(ColorInfo { rgb: [g(color,"r"), g(color,"g"), g(color,"b")], cmyk: None }),
        "gray" => { let k = g(color,"k"); Some(ColorInfo { rgb: [k,k,k], cmyk: None }) }
        "cmyk" => {
            let (c,m,y,k) = (g(color,"c"), g(color,"m"), g(color,"y"), g(color,"k"));
            Some(ColorInfo {
                rgb: [(1.0-c)*(1.0-k), (1.0-m)*(1.0-k), (1.0-y)*(1.0-k)],
                cmyk: Some([c,m,y,k]),
            })
        }
        _ => None,
    }
}
fn g(v: &Value, k: &str) -> f64 { v.get(k).and_then(Value::as_f64).unwrap_or(0.0) }
// ---- Document traversal ----
// Normalises an object from a native .vectorcraft document into the shape generate_scad expects:
// {"type": "path", "path": {...}, "strokes": [...], "fills": [...]}
fn normalize_obj(obj: &Value) -> Option<Value> {
    let kind = obj.get("kind")?;
    let t = kind.get("type").and_then(Value::as_str).or_else(|| obj.get("type").and_then(Value::as_str))?;
    if t != "path" && t != "compound" { return None; }
    let path = kind.get("path").or_else(|| obj.get("path"))?.clone();

    let mut strokes = Vec::new();
    let mut fills = Vec::new();
    if let Some(items) = obj.get("appearance").and_then(|a| a.get("items")).and_then(Value::as_array) {
        for item in items {
            let ik = item.get("kind").and_then(Value::as_str).unwrap_or("");
            if ik == "stroke" {
                let mut s = item.clone();
                s.as_object_mut().unwrap().remove("kind");
                strokes.push(s);
            } else if ik == "fill" {
                let mut f = item.clone();
                f.as_object_mut().unwrap().remove("kind");
                fills.push(f);
            }
        }
    }
    // fallback: documented exporter/filter object shape
    if strokes.is_empty() {
        if let Some(ss) = obj.get("strokes").and_then(Value::as_array) { strokes = ss.clone(); }
    }
    if fills.is_empty() {
        if let Some(fs) = obj.get("fills").and_then(Value::as_array) { fills = fs.clone(); }
    }
    Some(json!({"type": t, "path": path, "strokes": strokes, "fills": fills}))
}

fn collect_objects<F: FnMut(&Value)>(doc: &Value, f: &mut F) {
    // Exporter gets the native .vectorcraft document JSON: layers live under "document".
    let root = doc.get("document").unwrap_or(doc);
    if let Some(layers) = root.get("layers").and_then(Value::as_array) {
        for layer in layers { collect_in_node(layer, f); }
    }
    if let Some(objects) = root.get("objects").and_then(Value::as_array) {
        for o in objects { collect_in_node(o, f); }
    }
}

fn collect_in_node<F: FnMut(&Value)>(node: &Value, f: &mut F) {
    // Native objects: {"kind": {"type": ..., "children": [...]}}
    if let Some(kind) = node.get("kind") {
        let t = kind.get("type").and_then(Value::as_str).unwrap_or("");
        if t == "path" || t == "compound" {
            if let Some(n) = normalize_obj(node) { f(&n); }
            return;
        }
        if let Some(children) = kind.get("children").and_then(Value::as_array) {
            for c in children { collect_in_node(c, f); }
        }
        return;
    }
    // Documented exporter/filter object shape
    let t = node.get("type").and_then(Value::as_str).unwrap_or("");
    if t == "path" || t == "compound" {
        f(node);
        return;
    }
    for key in ["children", "objects"] {
        if let Some(children) = node.get(key).and_then(Value::as_array) {
            for c in children { collect_in_node(c, f); }
        }
    }
}

// ---- Path flattening ----
// ---- Path flattening (mirrors svgpath.path.linearApproximation) ----
type Pt = [f64; 2];

#[derive(Clone, Copy)]
struct Cubic { p0: Pt, c0: Pt, c1: Pt, p1: Pt }

fn cubic_point(c: &Cubic, t: f64) -> Pt {
    if t == 0.0 { return c.p0; }
    if t == 1.0 { return c.p1; }
    let u = 1.0 - t;
    let (a, b, d, e) = (u*u*u, 3.0*u*u*t, 3.0*u*t*t, t*t*t);
    [a*c.p0[0] + b*c.c0[0] + d*c.c1[0] + e*c.p1[0],
     a*c.p0[1] + b*c.c0[1] + d*c.c1[1] + e*c.p1[1]]
}

fn dist(a: Pt, b: Pt) -> f64 { ((a[0]-b[0]).powi(2) + (a[1]-b[1]).powi(2)).sqrt() }

// svgpath.path.segment_length
fn segment_length(c: &Cubic, start: f64, end: f64, sp: Pt, ep: Pt,
                  error: f64, min_depth: u32, depth: u32) -> f64 {
    let mid = (start + end) * 0.5;
    let mp = cubic_point(c, mid);
    let length = dist(ep, sp);
    let length2 = dist(mp, sp) + dist(ep, mp);
    if (length2 - length) > error || depth < min_depth {
        segment_length(c, start, mid, sp, mp, error, min_depth, depth + 1)
            + segment_length(c, mid, end, mp, ep, error, min_depth, depth + 1)
    } else {
        length2
    }
}

fn measure(c: &Cubic, start: f64, end: f64, error: f64) -> f64 {
    segment_length(c, start, end, cubic_point(c, start), cubic_point(c, end), error, 5, 0)
}

// svgpath.path.approximate: recursively split a bezier until the estimated
// deviation from its chord is within max_error.
fn approximate(c: &Cubic, start: f64, end: f64, sp: Pt, ep: Pt,
               max_error: f64, depth: u32, max_depth: u32, out: &mut Vec<Pt>) {
    if depth >= max_depth {
        out.push(sp);
        out.push(ep);
        return;
    }
    let actual = measure(c, start, end, max_error / 4.0);
    let linear = dist(ep, sp);
    let deviation2 = (actual / 2.0).powi(2) - (linear / 2.0).powi(2);
    if deviation2 <= max_error * max_error {
        out.push(sp);
        out.push(ep);
    } else {
        let mid = (start + end) * 0.5;
        let mp = cubic_point(c, mid);
        let mut first = Vec::new();
        approximate(c, start, mid, sp, mp, max_error, depth + 1, max_depth, &mut first);
        first.pop(); // Python concatenates first[:-1] + second
        out.extend(first);
        approximate(c, mid, end, mp, ep, max_error, depth + 1, max_depth, out);
    }
}

// svgpath.path.removeCollinear: drop points that lie (almost) on the chord.
fn remove_collinear(points: &[Pt], error: f64, keep_first: bool) -> Vec<Pt> {
    if points.is_empty() { return Vec::new(); }
    let mut lengths = vec![0.0];
    for i in 1..points.len() {
        lengths.push(lengths[i - 1] + dist(points[i], points[i - 1]));
    }
    let length = |a: usize, b: usize| lengths[b] - lengths[a];
    let mut out = Vec::new();
    let mut i = 0;
    while i < points.len() {
        let mut j = points.len() - 1;
        while i < j {
            let dev2 = (length(i, j) / 2.0).powi(2) - (dist(points[j], points[i]) / 2.0).powi(2);
            let clean = !(keep_first && j == 1 && i == 0); // index 0 must stay
            if dev2 <= error * error && clean {
                out.push(points[i]);
                i = j;
                break;
            }
            j -= 1;
        }
        out.push(points[j]);
        i += 1;
    }
    out
}

fn anchor_pt(a: &Value, key: &str) -> Pt {
    anchor_pt_opt(a, key).unwrap_or([0.0, 0.0])
}
fn anchor_pt_opt(a: &Value, key: &str) -> Option<Pt> {
    let arr = a.get(key)?.as_array()?;
    if arr.len() < 2 { return None; }
    Some([arr[0].as_f64()?, arr[1].as_f64()?])
}

fn flatten_path(path: &Value, tolerance: f64, tr: &Transform) -> Vec<Vec<Pt>> {
    let max_error = (tolerance / 2.0).max(1e-9);
    let mut result = Vec::new();
    let Some(subpaths) = path.get("subpaths").and_then(Value::as_array) else { return result; };
    for sp in subpaths {
        let Some(anchors) = sp.get("anchors").and_then(Value::as_array) else { continue; };
        if anchors.len() < 2 { continue; }
        let closed = sp.get("closed").and_then(Value::as_bool).unwrap_or(false);
        let n = anchors.len();
        let seg_count = if closed { n } else { n - 1 };
        let mut raw: Vec<Pt> = Vec::new();
        for i in 0..seg_count {
            let a0 = &anchors[i];
            let a1 = &anchors[(i + 1) % n];
            let p0 = tr.map(anchor_pt(a0, "p"));
            let p1 = tr.map(anchor_pt(a1, "p"));
            let c0 = anchor_pt_opt(a0, "out").map(|p| tr.map(p)).unwrap_or(p0);
            let c1 = anchor_pt_opt(a1, "in").map(|p| tr.map(p)).unwrap_or(p1);
            let cubic = Cubic { p0, c0, c1, p1 };
            let mut pts = Vec::new();
            approximate(&cubic, 0.0, 1.0, p0, p1, max_error, 0, 32, &mut pts);
            if raw.is_empty() { raw.extend(pts); } else { raw.extend(pts.into_iter().skip(1)); }
        }
        let points = remove_collinear(&raw, max_error, true);
        if points.len() >= 2 { result.push(points); }
    }
    result
}

// ---- Base64 ----
fn base64_encode(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((bytes.len() + 2) / 3) * 4);
    let mut i = 0;
    while i + 3 <= bytes.len() {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8) | (bytes[i + 2] as u32);
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(T[((n >> 6) & 63) as usize] as char);
        out.push(T[(n & 63) as usize] as char);
        i += 3;
    }
    let rem = bytes.len() - i;
    if rem == 1 {
        let n = (bytes[i] as u32) << 16;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push('=');
        out.push('=');
    } else if rem == 2 {
        let n = ((bytes[i] as u32) << 16) | ((bytes[i + 1] as u32) << 8);
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(T[((n >> 6) & 63) as usize] as char);
        out.push('=');
    }
    out
}

const PRELIM: &str = r#"// OpenSCAD file automatically generated by svg2cookiercutter.py
// parameters tunable by user
wallHeight = 10;
minWallThickness = 1;
maxWallThickness = 2;
minInsideWallThickness = 1;
maxInsideWallThickness = 1;

wallFlareWidth = 5;
wallFlareThickness = 2.5;
insideWallFlareWidth = 4;
insideWallFlareThickness = 2.5;

featureHeight = 8;
minFeatureThickness = 1;
maxFeatureThickness = 3;

connectorThickness = 1.75;
cuttingTaperHeight = 2.5;
cuttingEdgeThickness = 0.25;
// set to non-zero value to generate a demoulding plate
demouldingPlateHeight = 0;
demouldingPlateSlack = 1.5;

// sizing
function clamp(t,minimum,maximum) = min(maximum,max(t,minimum));
function featureThickness(t)      = clamp(t,minFeatureThickness,maxFeatureThickness);
function wallThickness(t)         = clamp(t,minWallThickness,maxWallThickness);
function insideWallThickness(t)   = clamp(t,minInsideWallThickness,maxInsideWallThickness);

size = $OVERALL_SIZE$;
scale = size/$OVERALL_SIZE$;

// helper modules: subshapes
module ribbon(points, thickness=1) {
    union() {
        for (i=[1:len(points)-1]) {
            hull() {
                translate(points[i-1]) circle(d=thickness, $fn=8);
                translate(points[i]) circle(d=thickness, $fn=8);
            }
        }
    }
}


module wall(points,height,thickness) {
    module profile() {
        if (height>=cuttingTaperHeight && cuttingTaperHeight>0 && cuttingEdgeThickness<thickness) {
            cylinder(h=height-cuttingTaperHeight+0.001,d=thickness,$fn=8);
            translate([0,0,height-cuttingTaperHeight]) cylinder(h=cuttingTaperHeight,d1=thickness,d2=cuttingEdgeThickness);
        }
        else {
            cylinder(h=height,d=thickness,$fn=8);
        }
    }
    for (i=[1:len(points)-1]) {
        hull() {
            translate(points[i-1]) profile();
            translate(points[i])   profile();
        }
    }
}


module outerFlare(path) {
  difference() {
    render(convexity=10) linear_extrude(height=wallFlareThickness) ribbon(path,thickness=wallFlareWidth);
    translate([0,0,-0.01]) linear_extrude(height=wallFlareThickness+0.02) polygon(points=path);
  }
}

module innerFlare(path) {
  intersection() {
    render(convexity=10) linear_extrude(height=insideWallFlareThickness) ribbon(path,thickness=insideWallFlareWidth);
    translate([0,0,-0.01]) linear_extrude(height=insideWallFlareThickness+0.02) polygon(points=path);
  }
}

module fill(path,height) {
  render(convexity=10) linear_extrude(height=height) polygon(points=path);
}

"#;

fn output(v: &Value) -> i64 {
    let Ok(bytes) = serde_json::to_vec(v) else { return -2; };
    let bytes = bytes.leak();
    pack(bytes) as i64
}

fn pack(bytes: &[u8]) -> u64 {
    ((bytes.len() as u64) << 32) | bytes.as_ptr() as u64
}
