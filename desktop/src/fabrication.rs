// SPDX-License-Identifier: MIT
//! Pure geometry for a single open-top organizer. The caller owns approval,
//! storage and preview. No profiles, toolpaths, printer commands or external links.
//! https://github.com/3MFConsortium/spec_core/blob/master/3MF%20Core%20Specification.md
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tray {
    pub length_mm: f64,
    pub width_mm: f64,
    pub height_mm: f64,
    pub floor_mm: f64,
    pub wall_mm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub bytes: Vec<u8>,
    /// Signed solid volume of the exported shell, not an estimate of filament use.
    pub volume_mm3: f64,
    pub radius_mm: f64,
    pub dimensions_mm: [f64; 3],
    /// Exact same indexed geometry as the 3MF, in millimeters, Z up.
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

// Integer nanometers give exact predicates and six decimal places in the file.
const MM: i64 = 1_000_000;
type Vertex = [i64; 3];
type Face = [u32; 3];

struct Shape {
    size: Vertex,
    floor: i64,
    wall: i64,
    radius: i64,
}

fn measure(name: &str, value: f64, min: f64, max: f64) -> Result<i64, String> {
    if !(min..=max).contains(&value) {
        return Err(format!("{name} must be between {min} and {max} mm"));
    }
    let ticks = (value * 10.0).round();
    if (value * 10.0 - ticks).abs() > 1e-9 {
        return Err(format!("{name} must use 0.1 mm increments"));
    }
    Ok(ticks as i64 * (MM / 10))
}

impl Shape {
    fn checked(t: &Tray) -> Result<Self, String> {
        let l = measure("Length", t.length_mm, 20.0, 300.0)?;
        let w = measure("Width", t.width_mm, 20.0, 300.0)?;
        let h = measure("Height", t.height_mm, 4.0, 180.0)?;
        let floor = measure("Floor", t.floor_mm, 0.8, 8.0)?;
        let wall = measure("Wall", t.wall_mm, 0.8, 8.0)?;
        if l.min(w) - 2 * wall < 8 * MM || h - floor < 2 * MM {
            return Err("Leave at least 8 mm inside both walls and 2 mm above the floor".into());
        }
        let radius = (l.min(w) / 10).clamp(wall + MM, 12 * MM);
        Ok(Self {
            size: [l, w, h],
            floor,
            wall,
            radius,
        })
    }
}

// round(sin(k*pi/32) * 10^11), 0 <= k <= 16. Integer sampling keeps the
// artifact identical across platforms. Maximum exterior chord error < 0.015 mm.
const ARC: [i64; 17] = [
    0,
    9801714033,
    19509032202,
    29028467725,
    38268343237,
    47139673683,
    55557023302,
    63439328416,
    70710678119,
    77301045336,
    83146961230,
    88192126435,
    92387953251,
    95694033573,
    98078528040,
    99518472667,
    100000000000,
];
const N: u32 = 4 * ARC.len() as u32;

fn geometry(s: &Shape) -> (Vec<Vertex>, Vec<Face>) {
    let [l, w, h] = s.size;
    let r = s.radius;
    let mut vertices = Vec::with_capacity((4 * N + 2) as usize);
    let mut faces = Vec::with_capacity((8 * N) as usize);
    // Four counterclockwise rings. Inner and outer arcs are concentric.
    for (radius, z) in [(r, 0), (r, h), (r - s.wall, h), (r - s.wall, s.floor)] {
        let scale = |unit| (radius * unit + ARC[16] / 2) / ARC[16];
        for corner in 0..4 {
            for i in 0..ARC.len() {
                let (x, y) = (scale(ARC[16 - i]), scale(ARC[i]));
                vertices.push(match corner {
                    0 => [l - r + x, w - r + y, z],
                    1 => [r - y, w - r + x, z],
                    2 => [r - x, r - y, z],
                    _ => [l - r + y, r - x, z],
                });
            }
        }
    }
    vertices.extend([[l / 2, w / 2, 0], [l / 2, w / 2, s.floor]]);
    for i in 0..N {
        let j = (i + 1) % N;
        // Traverse the outside wall, level rim and cavity wall in sequence.
        for ring in [0, N, 2 * N] {
            let (a, b) = (ring + i, ring + j);
            faces.extend([[a, b, b + N], [a, b + N, a + N]]);
        }
        // Convex bottom and cavity floor have opposite outward normals.
        faces.extend([[4 * N, j, i], [4 * N + 1, 3 * N + i, 3 * N + j]]);
    }
    (vertices, faces)
}

fn mm(n: i64) -> f64 {
    n as f64 / MM as f64
}

// Validate from indexed triangles, without trusting the order of the rings.
// Each directed edge needs exactly one opposite peer. Face connectivity and
// Euler characteristic additionally reject pinched or disconnected shells.
fn inspect(s: &Shape, vertices: &[Vertex], faces: &[Face]) -> Result<f64, String> {
    if vertices.len() != (4 * N + 2) as usize
        || faces.len() != (8 * N) as usize
        || vertices.iter().collect::<BTreeSet<_>>().len() != vertices.len()
    {
        return Err("Missing or duplicate tray geometry".into());
    }
    for axis in 0..3 {
        let values = vertices.iter().map(|v| v[axis]);
        if values.clone().min() != Some(0) || values.max() != Some(s.size[axis]) {
            return Err("Mesh does not match approved dimensions".into());
        }
    }
    let mut edges = BTreeMap::new();
    let mut adjacent = vec![Vec::new(); faces.len()];
    let mut sum = 0i128;
    for (idx, &[a, b, c]) in faces.iter().enumerate() {
        if a.max(b).max(c) as usize >= vertices.len() {
            return Err("Invalid mesh index".into());
        }
        let p = vertices[a as usize];
        let delta = |v: u32| {
            let q = vertices[v as usize];
            [q[0] - p[0], q[1] - p[1], q[2] - p[2]]
        };
        let ([u, v, w], [x, y, z]) = (delta(b), delta(c));
        // Coordinates are bounded by 300 million. Cross products fit i64.
        let normal = [v * z - w * y, w * x - u * z, u * y - v * x];
        if normal == [0; 3] {
            return Err("Degenerate mesh face".into());
        }
        for axis in 0..3 {
            sum += i128::from(normal[axis]) * i128::from(p[axis]);
        }
        for (from, to) in [(a, b), (b, c), (c, a)] {
            if edges.insert((from, to), idx).is_some() {
                return Err("Repeated or incorrectly wound mesh edge".into());
            }
        }
    }
    for (&(a, b), &i) in &edges {
        let &j = edges.get(&(b, a)).ok_or("Unsealed mesh edge")?;
        adjacent[i].push(j);
    }
    let mut seen = vec![false; faces.len()];
    let mut stack = vec![0];
    while let Some(i) = stack.pop() {
        if !seen[i] {
            seen[i] = true;
            stack.extend_from_slice(&adjacent[i]);
        }
    }
    if seen.contains(&false) || vertices.len() + faces.len() != edges.len() / 2 + 2 {
        return Err("Expected a single closed tray".into());
    }
    // Independent cross-section formula for a rounded rectangle whose corners
    // are approximated with 16 chords each. Compare with the signed volume.
    let [l, w, h] = s.size.map(mm);
    let wall = mm(s.wall);
    let r = mm(s.radius);
    let loss = 4.0 - 32.0 * (std::f64::consts::PI / 32.0).sin();
    let exterior = l * w - loss * r * r;
    let cavity = (l - 2.0 * wall) * (w - 2.0 * wall) - loss * (r - wall).powi(2);
    let expected = exterior * h - cavity * (h - mm(s.floor));
    let measured = sum as f64 / (6.0 * (MM as f64).powi(3));
    if measured <= 0.0 || (measured - expected).abs() > 0.025 {
        return Err("Tray volume or winding mismatch".into());
    }
    Ok(measured)
}

const TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>"#;

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rel-1" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/3dmodel.model"/>
</Relationships>"#;

fn model(s: &Shape, vertices: &[[f64; 3]], faces: &[Face]) -> String {
    let [l, w, h] = s.size.map(mm);
    let mut xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
<metadata name="Title">Rounded organizer tray</metadata>
<metadata name="Application">SwarmOS</metadata>
<metadata name="Description">Outside {l:.1} x {w:.1} x {h:.1} mm. Floor {:.1} mm. Wall {:.1} mm. Outer radius {:.2} mm.</metadata>
<resources><object id="1" type="model" name="Organizer tray"><mesh><vertices>
"#,
        mm(s.floor),
        mm(s.wall),
        mm(s.radius)
    );
    for [x, y, z] in vertices {
        writeln!(xml, r#"<vertex x="{x:.6}" y="{y:.6}" z="{z:.6}"/>"#).unwrap();
    }
    xml.push_str("</vertices><triangles>\n");
    for [a, b, c] in faces {
        writeln!(xml, r#"<triangle v1="{a}" v2="{b}" v3="{c}"/>"#).unwrap();
    }
    xml.push_str(
        "</triangles></mesh></object></resources>\n<build><item objectid=\"1\"/></build></model>",
    );
    xml
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = (crc >> 1) ^ if crc & 1 != 0 { 0xedb88320 } else { 0 };
        }
    }
    !crc
}

// Exactly three small ASCII-named parts. No paths from callers, compression,
// data descriptors, timestamps from the host, macros or arbitrary metadata.
fn package(xml: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, content) in [
        ("[Content_Types].xml", TYPES),
        ("_rels/.rels", RELS),
        ("3D/3dmodel.model", xml),
    ] {
        let offset = out.len() as u32;
        let length = content.len() as u32;
        let crc = crc32(content.as_bytes());
        out.extend(b"PK\x03\x04");
        central.extend(b"PK\x01\x02");
        central.extend(20u16.to_le_bytes());
        for record in [&mut out, &mut central] {
            // Reader 2.0, no flags, STORE, midnight 1980-01-01.
            for field in [20u16, 0, 0, 0, 0x21] {
                record.extend(field.to_le_bytes());
            }
            for field in [crc, length, length] {
                record.extend(field.to_le_bytes());
            }
            record.extend((name.len() as u16).to_le_bytes());
            record.extend(0u16.to_le_bytes());
        }
        out.extend(name.as_bytes());
        out.extend(content.as_bytes());
        central.extend([0u8; 10]); // no comment, disk number or attributes
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(b"PK\x05\x06");
    for field in [0u16, 0, 3, 3] {
        out.extend(field.to_le_bytes());
    }
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

pub fn build(tray: &Tray) -> Result<Part, String> {
    let shape = Shape::checked(tray)?;
    let (coordinates, triangles) = geometry(&shape);
    let volume_mm3 = inspect(&shape, &coordinates, &triangles)?;
    let vertices = coordinates
        .into_iter()
        .map(|v| v.map(mm))
        .collect::<Vec<_>>();
    Ok(Part {
        bytes: package(&model(&shape, &vertices, &triangles)),
        volume_mm3,
        radius_mm: mm(shape.radius),
        dimensions_mm: shape.size.map(mm),
        vertices,
        triangles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: Tray = Tray {
        length_mm: 120.0,
        width_mm: 80.0,
        height_mm: 24.0,
        floor_mm: 1.6,
        wall_mm: 2.0,
    };

    #[test]
    fn validates_every_field_before_geometry() {
        for bad in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1.0,
            0.0,
            3.14,
            999.0,
        ] {
            for t in [
                Tray {
                    length_mm: bad,
                    ..BASE
                },
                Tray {
                    width_mm: bad,
                    ..BASE
                },
                Tray {
                    height_mm: bad,
                    ..BASE
                },
                Tray {
                    floor_mm: bad,
                    ..BASE
                },
                Tray {
                    wall_mm: bad,
                    ..BASE
                },
            ] {
                assert!(build(&t).is_err());
            }
        }
        for t in [
            Tray {
                length_mm: 19.9,
                ..BASE
            },
            Tray {
                width_mm: 300.1,
                ..BASE
            },
            Tray {
                length_mm: 84.01,
                ..BASE
            },
            Tray {
                height_mm: 180.1,
                ..BASE
            },
            Tray {
                wall_mm: 0.7,
                ..BASE
            },
            Tray {
                floor_mm: 8.1,
                ..BASE
            },
            Tray {
                width_mm: 20.0,
                wall_mm: 6.1,
                ..BASE
            },
            Tray {
                height_mm: 4.0,
                floor_mm: 2.1,
                ..BASE
            },
        ] {
            assert!(build(&t).is_err());
        }
    }

    #[test]
    fn export_matches_preview_and_approved_dimensions() {
        for (tray, radius) in [
            (BASE, 8.0),
            (
                Tray {
                    length_mm: 20.0,
                    width_mm: 20.0,
                    height_mm: 4.0,
                    wall_mm: 6.0,
                    floor_mm: 2.0,
                },
                7.0,
            ),
            (
                Tray {
                    length_mm: 300.0,
                    width_mm: 300.0,
                    height_mm: 180.0,
                    wall_mm: 8.0,
                    floor_mm: 8.0,
                },
                12.0,
            ),
            (
                Tray {
                    length_mm: 87.1,
                    width_mm: 115.9,
                    height_mm: 17.5,
                    wall_mm: 0.8,
                    floor_mm: 0.8,
                },
                8.71,
            ),
        ] {
            let part = build(&tray).unwrap();
            assert_eq!(
                part.dimensions_mm,
                [tray.length_mm, tray.width_mm, tray.height_mm]
            );
            assert_eq!(part.radius_mm, radius);
            assert_eq!((part.vertices.len(), part.triangles.len()), (274, 544));
            let xml = model(
                &Shape::checked(&tray).unwrap(),
                &part.vertices,
                &part.triangles,
            );
            assert!(part.bytes.windows(xml.len()).any(|w| w == xml.as_bytes()));
            assert_eq!(xml.matches("<vertex ").count(), 274);
            assert_eq!(xml.matches("<triangle ").count(), 544);
            let [l, w, h] = part.dimensions_mm;
            let mut floor = Vec::new();
            for &[x, y, z] in &part.vertices {
                if z == tray.floor_mm {
                    floor.push([x, y]);
                }
                assert!(z == 0.0 || z == tray.floor_mm || z == h);
            }
            for (axis, span) in [(0, l), (1, w)] {
                assert_eq!(
                    floor
                        .iter()
                        .map(|xy| xy[axis])
                        .fold(f64::INFINITY, f64::min),
                    tray.wall_mm
                );
                let max = floor.iter().map(|xy| xy[axis]).fold(0.0, f64::max);
                assert!((max - (span - tray.wall_mm)).abs() < 1e-9);
            }
            let area = |width: f64, length: f64, r: f64| {
                width * length - (4.0 - std::f64::consts::PI) * r * r
            };
            let t = tray.wall_mm;
            let solid = area(w, l, radius) * h
                - area(w - 2.0 * t, l - 2.0 * t, radius - t) * (h - tray.floor_mm);
            assert!((part.volume_mm3 - solid).abs() / solid < 0.001);
        }
    }

    #[test]
    fn rejects_broken_shells() {
        let s = Shape::checked(&BASE).unwrap();
        let (v, f) = geometry(&s);
        assert!(inspect(&s, &v, &f[1..]).is_err());
        let mut faces = f.clone();
        faces[0].swap(0, 1);
        assert!(inspect(&s, &v, &faces).is_err());
        let mut faces = f.clone();
        for face in &mut faces {
            face.swap(1, 2);
        }
        assert!(inspect(&s, &v, &faces).is_err());
        for bad in [[0, 0, 0], [0, u32::MAX, 1], f[1]] {
            faces.clone_from(&f);
            faces[0] = bad;
            assert!(inspect(&s, &v, &faces).is_err());
        }
        let mut vertices = v.clone();
        vertices[1] = vertices[0];
        assert!(inspect(&s, &vertices, &f).is_err());
        vertices.clone_from(&v);
        vertices[0][0] += MM;
        assert!(inspect(&s, &vertices, &f).is_err());
        vertices.clone_from(&v);
        vertices.last_mut().unwrap()[2] += MM;
        assert!(inspect(&s, &vertices, &f).is_err());
    }

    #[test]
    fn deterministic_opc_package() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        let a = build(&BASE).unwrap();
        let b = build(&BASE).unwrap();
        assert_eq!(a, b);
        assert!(a.bytes.starts_with(b"PK\x03\x04"));
        let eocd = &a.bytes[a.bytes.len() - 22..];
        assert_eq!(&eocd[..12], b"PK\x05\x06\0\0\0\0\x03\0\x03\0");
        let size = u32::from_le_bytes(eocd[12..16].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(eocd[16..20].try_into().unwrap()) as usize;
        assert_eq!(offset + size + 22, a.bytes.len());
        assert_eq!(&a.bytes[offset..offset + 4], b"PK\x01\x02");
        assert_ne!(
            a.bytes,
            build(&Tray {
                wall_mm: 2.1,
                ..BASE
            })
            .unwrap()
            .bytes
        );
    }
}
