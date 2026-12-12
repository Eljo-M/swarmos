// SPDX-License-Identifier: MIT
//! A small model can choose the visual language in a few tokens. Expand
//! those choices to complete, editable CSS before hashing the draft.
//! No strings from the model are interpolated into a stylesheet.
use super::*;
use serde_json::{json, Value};

const BAD_STYLE:&str="The model did not return a supported visual style. Review the brief or enter the files yourself.";

const COLORS: [(&str, [&str; 7]); 8] = [
    // Background, surface, text, border, accent, action text, selected fill.
    (
        "pine",
        [
            "#e5ebe5", "#f8f9f4", "#16372f", "#9aada4", "#115c47", "#ffffff", "#d3ead9",
        ],
    ),
    (
        "clay",
        [
            "#f4e8d8", "#fffbf3", "#482619", "#bd9f8a", "#9d3822", "#fff9f4", "#f6decc",
        ],
    ),
    (
        "cobalt",
        [
            "#e8eef7", "#ffffff", "#142b46", "#9caec8", "#184ec1", "#ffffff", "#dde9ff",
        ],
    ),
    (
        "berry",
        [
            "#f0e8ed", "#fffbfe", "#482942", "#bba4b4", "#833760", "#ffffff", "#f0dce8",
        ],
    ),
    (
        "graphite",
        [
            "#111316", "#1e2126", "#f1f3f7", "#656c76", "#e0e6ee", "#16191b", "#2b3138",
        ],
    ),
    (
        "midnight",
        [
            "#101728", "#17223a", "#eaf0ff", "#52698e", "#a7c5ff", "#0a1b39", "#253757",
        ],
    ),
    (
        "spruce",
        [
            "#0d1817", "#142625", "#f1f8f4", "#4b706c", "#9de6c5", "#0e251d", "#23443a",
        ],
    ),
    (
        "ink",
        [
            "#f2efe9", "#fffef9", "#1a2022", "#a5a39d", "#262d32", "#ffffff", "#ebe8df",
        ],
    ),
];
const SHAPE: &[&str] = &["square", "soft", "round"];
const WIDTH: &[&str] = &["compact", "regular", "wide"];
const TYPE: &[&str] = &["sans", "serif", "mono"];
const FRAME: &[&str] = &["card", "sheet", "rule"];
const SPACING: &[&str] = &["dense", "comfortable"];
pub(super) fn schema() -> Value {
    let palette = COLORS.iter().map(|(name, _)| *name).collect::<Vec<_>>();
    let choice = |values: &[&str]| json!({"type":"string","enum":values});
    json!({"type":"object","properties":{"palette":choice(&palette),"shape":choice(SHAPE),"width":choice(WIDTH),
        "titles":choice(TYPE),"frame":choice(FRAME),"spacing":choice(SPACING)},
        "required":["palette","shape","width","titles","frame","spacing"],"additionalProperties":false})
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Design {
    palette: String,
    shape: String,
    width: String,
    titles: String,
    frame: String,
    spacing: String,
}
pub(super) fn render(input: &str) -> Result<String> {
    let d: Design = serde_json::from_str(input).map_err(|_| BAD_STYLE)?;
    let (_, [canvas, paper, ink, border, accent, on_accent, tint]) = COLORS
        .iter()
        .find(|(id, _)| *id == d.palette)
        .ok_or(BAD_STYLE)?;
    let scheme = if matches!(d.palette.as_str(), "midnight" | "graphite" | "spruce") {
        "dark"
    } else {
        "light"
    };
    let (radius, surface) = match d.shape.as_str() {
        "square" => (2, 3),
        "soft" => (9, 17),
        "round" => (17, 28),
        _ => return Err(BAD_STYLE.into()),
    };
    let width = match d.width.as_str() {
        "compact" => 422,
        "regular" => 552,
        "wide" => 872,
        _ => return Err(BAD_STYLE.into()),
    };
    let (gap, padding) = match d.spacing.as_str() {
        "dense" => (12, 25),
        "comfortable" => (18, 38),
        _ => return Err(BAD_STYLE.into()),
    };
    let title = match d.titles.as_str() {
        "sans" => "system-ui, sans-serif",
        "serif" => "Georgia, 'DejaVu Serif', serif",
        "mono" => "'Cascadia Code', 'DejaVu Sans Mono', monospace",
        _ => return Err(BAD_STYLE.into()),
    };
    let frame=match d.frame.as_str(){
        "card"=>"background: var(--paper); border-radius: var(--surface); box-shadow: 0 14px 42px rgb(0 0 0 / 8%);",
        "sheet"=>"background: var(--paper); border: 1px solid var(--line); border-radius: var(--surface);",
        "rule"=>"border-top: 4px solid var(--accent); padding-inline: 0;",
        _=>return Err(BAD_STYLE.into()),
    };
    Ok(format!(
        r#":root {{
  color-scheme: {scheme};
  --canvas: {canvas};
  --paper: {paper};
  --ink: {ink};
  --line: {border};
  --accent: {accent};
  --action: {on_accent};
  --soft: {tint};
  --radius: {radius}px;
  --surface: {surface}px;
  --gap: {gap}px;
}}
*, *::before, *::after {{ box-sizing: border-box; }}
body {{
  min-height: 100vh; margin: 0; display: flex; padding: clamp(18px, 4vw, 48px);
  color: var(--ink); background: var(--canvas);
  font: 16px/1.5 system-ui, sans-serif; font-variant-numeric: tabular-nums; overflow-wrap: anywhere;
}}
[data-project] {{
  width: min(100%, {width}px); margin: auto; min-width: 0;
  padding: clamp(20px, 5vw, {padding}px); {frame}
}}
h1, h2, h3 {{ font-family: {title}; letter-spacing: -.035em; line-height: 1.15; text-wrap: balance; }}
h1 {{ font-size: clamp(1.65rem, 4vw, 2.25rem); margin: 0 0 1.6rem; }}
p, section, ul, ol, fieldset {{ margin-block: var(--gap); }}
ul, ol {{ padding-inline-start: 1.4em; }}
li {{ padding: 6px 0; }}
label {{ display: block; font-size: .9rem; font-weight: 600; margin: var(--gap) 0 6px; }}
input, select, textarea, button {{
  font: inherit; max-width: 100%; min-height: 46px; padding: 11px 14px;
  color: var(--ink); background-color: var(--paper); border-radius: var(--radius); border: 1px solid var(--line);
}}
input:not([type=checkbox],[type=radio]), select, textarea {{ width: 100%; display: block; }}
textarea {{ resize: vertical; min-height: 6rem; }}
button {{
  cursor: pointer; background: var(--accent); color: var(--action); font-weight: 625;
  padding-inline: 1.35em; border: none; margin: var(--gap) .25em 0 0;
}}
button:only-of-type {{ width: 100%; margin-right: 0; }}
button:hover {{ filter: brightness(.93); }}
button:disabled {{ cursor: default; opacity: .6; }}
:focus-visible {{ outline: 3px solid var(--accent); outline-offset: 3px; }}
output, [role=status] {{
  display: block; margin-top: var(--gap); padding: 12px 18px; border-radius: var(--radius);
  font-size: 1.5rem; line-height: 1.35; font-weight: 600; letter-spacing: -.025em; background: var(--soft);
}}
output:empty {{ min-height: 3.5rem; }}
table {{ width: 100%; border-collapse: collapse; table-layout: fixed; }}
td, th {{ text-align: start; overflow-wrap: anywhere; padding: 6px; border-bottom: 1px solid var(--line); }}
[hidden] {{ display: none; }}
"#
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_design_instead_of_raw_css() {
        let mut d = json!({"palette":"pine","shape":"round","width":"regular","titles":"serif","frame":"card","spacing":"comfortable"});
        for (id, _) in COLORS {
            d["palette"] = json!(id);
            let css = render(&d.to_string()).unwrap();
            assert!(css.contains(":focus-visible") && css.ends_with("}\n") && css.len() < 4200);
            assert!(!css.contains("url(") && !css.contains('@') && safe_text(&css));
        }
        for k in [
            "palette",
            "shape",
            "width",
            "titles",
            "frame",
            "spacing",
            "untrusted",
        ] {
            let mut bad = d.clone();
            bad[k] = json!("something else");
            assert!(render(&bad.to_string()).is_err());
        }
        assert!(render("body {}").is_err());
    }
    fn lightness(col: &str) -> f64 {
        let channel = |i| {
            let c = u8::from_str_radix(&col[i..i + 2], 16).unwrap() as f64 / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
    }
    #[test]
    fn palettes_keep_readable_text() {
        for (id, [canvas, sheet, text, _, accent, button, tint]) in COLORS {
            for (a, b) in [
                (text, canvas),
                (text, sheet),
                (text, tint),
                (button, accent),
            ] {
                let (x, y) = (lightness(a), lightness(b));
                assert!(
                    (x.max(y) + 0.05) / (x.min(y) + 0.05) >= 4.5,
                    "{id}: {a} {b}"
                );
            }
        }
    }
}
