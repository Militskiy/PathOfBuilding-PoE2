//! Structural validation and lookup on disposable PoB2 XML. A snapshot is never edited in place.
use anyhow::{Context, Result, ensure};
use xmltree::Element;

pub const MAX_XML: usize = 8_000_000;

pub fn parse(xml: &str) -> Result<Element> {
    ensure!(
        xml.len() <= MAX_XML && !xml.contains("<!") && !xml.contains('\0'),
        "Only bounded PoB2 XML without declarations is supported"
    );
    // Reject pathological nesting before constructing a recursive XML tree.
    let mut depth = 0_i32;
    for tag in xml.split('<').skip(1) {
        let (tag, _) = tag.split_once('>').context("Unclosed XML tag")?;
        if tag.starts_with('/') {
            depth -= 1;
        } else if !tag.starts_with('?') && !tag.trim_end().ends_with('/') {
            depth += 1;
        }
        ensure!((0..=96).contains(&depth), "Invalid build depth");
    }
    ensure!(depth == 0, "Incomplete build");
    let root = Element::parse(xml.as_bytes()).map_err(|_| anyhow::anyhow!("Malformed PoB2 XML"))?;
    ensure!(root.name == "PathOfBuilding2", "Unexpected build type");
    for name in ["Build", "Items", "Skills", "Tree"] {
        ensure!(
            children(&root, name).count() == 1,
            "Expected one {name} section"
        );
    }
    let build = root.get_child("Build").unwrap();
    ensure!(
        attr(build, "targetVersion").is_some()
            && attr(build, "level")
                .and_then(|s| s.parse::<u8>().ok())
                .is_some_and(|v| (1..=100).contains(&v)),
        "Missing target or level"
    );
    Ok(root)
}
pub fn attr<'a>(element: &'a Element, key: &str) -> Option<&'a str> {
    element.attributes.get(key).map(|s| s.as_str())
}
pub fn children<'a>(element: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> {
    element
        .children
        .iter()
        .filter_map(|child| child.as_element())
        .filter(move |child| child.name == name)
}
pub fn slot_raw<'a>(
    root: &'a Element,
    set_id: &str,
    slot_name: &str,
) -> Option<std::borrow::Cow<'a, str>> {
    let items = root.get_child("Items")?;
    let set = children(items, "ItemSet").find(|s| attr(s, "id") == Some(set_id))?;
    let slot = children(set, "Slot").find(|s| attr(s, "name") == Some(slot_name))?;
    let id = attr(slot, "itemId")?;
    children(items, "Item")
        .find(|s| attr(s, "id") == Some(id))?
        .get_text()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::DEMO;
    #[test]
    fn rejects_truncated_and_ambiguous_documents() {
        for value in [
            DEMO.replace("</Tree>", "</Unknown>"),
            DEMO.replace("<Build ", "<Build/><Build "),
            DEMO.replace("<Tree ", "<!DOCTYPE Tree><Tree "),
            DEMO.replace("</Tree>", ""),
            format!("{DEMO}{DEMO}"),
        ] {
            assert!(parse(&value).is_err());
        }
        let doc = parse(DEMO).unwrap();
        assert!(
            slot_raw(&doc, "1", "Gloves")
                .unwrap()
                .contains("Trial Grasp")
        );
        assert!(slot_raw(&doc, "2", "Boots").is_none());
    }
}
