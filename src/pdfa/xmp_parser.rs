//! XMP /Metadata stream parsing for the PDF/A-3b validator.
//!
//! Extracts the feature-model facts that the veraPDF MainXMPPackage / XMPPackage /
//! PDFAIdentification / ExtensionSchemaObject rules need: the xpacket header
//! attributes (bytes/encoding), pdfaid part/conformance + their namespace
//! prefixes, the fx:DocumentFileName cross-check value, and the extension-schema
//! field vocabulary.
//!
//! Uses roxmltree for the RDF tree and regex over the raw XMP string for the
//! namespace-prefix checks, since RDF/XML allows any prefix for a given namespace
//! URI (avoids false matches in comments/CDATA — Pitfall 1).

use lopdf::Document;
use regex::Regex;

const PDFAID_NS: &str = "http://www.aiim.org/pdfa/ns/id/";
const PDFA_EXTENSION_NS: &str = "http://www.aiim.org/pdfa/ns/extension/";
const PDFA_PROPERTY_NS: &str = "http://www.aiim.org/pdfa/ns/property#";
const FACTURX_NS: &str = "urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#";

/// Known Factur-X / ZUGFeRD extension-schema field vocabulary.
const FACTURX_FIELD_VOCAB: &[&str] = &[
    "DocumentFileName",
    "DocumentType",
    "Version",
    "ConformanceLevel",
];

#[derive(Debug, Clone)]
pub struct XmpExtensionSchema {
    pub field_names: Vec<String>,
    pub contains_undefined_fields: bool,
}

#[derive(Debug, Clone)]
pub struct XmpFacts {
    /// true when a /Metadata stream was found and decoded
    pub present: bool,
    /// raw XMP text (UTF-8 decoded), or None when absent
    pub raw: Option<String>,
    // XMPPackage facts
    /// `<?xpacket bytes="..."?>` attribute present → non-None means present (rule wants None)
    pub bytes: Option<String>,
    /// `<?xpacket encoding="..."?>` attribute present
    pub encoding: Option<String>,
    /// fx:DocumentFileName
    pub document_file_name: Option<String>,
    // MainXMPPackage facts
    pub contains_pdfa_identification: bool,
    pub part_prefix: Option<String>,
    pub conformance_prefix: Option<String>,
    pub amd_prefix: Option<String>,
    // PDFAIdentification facts
    pub part: Option<u32>,
    pub conformance: Option<String>,
    // ExtensionSchemaObject facts (one per extension-schema block)
    pub extension_schemas: Vec<XmpExtensionSchema>,
}

impl XmpFacts {
    fn empty() -> Self {
        XmpFacts {
            present: false,
            raw: None,
            bytes: None,
            encoding: None,
            document_file_name: None,
            contains_pdfa_identification: false,
            part_prefix: None,
            conformance_prefix: None,
            amd_prefix: None,
            part: None,
            conformance: None,
            extension_schemas: Vec::new(),
        }
    }
}

/// Read and decode the catalog /Metadata stream as UTF-8 text.
pub fn read_xmp_text(doc: &Document) -> Option<String> {
    let catalog = doc.catalog().ok()?;
    let meta_ref = catalog.get(b"Metadata").ok()?;
    let obj_id = match meta_ref {
        lopdf::Object::Reference(id) => *id,
        _ => return None,
    };
    let stream = doc.get_object(obj_id).ok()?.as_stream().ok()?;
    // PDF/A metadata streams are unfiltered; lopdf errors on a missing /Filter.
    let bytes = if stream.dict.get(b"Filter").is_ok() {
        stream.decompressed_content().ok()?
    } else {
        stream.content.clone()
    };
    String::from_utf8(bytes).ok()
}

/// Find the prefix bound to a namespace URI in the raw XMP text, or None.
/// Uses a regex on xmlns bindings to avoid false matches in comments/CDATA.
fn find_namespace_prefix(raw: &str, ns_uri: &str) -> Option<String> {
    // Escape the URI for use in regex
    let escaped = regex::escape(ns_uri);
    let pattern = format!(r#"xmlns(?::([A-Za-z_][\w.-]*))?[\s]*=[\s]*["']{escaped}["']"#);
    let re = Regex::new(&pattern).ok()?;
    let m = re.captures(raw)?;
    // default namespace (no prefix) → return empty string sentinel so callers see Some("")
    Some(m.get(1).map_or("", |g| g.as_str()).to_string())
}

/// Collect all text values of elements/attributes matching `prefix:local_name`
/// anywhere in the document tree.
fn collect_by_qname<'a>(
    node: roxmltree::Node<'a, 'a>,
    ns_uri: &str,
    local_name: &str,
    out: &mut Vec<String>,
) {
    if node.is_element() {
        if node.tag_name().namespace() == Some(ns_uri) && node.tag_name().name() == local_name {
            // collect text content
            let text: String = node
                .children()
                .filter(|n| n.is_text())
                .map(|n| n.text().unwrap_or(""))
                .collect();
            if !text.trim().is_empty() {
                out.push(text.trim().to_string());
            }
        }
        // also check attributes
        for attr in node.attributes() {
            if attr.namespace() == Some(ns_uri) && attr.name() == local_name {
                out.push(attr.value().to_string());
            }
        }
    }
    for child in node.children() {
        collect_by_qname(child, ns_uri, local_name, out);
    }
}

pub fn extract_xmp_facts(doc: &Document) -> XmpFacts {
    let raw = match read_xmp_text(doc) {
        Some(r) => r,
        None => return XmpFacts::empty(),
    };

    let mut facts = XmpFacts::empty();
    facts.present = true;
    facts.raw = Some(raw.clone());

    // xpacket header attributes (rule wants both None/absent)
    let xpacket_header_re = Regex::new(r"<\?xpacket\s+begin[^?]*\?>").unwrap();
    let xpacket_header = xpacket_header_re
        .find(&raw)
        .map(|m| m.as_str().to_string())
        .unwrap_or_default();
    facts.bytes = if Regex::new(r"\bbytes\s*=")
        .unwrap()
        .is_match(&xpacket_header)
    {
        Some("present".to_string())
    } else {
        None
    };
    facts.encoding = if Regex::new(r"\bencoding\s*=")
        .unwrap()
        .is_match(&xpacket_header)
    {
        Some("present".to_string())
    } else {
        None
    };

    // pdfaid namespace prefix — gate on actual bound prefix, not raw URI substring
    let pdfaid_prefix = find_namespace_prefix(&raw, PDFAID_NS);
    facts.part_prefix = pdfaid_prefix.clone();
    facts.conformance_prefix = pdfaid_prefix.clone();
    facts.amd_prefix = pdfaid_prefix.clone();

    // Parse the RDF tree
    let xml_doc = match roxmltree::Document::parse(&raw) {
        Ok(d) => d,
        Err(_) => {
            // Malformed XMP: keep regex-derived facts, leave tree-derived facts None.
            return facts;
        }
    };
    let root = xml_doc.root();

    // pdfaid:part / :conformance matched only within the bound pdfaid namespace
    if pdfaid_prefix.is_some() {
        let mut part_vals = Vec::new();
        collect_by_qname(root, PDFAID_NS, "part", &mut part_vals);
        facts.part = part_vals.first().and_then(|s| s.parse::<u32>().ok());

        let mut conf_vals = Vec::new();
        collect_by_qname(root, PDFAID_NS, "conformance", &mut conf_vals);
        facts.conformance = conf_vals.into_iter().next();
    }

    // PDF/A identification is present only when the pdfaid namespace is actually
    // bound AND it carries a real part or conformance value
    facts.contains_pdfa_identification =
        pdfaid_prefix.is_some() && (facts.part.is_some() || facts.conformance.is_some());

    // fx:DocumentFileName, matched only within the bound Factur-X namespace
    let fx_prefix = find_namespace_prefix(&raw, FACTURX_NS);
    if fx_prefix.is_some() {
        let mut dfn_vals = Vec::new();
        collect_by_qname(root, FACTURX_NS, "DocumentFileName", &mut dfn_vals);
        facts.document_file_name = dfn_vals.into_iter().next();
    }

    // Extension schemas: collect pdfaProperty:name field names per block
    let ext_prefix = find_namespace_prefix(&raw, PDFA_EXTENSION_NS);
    let prop_prefix = find_namespace_prefix(&raw, PDFA_PROPERTY_NS);

    if ext_prefix.is_some() {
        // Collect all pdfaExtension:schemas elements
        let mut schemas_nodes: Vec<roxmltree::Node> = Vec::new();
        collect_schema_nodes(root, PDFA_EXTENSION_NS, "schemas", &mut schemas_nodes);

        for schema_node in schemas_nodes {
            if prop_prefix.is_some() {
                let mut name_vals = Vec::new();
                collect_by_qname(schema_node, PDFA_PROPERTY_NS, "name", &mut name_vals);
                if name_vals.is_empty() {
                    continue;
                }
                let contains_undefined = name_vals
                    .iter()
                    .any(|n| !FACTURX_FIELD_VOCAB.contains(&n.as_str()));
                facts.extension_schemas.push(XmpExtensionSchema {
                    field_names: name_vals,
                    contains_undefined_fields: contains_undefined,
                });
            }
        }
    }

    facts
}

/// Collect element nodes (not text) matching the given ns_uri:local_name.
fn collect_schema_nodes<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
    ns_uri: &str,
    local_name: &str,
    out: &mut Vec<roxmltree::Node<'a, 'input>>,
) {
    if node.is_element()
        && node.tag_name().namespace() == Some(ns_uri)
        && node.tag_name().name() == local_name
    {
        out.push(node);
    }
    for child in node.children() {
        collect_schema_nodes(child, ns_uri, local_name, out);
    }
}
