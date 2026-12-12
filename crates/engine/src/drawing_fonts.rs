//! Fonts a drawing carries (happypaint v0.241.27): each `font` asset is
//! registered under the family name its text uses, for this run. A name
//! already taken by a different font gets a suffix and the drawing's text is
//! renamed to match, so two drawings with different fonts of one name both
//! look right. A font that can't be read (WOFF2) is skipped: its text keeps
//! the pixels it was saved with until it is edited.

use onepaint_doc::{Document, Node};
use serde_json::Value;

/// Register the document's fonts; renames its text where a name was taken.
pub fn register(doc: &mut Document) {
    let mut renames = Vec::new();
    for a in onepaint_formats::assets_of(doc).into_iter().filter(|a| a.kind == "font") {
        let ok_id =
            !a.id.is_empty() && a.id.len() <= 120 && a.id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b' ');
        let Some(sfnt) = onepaint_formats::font::to_sfnt(&a.bytes).filter(|_| ok_id) else { continue };
        let suffix: String = a.sha256.clone().unwrap_or_else(|| onepaint_formats::fnv_pair(&a.bytes)).chars().take(8).collect();
        if let onepaint_text::Registered::Renamed(to) = onepaint_text::register_font(&a.id, &sfnt, &suffix) {
            renames.push((a.id.clone(), to));
        }
    }
    if !renames.is_empty() {
        for n in &mut doc.root {
            rename_in(n, &renames);
        }
    }
}

fn rename_in(n: &mut Node, renames: &[(String, String)]) {
    match n {
        Node::Group(g) => g.children.iter_mut().for_each(|c| rename_in(c, renames)),
        Node::Layer(l) => {
            for k in ["texts", "text"] {
                if let Some(v) = l.extra.get_mut(k) {
                    rename_value(v, renames);
                }
            }
        }
    }
}

/// Rename families in every `fontFamily` under `v`.
fn rename_value(v: &mut Value, renames: &[(String, String)]) {
    match v {
        Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                match x {
                    Value::String(s) if k == "fontFamily" => *s = rename_stack(s, renames),
                    _ => rename_value(x, renames),
                }
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| rename_value(x, renames)),
        _ => {}
    }
}

/// A CSS stack with each family named in `renames` replaced.
pub fn rename_stack(stack: &str, renames: &[(String, String)]) -> String {
    stack
        .split(',')
        .map(|raw| {
            let name = raw.trim().trim_matches(|c| c == '"' || c == '\'');
            match renames.iter().find(|(from, _)| from == name) {
                Some((_, to)) => format!("\"{to}\""),
                None => raw.trim().to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    #[test]
    fn stacks_rename_only_the_named_family() {
        let r = [("MyFace".to_string(), "MyFace--abcd1234".to_string())];
        assert_eq!(super::rename_stack("\"MyFace\", Georgia, serif", &r), "\"MyFace--abcd1234\", Georgia, serif");
        assert_eq!(super::rename_stack("Other, sans-serif", &r), "Other, sans-serif");
    }
}
