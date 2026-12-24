//! Merge descriptive XMP and document information into the generated packet.

use super::embedder::EmbedOptions;
use crate::error::EmbedError;
use lopdf::Document;
use std::collections::BTreeMap;

const XML: &str = "http://www.w3.org/XML/1998/namespace";
pub(super) const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const PDF: &str = "http://ns.adobe.com/pdf/1.3/";
const XMP: &str = "http://ns.adobe.com/xap/1.0/";
pub(super) const FX: &str = "urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#";
const EXT: &str = "http://www.aiim.org/pdfa/ns/extension/";
const SCHEMA: &str = "http://www.aiim.org/pdfa/ns/schema#";

type Properties = BTreeMap<(String, String), String>;

pub(super) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('\r', "&#13;")
}

// Literal XML attribute whitespace is normalized on parse. Character references
// retain the decoded value; text content only needs CR protected from EOL folding.
fn escape_attribute(value: &str) -> String {
    escape(value).replace('\n', "&#10;").replace('\t', "&#9;")
}

fn xml_context(node: roxmltree::Node<'_, '_>) -> String {
    let mut context = String::new();
    for name in ["lang", "space"] {
        if let Some(value) = node.ancestors().find_map(|n| n.attribute((XML, name))) {
            context.push_str(&format!(" xml:{name}=\"{}\"", escape_attribute(value)));
        }
    }
    context
}

// Copy a subtree with its inherited namespace bindings. Raw subtree bytes retain
// RDF containers, language alternatives, qualifiers and nested namespace scopes.
fn scoped_node(node: roxmltree::Node<'_, '_>, raw: &str) -> Result<String, EmbedError> {
    let source = &raw[node.range()];
    let end_name = source
        .find([' ', '\t', '\r', '\n', '/', '>'])
        .ok_or_else(|| EmbedError::XmlEncoding("missing XMP element name boundary".into()))?;
    let mut quote = None;
    let opening_end = source
        .char_indices()
        .find_map(|(i, c)| {
            if quote == Some(c) {
                quote = None;
            } else if quote.is_none() && (c == '\'' || c == '"') {
                quote = Some(c);
            } else if quote.is_none() && c == '>' {
                return Some(i);
            }
            None
        })
        .ok_or_else(|| EmbedError::XmlEncoding("missing XMP opening tag boundary".into()))?;
    let mut result = source[..end_name].to_owned();
    // Existing local declarations must not be emitted twice.
    // Reconstruct the opening tag from parsed bindings and attributes, rather
    // than searching attribute text for strings that resemble declarations.
    for ns in node.namespaces() {
        if ns.name() == Some("xml") {
            continue;
        }
        let name = ns
            .name()
            .map(|n| format!("xmlns:{n}"))
            .unwrap_or_else(|| "xmlns".into());
        result.push_str(&format!(" {name}=\"{}\"", escape_attribute(ns.uri())));
    }
    for attr in node.attributes() {
        if attr.namespace() == Some(XML) && matches!(attr.name(), "lang" | "space") {
            continue;
        }
        result.push_str(&format!(
            " {}=\"{}\"",
            &raw[attr.range_qname()],
            escape_attribute(attr.value())
        ));
    }
    result.push_str(&xml_context(node));
    if source[..opening_end].trim_end().ends_with('/') {
        result.push_str("/>");
    } else {
        result.push('>');
        result.push_str(&source[opening_end + 1..]);
    }
    Ok(result)
}

fn property(ns: &str, name: &str, content: &str, context: &str) -> String {
    let ns = escape_attribute(ns);
    format!("<rdf:Description rdf:about=\"\" xmlns:rdf=\"{RDF}\" xmlns:p=\"{ns}\"><p:{name}{context}>{content}</p:{name}></rdf:Description>")
}

pub(super) fn merge(
    doc: &Document,
    mut generated: String,
    opts: &EmbedOptions,
) -> Result<String, EmbedError> {
    let mut properties = Properties::new();
    let mut extension_items = String::new();
    if doc
        .catalog()
        .ok()
        .is_some_and(|c| c.get(b"Metadata").is_ok())
    {
        let raw = crate::pdfa::xmp_parser::read_xmp_text(doc)
            .ok_or_else(|| EmbedError::XmlEncoding("cannot decode existing XMP metadata".into()))?;
        let parsed = roxmltree::Document::parse(&raw)
            .map_err(|e| EmbedError::XmlEncoding(format!("invalid existing XMP metadata: {e}")))?;
        if parsed
            .descendants()
            .flat_map(|n| n.attributes())
            .any(|attr| attr.namespace() == Some(XML) && !matches!(attr.name(), "lang" | "space"))
        {
            return Err(EmbedError::XmlEncoding(
                "unsupported XMP xml:base or XML context attribute".into(),
            ));
        }
        let graphs: Vec<_> = parsed
            .descendants()
            .filter(|n| n.has_tag_name((RDF, "RDF")))
            .collect();
        if graphs.len() != 1 {
            return Err(EmbedError::XmlEncoding("expected one XMP RDF graph".into()));
        }
        for description in graphs[0].children().filter(|n| n.is_element()) {
            // This merger operates on the document subject, not linked resources.
            if !description.has_tag_name((RDF, "Description"))
                || description.attribute((RDF, "about")) != Some("")
                || description.attribute((RDF, "nodeID")).is_some()
                || description.attribute((RDF, "ID")).is_some()
            {
                return Err(EmbedError::XmlEncoding(
                    "unsupported XMP RDF subject or typed node".into(),
                ));
            }
            for node in description.children().filter(|n| n.is_element()) {
                let ns = node.tag_name().namespace().unwrap_or("");
                let name = node.tag_name().name();
                if ns == EXT && name == "schemas" {
                    for item in node
                        .children()
                        .filter(|n| n.has_tag_name((RDF, "Bag")))
                        .flat_map(|n| n.children())
                        .filter(|n| n.has_tag_name((RDF, "li")))
                    {
                        if !item.descendants().any(|n| {
                            n.has_tag_name((SCHEMA, "namespaceURI")) && n.text() == Some(FX)
                        }) {
                            extension_items.push_str(&scoped_node(item, &raw)?);
                        }
                    }
                } else if !owned(ns, name) {
                    let copied = scoped_node(node, &raw)?;
                    properties.insert((ns.into(), name.into()), format!("<rdf:Description rdf:about=\"\" xmlns:rdf=\"{RDF}\">{copied}</rdf:Description>"));
                }
            }
            for attr in description.attributes() {
                if let Some(ns) = attr.namespace() {
                    if ns != RDF && ns != XML && !owned(ns, attr.name()) {
                        properties.insert(
                            (ns.into(), attr.name().into()),
                            property(
                                ns,
                                attr.name(),
                                &escape(attr.value()),
                                &xml_context(description),
                            ),
                        );
                    }
                }
            }
        }
    }
    if let Ok(info) = doc
        .trailer
        .get(b"Info")
        .and_then(|o| doc.dereference(o))
        .and_then(|(_, o)| o.as_dict())
    {
        for (key, ns, name, container) in [
            ("Title", DC, "title", "Alt"),
            ("Author", DC, "creator", "Seq"),
            ("Subject", DC, "description", "Alt"),
            ("Keywords", PDF, "Keywords", ""),
            ("Producer", PDF, "Producer", ""),
            ("Creator", XMP, "CreatorTool", ""),
        ] {
            if let Ok(value) = info.get(key.as_bytes()).and_then(lopdf::decode_text_string) {
                let text = escape(&value);
                let content = match container {
                    "Alt" => {
                        format!("<rdf:Alt><rdf:li xml:lang=\"x-default\">{text}</rdf:li></rdf:Alt>")
                    }
                    "Seq" => format!("<rdf:Seq><rdf:li>{text}</rdf:li></rdf:Seq>"),
                    _ => text,
                };
                properties
                    .entry((ns.into(), name.into()))
                    .or_insert_with(|| property(ns, name, &content, ""));
            }
        }
        for (key, name) in [("CreationDate", "CreateDate"), ("ModDate", "ModifyDate")] {
            if let Some(date) = info.get(key.as_bytes()).ok().and_then(|o| o.as_datetime()) {
                let date: chrono::DateTime<chrono::FixedOffset> = date
                    .try_into()
                    .map_err(|e| EmbedError::XmlEncoding(format!("invalid PDF {key}: {e}")))?;
                properties
                    .entry((XMP.into(), name.into()))
                    .or_insert_with(|| property(XMP, name, &date.to_rfc3339(), ""));
            }
        }
    }
    if opts.producer.is_some() {
        properties.remove(&(PDF.into(), "Producer".into()));
    }
    if opts.creator.is_some() {
        properties.remove(&(XMP.into(), "CreatorTool".into()));
    }
    // Remove generated defaults only when the input provides that property.
    let parsed = roxmltree::Document::parse(&generated)
        .map_err(|e| EmbedError::XmlEncoding(e.to_string()))?;
    let mut ranges: Vec<_> = parsed
        .descendants()
        .filter(|n| {
            n.is_element()
                && n.parent().is_some_and(|p| {
                    p.has_tag_name((RDF, "Description"))
                        && p.parent().is_some_and(|p| p.has_tag_name((RDF, "RDF")))
                })
                && properties.contains_key(&(
                    n.tag_name().namespace().unwrap_or("").into(),
                    n.tag_name().name().into(),
                ))
        })
        .map(|n| n.range())
        .collect();
    ranges.sort_by_key(|r| std::cmp::Reverse(r.start));
    for range in ranges {
        generated.replace_range(range, "");
    }
    generated = generated.replacen("</rdf:Bag>", &format!("{extension_items}</rdf:Bag>"), 1);
    let preserved: String = properties.into_values().collect();
    let merged = generated.replace("</rdf:RDF>", &format!("{preserved}</rdf:RDF>"));
    roxmltree::Document::parse(&merged)
        .map_err(|e| EmbedError::XmlEncoding(format!("invalid merged XMP metadata: {e}")))?;
    Ok(merged)
}

fn owned(ns: &str, name: &str) -> bool {
    ns == FX || ns == "http://www.aiim.org/pdfa/ns/id/" || (ns == DC && name == "format")
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Object, Stream};

    fn embed_metadata(raw: &str) -> Result<String, EmbedError> {
        let mut doc = Document::with_version("1.7");
        let pages = doc.add_object(
            dictionary! { "Type" => "Pages", "Kids" => Vec::<Object>::new(), "Count" => 0 },
        );
        let metadata = doc.add_object(Stream::new(
            dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
            raw.as_bytes().to_vec(),
        ));
        let root = doc.add_object(
            dictionary! { "Type" => "Catalog", "Pages" => pages, "Metadata" => metadata },
        );
        doc.trailer.set("Root", root);
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        let bytes = crate::pdf::embed_xml(&bytes, "<Invoice/>", EmbedOptions::default())?;
        Ok(crate::pdfa::xmp_parser::read_xmp_text(&Document::load_mem(&bytes).unwrap()).unwrap())
    }

    fn packet(body: &str) -> String {
        format!(
            r#"<rdf:RDF xmlns:rdf="{RDF}" xmlns:dc="{DC}" xmlns:c="urn:custom">{body}</rdf:RDF>"#
        )
    }

    #[test]
    fn untrusted_rdf_property_cannot_delete_overlapping_generated_ranges() {
        let raw =
            packet(r#"<rdf:Description rdf:about=""><rdf:li>attack</rdf:li></rdf:Description>"#);
        let result = std::panic::catch_unwind(|| embed_metadata(&raw));
        let output = result
            .expect("valid XML must return a Result, not panic")
            .unwrap();
        let parsed = roxmltree::Document::parse(&output).unwrap();
        assert!(parsed
            .descendants()
            .any(|n| n.has_tag_name((SCHEMA, "namespaceURI")) && n.text() == Some(FX)));
        assert!(parsed
            .descendants()
            .any(|n| n.has_tag_name((RDF, "li")) && n.text() == Some("attack")));
    }

    #[test]
    fn inherited_xml_language_is_not_serialized_as_a_property() {
        let raw = packet(
            r#"<rdf:Description rdf:about="" xml:lang="de" c:label="Titel"><dc:title>Titel</dc:title></rdf:Description>"#,
        );
        let output = embed_metadata(&raw).unwrap();
        let parsed = roxmltree::Document::parse(&output).unwrap();
        for (ns, name) in [(DC, "title"), ("urn:custom", "label")] {
            let node = parsed
                .descendants()
                .find(|n| n.has_tag_name((ns, name)))
                .unwrap();
            assert_eq!(
                node.attribute(("http://www.w3.org/XML/1998/namespace", "lang")),
                Some("de")
            );
        }
        assert!(!parsed
            .descendants()
            .any(|n| n.has_tag_name(("http://www.w3.org/XML/1998/namespace", "lang"))));
    }

    #[test]
    fn xml_base_is_rejected_instead_of_changing_relative_resource_meaning() {
        let raw = packet(
            r#"<rdf:Description rdf:about="" xml:base="https://example.org/"><c:link rdf:resource="relative"/></rdf:Description>"#,
        );
        assert!(matches!(
            embed_metadata(&raw),
            Err(EmbedError::XmlEncoding(_))
        ));
    }

    #[test]
    fn attribute_text_cannot_impersonate_a_namespace_declaration() {
        let raw = packet(
            r#"<rdf:Description rdf:about=""><c:field note="literal xmlns:c= marker">kept</c:field></rdf:Description>"#,
        );
        let output = embed_metadata(&raw).unwrap();
        let parsed = roxmltree::Document::parse(&output).unwrap();
        let field = parsed
            .descendants()
            .find(|n| n.has_tag_name(("urn:custom", "field")))
            .unwrap();
        assert_eq!(field.text(), Some("kept"));
        assert_eq!(
            field
                .attributes()
                .find(|a| a.namespace().is_none() && a.name() == "note")
                .map(|a| a.value()),
            Some("literal xmlns:c= marker")
        );
    }

    #[test]
    fn named_blank_and_typed_rdf_subjects_are_rejected() {
        for body in [
            r#"<rdf:Description rdf:nodeID="blank"><c:field>kept</c:field></rdf:Description>"#,
            r#"<rdf:Description rdf:ID="named"><c:field>kept</c:field></rdf:Description>"#,
            r#"<c:Typed rdf:about=""><c:field>kept</c:field></c:Typed>"#,
            r#"<rdf:Description><c:field>anonymous</c:field></rdf:Description>"#,
        ] {
            assert!(
                matches!(
                    embed_metadata(&packet(body)),
                    Err(EmbedError::XmlEncoding(_))
                ),
                "{body}"
            );
        }
    }
    #[test]
    fn ancestor_language_and_space_survive_subtree_copying() {
        let raw = packet(r#"<rdf:Description rdf:about="" c:label="Titel"><dc:title>Titel</dc:title></rdf:Description>"#)
            .replacen("<rdf:RDF ", "<rdf:RDF xml:lang=\"de\" xml:space=\"preserve\" ", 1);
        let output = embed_metadata(&raw).unwrap();
        let parsed = roxmltree::Document::parse(&output).unwrap();
        for (ns, name) in [(DC, "title"), ("urn:custom", "label")] {
            let node = parsed
                .descendants()
                .find(|n| n.has_tag_name((ns, name)))
                .unwrap();
            assert_eq!(node.attribute((XML, "lang")), Some("de"));
            assert_eq!(node.attribute((XML, "space")), Some("preserve"));
        }
    }

    #[test]
    fn deeply_nested_metadata_returns_without_recursive_traversal() {
        let body = format!(
            "<rdf:Description rdf:about=\"\">{}value{}</rdf:Description>",
            "<c:field>".repeat(2000),
            "</c:field>".repeat(2000)
        );
        let result = std::panic::catch_unwind(|| embed_metadata(&packet(&body)));
        let output = result.expect("metadata traversal must not panic").unwrap();
        assert!(roxmltree::Document::parse(&output).is_ok());
    }
    #[test]
    fn attribute_whitespace_and_escaping_survive_repeated_embedding() {
        let mut raw = packet(
            r#"<rdf:Description rdf:about=""><c:field c:note="a&#10;b&#9;c&#13;d &amp; &quot; &apos; &lt; &gt; &#38;#10; é"/></rdf:Description>"#,
        );
        for _ in 0..3 {
            raw = embed_metadata(&raw).unwrap();
            let parsed = roxmltree::Document::parse(&raw).unwrap();
            let node = parsed
                .descendants()
                .find(|n| n.has_tag_name(("urn:custom", "field")))
                .unwrap();
            assert_eq!(
                node.attribute(("urn:custom", "note")),
                Some("a\nb\tc\rd & \" ' < > &#10; é")
            );
        }
    }

    #[test]
    fn shorthand_attribute_whitespace_survives_property_conversion() {
        let mut raw = packet(r#"<rdf:Description rdf:about="" c:note="a&#10;b&#9;c&#13;d"/>"#);
        for _ in 0..3 {
            raw = embed_metadata(&raw).unwrap();
            let parsed = roxmltree::Document::parse(&raw).unwrap();
            let node = parsed
                .descendants()
                .find(|n| n.has_tag_name(("urn:custom", "note")))
                .unwrap();
            assert_eq!(node.text(), Some("a\nb\tc\rd"));
        }
    }
}
