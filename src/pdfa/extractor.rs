//! lopdf → PropertyBag[] adapters for the PDF/A-3b validator.
//!
//! Each veraPDF feature-model object type has one adapter returning a
//! `Vec<PropertyBag>`. Multi-instance object types (EmbeddedFile,
//! CosFileSpecification, PDAction, PDNamedAction, PDFont, ExtensionSchemaObject)
//! may return many bags or an empty vec; single-instance types return exactly
//! one bag when the structure exists and an empty vec otherwise.

use lopdf::{Document, Object, ObjectId};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

use crate::pdfa::evaluator::PropertyBag;
use crate::pdfa::xmp_parser::{extract_xmp_facts, XmpFacts};

/// Single-instance object types: an empty bag array means a structural failure.
pub const SINGLE_INSTANCE_TYPES: &[&str] = &[
    "CosDocument",
    "CosTrailer",
    "PDDocument",
    "PDMetadata",
    "XMPPackage",
    "MainXMPPackage",
    "PDFAIdentification",
    "ICCOutputProfile",
];

/// Helper: resolve an indirect reference to a dictionary (cloned).
fn resolve_dict(doc: &Document, obj: &Object) -> Option<lopdf::Dictionary> {
    match obj {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_dict().ok().cloned(),
        Object::Dictionary(d) => Some(d.clone()),
        _ => None,
    }
}

/// Helper: resolve an indirect reference to a stream (cloned).
fn resolve_stream(doc: &Document, obj: &Object) -> Option<lopdf::Stream> {
    match obj {
        Object::Reference(id) => doc.get_object(*id).ok()?.as_stream().ok().cloned(),
        Object::Stream(s) => Some(s.clone()),
        _ => None,
    }
}

/// Get a name from a PDF name object as a plain String (strips leading '/').
fn name_to_string(obj: &Object) -> Option<String> {
    match obj {
        Object::Name(n) => String::from_utf8(n.clone()).ok(),
        _ => None,
    }
}

/// Decode a PDF string (String or HexString or Name) to a Rust String.
fn pdf_string_to_string(obj: &Object) -> Option<String> {
    match obj {
        Object::String(bytes, _) => String::from_utf8(bytes.clone())
            .ok()
            .or_else(|| Some(String::from_utf8_lossy(bytes).into_owned())),
        Object::Name(n) => String::from_utf8(n.clone()).ok(),
        _ => None,
    }
}

// ─── CosDocument ─────────────────────────────────────────────────────────────

fn extract_cos_document(doc: &Document) -> Vec<PropertyBag> {
    // Check if trailer has an /ID array
    let has_id = doc.trailer.get(b"ID").is_ok();
    let mut bag = PropertyBag::new();
    bag.insert("isLinearized".to_string(), json!(false));
    bag.insert("firstPageID".to_string(), Value::Null);
    bag.insert("lastID".to_string(), json!(has_id));
    vec![bag]
}

// ─── CosTrailer ──────────────────────────────────────────────────────────────

fn extract_cos_trailer(doc: &Document) -> Vec<PropertyBag> {
    let is_encrypted = doc.trailer.get(b"Encrypt").is_ok();
    let mut bag = PropertyBag::new();
    bag.insert("isEncrypted".to_string(), json!(is_encrypted));
    vec![bag]
}

// ─── PDDocument ──────────────────────────────────────────────────────────────

fn extract_pd_document(doc: &Document) -> Vec<PropertyBag> {
    let catalog = match doc.catalog() {
        Ok(c) => c,
        Err(_) => return vec![],
    };
    let contains_aa = catalog.get(b"AA").is_ok();
    let contains_metadata = catalog.get(b"Metadata").is_ok();
    let mut bag = PropertyBag::new();
    bag.insert("containsAA".to_string(), json!(contains_aa));
    bag.insert("containsMetadata".to_string(), json!(contains_metadata));
    vec![bag]
}

// ─── PDMetadata ──────────────────────────────────────────────────────────────

fn extract_pd_metadata(doc: &Document) -> Vec<PropertyBag> {
    let catalog = match doc.catalog() {
        Ok(c) => c,
        Err(_) => return vec![],
    };
    let meta_ref = match catalog.get(b"Metadata") {
        Ok(r) => r.clone(),
        Err(_) => return vec![],
    };
    // Resolve to stream
    let stream = match resolve_stream(doc, &meta_ref) {
        Some(s) => s,
        None => return vec![],
    };
    let has_filter = stream.dict.get(b"Filter").is_ok();
    let mut bag = PropertyBag::new();
    bag.insert("isCatalogMetadata".to_string(), json!(true));
    bag.insert(
        "Filter".to_string(),
        if has_filter {
            json!("present")
        } else {
            Value::Null
        },
    );
    vec![bag]
}

// ─── XMPPackage / MainXMPPackage / PDFAIdentification / ExtensionSchemaObject ──

fn extract_xmp_package(xmp: &XmpFacts) -> Vec<PropertyBag> {
    if !xmp.present {
        return vec![];
    }
    let mut bag = PropertyBag::new();
    bag.insert(
        "bytes".to_string(),
        xmp.bytes.as_ref().map(|s| json!(s)).unwrap_or(Value::Null),
    );
    bag.insert(
        "encoding".to_string(),
        xmp.encoding
            .as_ref()
            .map(|s| json!(s))
            .unwrap_or(Value::Null),
    );
    vec![bag]
}

fn extract_main_xmp_package(xmp: &XmpFacts) -> Vec<PropertyBag> {
    if !xmp.present {
        return vec![];
    }
    let mut bag = PropertyBag::new();
    bag.insert(
        "containsPDFAIdentification".to_string(),
        json!(xmp.contains_pdfa_identification),
    );
    bag.insert(
        "partPrefix".to_string(),
        xmp.part_prefix
            .as_ref()
            .map(|s| json!(s))
            .unwrap_or(Value::Null),
    );
    bag.insert(
        "conformancePrefix".to_string(),
        xmp.conformance_prefix
            .as_ref()
            .map(|s| json!(s))
            .unwrap_or(Value::Null),
    );
    bag.insert(
        "amdPrefix".to_string(),
        xmp.amd_prefix
            .as_ref()
            .map(|s| json!(s))
            .unwrap_or(Value::Null),
    );
    vec![bag]
}

fn extract_pdfa_identification(xmp: &XmpFacts) -> Vec<PropertyBag> {
    if !xmp.present || !xmp.contains_pdfa_identification {
        return vec![];
    }
    let mut bag = PropertyBag::new();
    bag.insert(
        "part".to_string(),
        xmp.part.map(|p| json!(p)).unwrap_or(Value::Null),
    );
    bag.insert(
        "conformance".to_string(),
        xmp.conformance
            .as_ref()
            .map(|s| json!(s))
            .unwrap_or(Value::Null),
    );
    vec![bag]
}

fn extract_extension_schemas(xmp: &XmpFacts) -> Vec<PropertyBag> {
    if !xmp.present {
        return vec![];
    }
    xmp.extension_schemas
        .iter()
        .map(|s| {
            let mut bag = PropertyBag::new();
            bag.insert(
                "containsUndefinedFields".to_string(),
                json!(s.contains_undefined_fields),
            );
            bag
        })
        .collect()
}

// ─── EmbeddedFiles name tree ──────────────────────────────────────────────────

#[derive(Debug)]
struct FileSpecEntry {
    name: String,
    dict: lopdf::Dictionary,
    obj_id: Option<ObjectId>,
}

/// Walk one Names array leaf: [name, filespec, name, filespec, ...]
fn collect_names_array(doc: &Document, arr: &[Object], entries: &mut Vec<FileSpecEntry>) {
    let mut i = 0;
    while i + 1 < arr.len() {
        let name_obj = &arr[i];
        let name = pdf_string_to_string(name_obj).unwrap_or_else(|| format!("{name_obj:?}"));
        let spec_obj = &arr[i + 1];
        let (dict_opt, id_opt) = match spec_obj {
            Object::Reference(id) => {
                let resolved = doc
                    .get_object(*id)
                    .ok()
                    .and_then(|o| o.as_dict().ok().cloned());
                (resolved, Some(*id))
            }
            Object::Dictionary(d) => (Some(d.clone()), None),
            _ => (None, None),
        };
        if let Some(dict) = dict_opt {
            entries.push(FileSpecEntry {
                name,
                dict,
                obj_id: id_opt,
            });
        }
        i += 2;
    }
}

/// Recursively walk a name-tree node (handles /Names leaf and /Kids intermediate).
fn collect_name_tree_node(
    doc: &Document,
    dict: &lopdf::Dictionary,
    entries: &mut Vec<FileSpecEntry>,
    seen: &mut HashSet<ObjectId>,
) {
    // /Names leaf
    if let Ok(Object::Array(names)) = dict.get(b"Names") {
        let names = names.clone();
        collect_names_array(doc, &names, entries);
        return;
    }
    // /Kids intermediate
    if let Ok(Object::Array(kids)) = dict.get(b"Kids") {
        let kids = kids.clone();
        for kid_obj in &kids {
            match kid_obj {
                Object::Reference(id) => {
                    if !seen.insert(*id) {
                        continue; // cycle guard
                    }
                    if let Ok(kid_dict) = doc.get_object(*id).and_then(|o| o.as_dict().cloned()) {
                        collect_name_tree_node(doc, &kid_dict, entries, seen);
                    }
                }
                Object::Dictionary(d) => {
                    collect_name_tree_node(doc, d, entries, seen);
                }
                _ => {}
            }
        }
    }
}

fn collect_file_specs(doc: &Document) -> Vec<FileSpecEntry> {
    let mut entries = Vec::new();
    let catalog = match doc.catalog() {
        Ok(c) => c,
        Err(_) => return entries,
    };
    let names_obj = match catalog.get(b"Names") {
        Ok(o) => o.clone(),
        Err(_) => return entries,
    };
    let names_dict = match resolve_dict(doc, &names_obj) {
        Some(d) => d.clone(),
        None => return entries,
    };
    let ef_obj = match names_dict.get(b"EmbeddedFiles") {
        Ok(o) => o.clone(),
        Err(_) => return entries,
    };
    let ef_dict = match resolve_dict(doc, &ef_obj) {
        Some(d) => d.clone(),
        None => return entries,
    };
    let mut seen = HashSet::new();
    collect_name_tree_node(doc, &ef_dict, &mut entries, &mut seen);
    entries
}

/// Collect the set of object IDs referenced from catalog /AF array.
fn catalog_af_ids(doc: &Document) -> HashSet<ObjectId> {
    let mut ids = HashSet::new();
    let catalog = match doc.catalog() {
        Ok(c) => c,
        Err(_) => return ids,
    };
    let af_obj = match catalog.get(b"AF") {
        Ok(o) => o.clone(),
        Err(_) => return ids,
    };
    let arr = match &af_obj {
        Object::Array(a) => a.clone(),
        Object::Reference(id) => match doc
            .get_object(*id)
            .ok()
            .and_then(|o| o.as_array().ok().cloned())
        {
            Some(a) => a,
            None => return ids,
        },
        _ => return ids,
    };
    for item in &arr {
        if let Object::Reference(id) = item {
            ids.insert(*id);
        }
    }
    ids
}

fn extract_embedded_files(doc: &Document) -> Vec<PropertyBag> {
    collect_file_specs(doc)
        .into_iter()
        .map(|entry| {
            let mut bag = PropertyBag::new();
            // Look for /EF/F stream → /Subtype
            let subtype: Value = (|| {
                let ef_obj = entry.dict.get(b"EF").ok()?.clone();
                let ef_dict = resolve_dict(doc, &ef_obj)?;
                let f_obj = ef_dict.get(b"F").ok()?.clone();
                let stream = resolve_stream(doc, &f_obj)?;
                let st_obj = stream.dict.get(b"Subtype").ok()?;
                let s = name_to_string(st_obj)?;
                Some(json!(s))
            })()
            .unwrap_or(Value::Null);
            bag.insert("Subtype".to_string(), subtype);
            bag
        })
        .collect()
}

fn extract_cos_file_specifications(doc: &Document) -> Vec<PropertyBag> {
    let af_ids = catalog_af_ids(doc);
    collect_file_specs(doc)
        .into_iter()
        .map(|entry| {
            let mut bag = PropertyBag::new();
            let af_rel: Value = entry
                .dict
                .get(b"AFRelationship")
                .ok()
                .and_then(name_to_string)
                .map(|s| json!(s))
                .unwrap_or(Value::Null);
            let is_associated = entry.obj_id.map(|id| af_ids.contains(&id)).unwrap_or(false);
            let f_name: Value = entry
                .dict
                .get(b"F")
                .ok()
                .and_then(pdf_string_to_string)
                .map(|s| json!(s))
                .unwrap_or_else(|| json!(entry.name));
            let uf_name: Value = entry
                .dict
                .get(b"UF")
                .ok()
                .and_then(pdf_string_to_string)
                .map(|s| json!(s))
                .unwrap_or(Value::Null);
            bag.insert("AFRelationship".to_string(), af_rel);
            bag.insert("isAssociatedFile".to_string(), json!(is_associated));
            bag.insert("F".to_string(), f_name);
            bag.insert("UF".to_string(), uf_name);
            bag.insert("name".to_string(), json!(entry.name));
            bag
        })
        .collect()
}

// ─── Actions ─────────────────────────────────────────────────────────────────

fn collect_action_dicts(doc: &Document) -> Vec<lopdf::Dictionary> {
    let mut actions: Vec<lopdf::Dictionary> = Vec::new();

    let catalog = match doc.catalog() {
        Ok(c) => c,
        Err(_) => return actions,
    };

    let mut queue: Vec<Object> = Vec::new();

    // catalog /OpenAction
    if let Ok(oa) = catalog.get(b"OpenAction") {
        queue.push(oa.clone());
    }

    // page annotations /A
    {
        let pages = doc.get_pages();
        for (_, page_id) in pages {
            if let Ok(page_obj) = doc.get_object(page_id) {
                if let Ok(page_dict) = page_obj.as_dict() {
                    if let Ok(annots_obj) = page_dict.get(b"Annots") {
                        let annots = match annots_obj {
                            Object::Array(a) => a.clone(),
                            Object::Reference(id) => doc
                                .get_object(*id)
                                .ok()
                                .and_then(|o| o.as_array().ok().cloned())
                                .unwrap_or_default(),
                            _ => vec![],
                        };
                        for annot_ref in &annots {
                            let annot_dict = match annot_ref {
                                Object::Reference(id) => doc
                                    .get_object(*id)
                                    .ok()
                                    .and_then(|o| o.as_dict().ok().cloned()),
                                Object::Dictionary(d) => Some(d.clone()),
                                _ => None,
                            };
                            if let Some(ad) = annot_dict {
                                if let Ok(a_obj) = ad.get(b"A") {
                                    queue.push(a_obj.clone());
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Process queue, following /Next chains
    while let Some(obj) = queue.pop() {
        let dict = match &obj {
            Object::Reference(id) => doc
                .get_object(*id)
                .ok()
                .and_then(|o| o.as_dict().ok().cloned()),
            Object::Dictionary(d) => Some(d.clone()),
            _ => None,
        };
        if let Some(d) = dict {
            // Use raw pointer of first byte to detect duplicates (best effort)
            // Follow /Next
            if let Ok(next_obj) = d.get(b"Next") {
                match next_obj {
                    Object::Array(arr) => {
                        for item in arr.clone() {
                            queue.push(item);
                        }
                    }
                    other => queue.push(other.clone()),
                }
            }
            actions.push(d);
        }
    }

    actions
}

fn extract_pd_actions(doc: &Document) -> Vec<PropertyBag> {
    collect_action_dicts(doc)
        .into_iter()
        .map(|d| {
            let mut bag = PropertyBag::new();
            let s: Value = d
                .get(b"S")
                .ok()
                .and_then(name_to_string)
                .map(|s| json!(s))
                .unwrap_or(Value::Null);
            bag.insert("S".to_string(), s);
            bag
        })
        .collect()
}

fn extract_pd_named_actions(doc: &Document) -> Vec<PropertyBag> {
    collect_action_dicts(doc)
        .into_iter()
        .filter_map(|d| {
            let s = d.get(b"S").ok().and_then(name_to_string)?;
            if s != "Named" {
                return None;
            }
            let mut bag = PropertyBag::new();
            let n: Value = d
                .get(b"N")
                .ok()
                .and_then(name_to_string)
                .map(|s| json!(s))
                .unwrap_or(Value::Null);
            bag.insert("N".to_string(), n);
            Some(bag)
        })
        .collect()
}

// ─── Fonts ───────────────────────────────────────────────────────────────────

fn extract_pd_fonts(doc: &Document) -> Vec<PropertyBag> {
    let mut bags = Vec::new();
    let pages = doc.get_pages();
    for (_, page_id) in pages {
        let page_obj = match doc.get_object(page_id) {
            Ok(o) => o,
            Err(_) => continue,
        };
        let page_dict = match page_obj.as_dict() {
            Ok(d) => d,
            Err(_) => continue,
        };
        let resources_obj = match page_dict.get(b"Resources") {
            Ok(o) => o.clone(),
            Err(_) => continue,
        };
        let resources = match resolve_dict(doc, &resources_obj) {
            Some(d) => d.clone(),
            None => continue,
        };
        let font_obj = match resources.get(b"Font") {
            Ok(o) => o.clone(),
            Err(_) => continue,
        };
        let font_dict = match resolve_dict(doc, &font_obj) {
            Some(d) => d.clone(),
            None => continue,
        };
        for (_, font_ref) in font_dict.iter() {
            let font = match resolve_dict(doc, font_ref) {
                Some(d) => d.clone(),
                None => continue,
            };
            let subtype = font
                .get(b"Subtype")
                .ok()
                .and_then(name_to_string)
                .map(|s| json!(s))
                .unwrap_or(Value::Null);
            let has_font_file = (|| {
                let desc_obj = font.get(b"FontDescriptor").ok()?.clone();
                let desc = resolve_dict(doc, &desc_obj)?;
                let has = desc.get(b"FontFile").is_ok()
                    || desc.get(b"FontFile2").is_ok()
                    || desc.get(b"FontFile3").is_ok();
                Some(has)
            })()
            .unwrap_or(false);
            let mut bag = PropertyBag::new();
            bag.insert("Subtype".to_string(), subtype);
            bag.insert("renderingMode".to_string(), json!(0));
            bag.insert("containsFontFile".to_string(), json!(has_font_file));
            bags.push(bag);
        }
    }
    bags
}

// ─── ICCOutputProfile ────────────────────────────────────────────────────────

fn extract_icc_output_profile(doc: &Document) -> Vec<PropertyBag> {
    let catalog = match doc.catalog() {
        Ok(c) => c,
        Err(_) => return vec![],
    };
    let oi_obj = match catalog.get(b"OutputIntents") {
        Ok(o) => o.clone(),
        Err(_) => return vec![],
    };
    let oi_arr = match &oi_obj {
        Object::Array(a) => a.clone(),
        Object::Reference(id) => match doc
            .get_object(*id)
            .ok()
            .and_then(|o| o.as_array().ok().cloned())
        {
            Some(a) => a,
            None => return vec![],
        },
        _ => return vec![],
    };
    if oi_arr.is_empty() {
        return vec![];
    }
    let intent = match resolve_dict(doc, &oi_arr[0]) {
        Some(d) => d.clone(),
        None => return vec![],
    };
    let dest_obj = match intent.get(b"DestOutputProfile") {
        Ok(o) => o.clone(),
        Err(_) => return vec![],
    };
    let stream = match resolve_stream(doc, &dest_obj) {
        Some(s) => s,
        None => return vec![],
    };
    let bytes = match stream.decompressed_content() {
        Ok(b) => b,
        Err(_) => match stream.content.len() {
            0 => return vec![],
            _ => stream.content.clone(),
        },
    };
    if bytes.len() < 24 {
        let mut bag = PropertyBag::new();
        bag.insert("deviceClass".to_string(), Value::Null);
        bag.insert("colorSpace".to_string(), Value::Null);
        bag.insert("version".to_string(), Value::Null);
        return vec![bag];
    }
    // ICC header: deviceClass at bytes 12..16, colorSpace at 16..20, version major at byte 8
    let ascii_field = |start: usize, len: usize| -> String {
        bytes[start..start + len]
            .iter()
            .map(|&b| if b.is_ascii() { b as char } else { '?' })
            .collect::<String>()
            .trim_end_matches('\0')
            .to_string()
    };
    let device_class = ascii_field(12, 4);
    let color_space = ascii_field(16, 4);
    let version_major = bytes[8];
    let version = format!("{version_major}.0.0");

    let mut bag = PropertyBag::new();
    bag.insert("deviceClass".to_string(), json!(device_class));
    bag.insert("colorSpace".to_string(), json!(color_space));
    bag.insert("version".to_string(), json!(version));
    vec![bag]
}

// ─── Aggregate ───────────────────────────────────────────────────────────────

/// AFRelationship values that mark a filespec as the primary invoice attachment.
const PRIMARY_AF_RELATIONSHIPS: &[&str] = &["Alternative", "Source"];

fn preferred_attachment_name(file_specs: &[FileSpecEntry]) -> Option<String> {
    if file_specs.is_empty() {
        return None;
    }
    let primary = file_specs.iter().find(|e| {
        e.dict
            .get(b"AFRelationship")
            .ok()
            .and_then(name_to_string)
            .map(|s| PRIMARY_AF_RELATIONSHIPS.contains(&s.as_str()))
            .unwrap_or(false)
    });
    Some(primary.unwrap_or(&file_specs[0]).name.clone())
}

pub struct ExtractedFacts {
    pub by_type: HashMap<String, Vec<PropertyBag>>,
    pub xmp: XmpFacts,
    pub attachment_filename: Option<String>,
    pub attachment_filenames: Vec<String>,
    pub contains_af: bool,
    pub contains_embedded_file: bool,
}

pub fn extract_all_facts(doc: &Document) -> ExtractedFacts {
    let xmp = extract_xmp_facts(doc);
    let file_specs = collect_file_specs(doc);
    let attachment_filename = preferred_attachment_name(&file_specs);
    let attachment_filenames: Vec<String> = file_specs.iter().map(|e| e.name.clone()).collect();
    let af_ids = catalog_af_ids(doc);
    let contains_af = !af_ids.is_empty();
    let contains_embedded_file = !file_specs.is_empty();

    let mut by_type: HashMap<String, Vec<PropertyBag>> = HashMap::new();
    by_type.insert("CosDocument".to_string(), extract_cos_document(doc));
    by_type.insert("CosTrailer".to_string(), extract_cos_trailer(doc));
    by_type.insert("PDDocument".to_string(), extract_pd_document(doc));
    by_type.insert("PDMetadata".to_string(), extract_pd_metadata(doc));
    by_type.insert("XMPPackage".to_string(), extract_xmp_package(&xmp));
    by_type.insert("MainXMPPackage".to_string(), extract_main_xmp_package(&xmp));
    by_type.insert(
        "PDFAIdentification".to_string(),
        extract_pdfa_identification(&xmp),
    );
    by_type.insert(
        "ExtensionSchemaObject".to_string(),
        extract_extension_schemas(&xmp),
    );
    by_type.insert("EmbeddedFile".to_string(), extract_embedded_files(doc));
    by_type.insert(
        "CosFileSpecification".to_string(),
        extract_cos_file_specifications(doc),
    );
    by_type.insert("PDAction".to_string(), extract_pd_actions(doc));
    by_type.insert("PDNamedAction".to_string(), extract_pd_named_actions(doc));
    by_type.insert("PDFont".to_string(), extract_pd_fonts(doc));
    by_type.insert(
        "ICCOutputProfile".to_string(),
        extract_icc_output_profile(doc),
    );

    ExtractedFacts {
        by_type,
        xmp,
        attachment_filename,
        attachment_filenames,
        contains_af,
        contains_embedded_file,
    }
}
