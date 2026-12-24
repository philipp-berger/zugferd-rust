//! Preserve attachment registrations when replacing the invoice FileSpec.

use super::metadata::{FX, RDF};
use crate::error::EmbedError;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use std::collections::HashSet;

fn invalid(message: impl std::fmt::Display) -> EmbedError {
    EmbedError::PdfLoad(format!("invalid attachment registration: {message}"))
}

fn name_matches(value: &Object, expected: &str) -> Result<bool, EmbedError> {
    // Earlier embedder versions wrote UTF-8 literal names; also accept standard
    // PDFDocEncoding/UTF-16 strings without rewriting unrelated attachment names.
    Ok(value.as_str().map_err(invalid)? == expected.as_bytes()
        || lopdf::decode_text_string(value).map_err(invalid)? == expected)
}

fn document_invoice_name(xmp: &roxmltree::Document<'_>) -> Result<Option<String>, EmbedError> {
    let graphs: Vec<_> = xmp
        .descendants()
        .filter(|n| n.has_tag_name((RDF, "RDF")))
        .collect();
    if graphs.len() != 1 {
        return Err(invalid("expected one document RDF graph"));
    }
    let mut declarations = Vec::new();
    for subject in graphs[0].children().filter(|n| {
        n.has_tag_name((RDF, "Description"))
            && n.attribute((RDF, "about")) == Some("")
            && n.attribute((RDF, "nodeID")).is_none()
            && n.attribute((RDF, "ID")).is_none()
    }) {
        if let Some(name) = subject.attribute((FX, "DocumentFileName")) {
            declarations.push(name.to_owned());
        }
        for property in subject
            .children()
            .filter(|n| n.has_tag_name((FX, "DocumentFileName")))
        {
            if property.children().any(|n| n.is_element())
                || property.attributes().any(|a| a.namespace() == Some(RDF))
            {
                return Err(invalid(
                    "invoice filename must be a literal document property",
                ));
            }
            declarations.push(
                property
                    .children()
                    .filter(|n| n.is_text())
                    .filter_map(|n| n.text())
                    .collect::<String>(),
            );
        }
    }
    // Multiple declarations, even repeated values, are ambiguous authority for
    // destructive replacement. Nested resource properties never supply it.
    if declarations.len() > 1 {
        return Err(invalid("competing document invoice filename declarations"));
    }
    declarations
        .pop()
        .map(|name| {
            let name = name.trim().to_owned();
            if name.is_empty() {
                Err(invalid("empty document invoice filename"))
            } else {
                Ok(name)
            }
        })
        .transpose()
}

pub(super) struct Attachments {
    names: Dictionary,
    entries: Vec<(Object, ObjectId)>,
    associated: Vec<Object>,
    invoice: Option<ObjectId>,
}

impl Attachments {
    pub(super) fn read(doc: &Document, filename: &str) -> Result<Self, EmbedError> {
        let catalog = doc.catalog().map_err(invalid)?;
        let names = match catalog.get(b"Names") {
            Ok(value) => doc
                .dereference(value)
                .map_err(invalid)?
                .1
                .as_dict()
                .map_err(invalid)?
                .clone(),
            Err(_) => Dictionary::new(),
        };
        let mut entries = Vec::new();
        if let Ok(tree) = names.get(b"EmbeddedFiles") {
            let mut pending = vec![tree];
            let mut visited = HashSet::new();
            while let Some(value) = pending.pop() {
                let (id, node) = doc.dereference(value).map_err(invalid)?;
                if id.is_some_and(|id| !visited.insert(id)) {
                    return Err(invalid("cyclic or repeated name tree node"));
                }
                let node = node.as_dict().map_err(invalid)?;
                match (node.get(b"Names").ok(), node.get(b"Kids").ok()) {
                    (Some(values), None) => {
                        let values = doc
                            .dereference(values)
                            .map_err(invalid)?
                            .1
                            .as_array()
                            .map_err(invalid)?;
                        if values.len() % 2 != 0 {
                            return Err(invalid("odd name tree array length"));
                        }
                        for pair in values.as_chunks::<2>().0 {
                            pair[0].as_str().map_err(invalid)?;
                            pair[1].as_reference().map_err(invalid)?;
                            let (id, spec) = doc.dereference(&pair[1]).map_err(invalid)?;
                            let id = id.ok_or_else(|| invalid("FileSpec must be indirect"))?;
                            spec.as_dict().map_err(invalid)?;
                            entries.push((pair[0].clone(), id));
                        }
                    }
                    (None, Some(kids)) => pending.extend(
                        doc.dereference(kids)
                            .map_err(invalid)?
                            .1
                            .as_array()
                            .map_err(invalid)?,
                    ),
                    (None, None) => (),
                    _ => return Err(invalid("name tree has both Names and Kids")),
                }
            }
        }
        let associated = match catalog.get(b"AF") {
            Ok(value) => doc
                .dereference(value)
                .map_err(invalid)?
                .1
                .as_array()
                .map_err(invalid)?
                .clone(),
            Err(_) => Vec::new(),
        };
        // The XMP declaration identifies the invoice. A matching filename alone
        // is not permission to replace an unrelated user attachment.
        let raw_xmp = crate::pdfa::xmp_parser::read_xmp_text(doc);
        let parsed_xmp = raw_xmp
            .as_deref()
            .map(roxmltree::Document::parse)
            .transpose()
            .map_err(|e| EmbedError::XmlEncoding(e.to_string()))?;
        // Read only the invoice declaration, without the validator's recursive
        // traversal of arbitrary XMP subtrees.
        let previous = parsed_xmp
            .as_ref()
            .map(document_invoice_name)
            .transpose()?
            .flatten();
        let mut candidates = HashSet::new();
        if let Some(previous) = previous.as_deref() {
            for (name, id) in &entries {
                if name_matches(name, previous)? {
                    candidates.insert(*id);
                }
            }
            for value in &associated {
                let (id, value) = doc.dereference(value).map_err(invalid)?;
                let spec = value.as_dict().map_err(invalid)?;
                let name = spec.get(b"UF").or_else(|_| spec.get(b"F"));
                if let Ok(name) = name {
                    if name_matches(name, previous)? {
                        candidates.insert(
                            id.ok_or_else(|| invalid("invoice FileSpec must be indirect"))?,
                        );
                    }
                }
            }
        }
        if candidates.len() > 1 {
            return Err(invalid("multiple FileSpecs match the declared invoice"));
        }
        let invoice = candidates.into_iter().next();
        for (name, id) in &entries {
            if name_matches(name, filename)? && Some(*id) != invoice {
                return Err(invalid("requested filename belongs to another attachment"));
            }
        }
        for value in &associated {
            let (id, spec) = doc.dereference(value).map_err(invalid)?;
            let spec = spec.as_dict().map_err(invalid)?;
            if let Ok(name) = spec.get(b"UF").or_else(|_| spec.get(b"F")) {
                if name_matches(name, filename)? && id != invoice {
                    return Err(invalid(
                        "requested filename belongs to another associated file",
                    ));
                }
            }
        }
        Ok(Self {
            names,
            entries,
            associated,
            invoice,
        })
    }

    pub(super) fn register(
        mut self,
        doc: &mut Document,
        filename: &str,
        spec: Dictionary,
    ) -> (ObjectId, Vec<Object>) {
        let id = if let Some(id) = self.invoice {
            // Reuse the original indirect object: references in annotations,
            // AF arrays and old name-tree nodes must not become orphan FileSpecs.
            let original = doc.objects.get_mut(&id).unwrap().as_dict_mut().unwrap();
            for (key, value) in spec.iter() {
                original.set(key.clone(), value.clone());
            }
            id
        } else {
            doc.add_object(spec)
        };
        self.entries.retain(|(_, existing)| *existing != id);
        self.entries
            .push((Object::string_literal(filename.as_bytes()), id));
        self.entries
            .sort_by(|a, b| a.0.as_str().unwrap().cmp(b.0.as_str().unwrap()));
        let values: Vec<Object> = self
            .entries
            .into_iter()
            .flat_map(|(name, id)| [name, Object::Reference(id)])
            .collect();
        let tree = doc.add_object(dictionary! { "Names" => values });
        self.names.set("EmbeddedFiles", tree);
        let names = doc.add_object(self.names);
        if !self
            .associated
            .iter()
            .any(|value| value.as_reference().ok() == Some(id))
        {
            self.associated.push(Object::Reference(id));
        }
        (names, self.associated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pdf::{embed_xml, EmbedOptions};
    use lopdf::Stream;

    fn source() -> Document {
        let mut doc = Document::with_version("1.7");
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => dictionary! {},
        });
        doc.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
            }
            .into(),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        doc
    }

    fn save(mut doc: Document) -> Vec<u8> {
        let mut bytes = Vec::new();
        doc.save_to(&mut bytes).unwrap();
        bytes
    }

    fn add_supporting_file(doc: &mut Document) -> ObjectId {
        let stream = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "EmbeddedFile", "Subtype" => Object::Name(b"text/plain".to_vec()),
                "Params" => dictionary! { "Size" => 7 },
            },
            b"receipt".to_vec(),
        ));
        let spec = doc.add_object(dictionary! {
            "Type" => "Filespec", "F" => Object::string_literal("support.txt"),
            "UF" => Object::string_literal("support.txt"), "AFRelationship" => "Data",
            "Desc" => Object::string_literal("User attachment"),
            "EF" => dictionary! { "F" => stream },
        });
        let leaf = doc.add_object(dictionary! {
            "Names" => vec![Object::string_literal("support.txt"), spec.into()],
            "Limits" => vec![Object::string_literal("support.txt"), Object::string_literal("support.txt")],
        });
        let tree = doc.add_object(dictionary! { "Kids" => vec![leaf.into()] });
        let names = doc.add_object(dictionary! {
            "EmbeddedFiles" => tree, "Dests" => dictionary! { "Names" => Vec::<Object>::new() },
        });
        let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        let catalog = doc.get_object_mut(root).unwrap().as_dict_mut().unwrap();
        catalog.set("Names", names);
        catalog.set("AF", vec![Object::Reference(spec)]);
        let info =
            doc.add_object(dictionary! { "Title" => lopdf::text_string("Keep <title> & author") });
        doc.trailer.set("Info", info);
        spec
    }

    #[test]
    fn repeated_embedding_reuses_invoice_filespec() {
        let mut bytes = save(source());
        let mut invoice_id = None;
        for index in 0..4 {
            let xml = format!("<Invoice>{index}</Invoice>");
            bytes = embed_xml(&bytes, &xml, EmbedOptions::default()).unwrap();
            let doc = Document::load_mem(&bytes).unwrap();
            let specs: Vec<_> = doc
                .objects
                .iter()
                .filter(|(_, obj)| {
                    obj.as_dict()
                        .ok()
                        .and_then(|d| d.get(b"Type").ok())
                        .and_then(|o| o.as_name().ok())
                        == Some(b"Filespec")
                })
                .collect();
            assert_eq!(
                specs.len(),
                1,
                "superseded invoice FileSpecs must not remain"
            );
            if let Some(id) = invoice_id {
                assert_eq!(*specs[0].0, id);
            }
            invoice_id = Some(*specs[0].0);
            assert_eq!(crate::pdf::extract_xml(&bytes).unwrap(), xml);
        }
    }

    #[test]
    fn reembedding_preserves_unrelated_nested_attachments_names_and_metadata() {
        let mut doc = source();
        let support = add_supporting_file(&mut doc);
        let original_spec = doc.get_object(support).unwrap().clone();
        let mut bytes = save(doc);
        for filename in ["factur-x.xml", "renamed.xml", "final.xml"] {
            bytes = embed_xml(
                &bytes,
                "<Invoice/>",
                EmbedOptions {
                    filename: Some(filename.into()),
                    ..Default::default()
                },
            )
            .unwrap();
            let doc = Document::load_mem(&bytes).unwrap();
            assert_eq!(
                doc.get_object(support)
                    .unwrap()
                    .as_dict()
                    .unwrap()
                    .get(b"Desc")
                    .unwrap()
                    .as_str()
                    .unwrap(),
                b"User attachment"
            );
            assert_eq!(
                format!("{:?}", doc.get_object(support).unwrap()),
                format!("{original_spec:?}")
            );
            let attachments = Attachments::read(&doc, filename).unwrap();
            assert_eq!(attachments.entries.len(), 2);
            assert!(attachments
                .entries
                .iter()
                .any(|(name, id)| name.as_str().unwrap() == b"support.txt" && *id == support));
            assert_eq!(attachments.associated.len(), 2);
            assert_eq!(
                doc.objects
                    .values()
                    .filter(|o| o
                        .as_dict()
                        .ok()
                        .and_then(|d| d.get(b"Type").ok())
                        .and_then(|o| o.as_name().ok())
                        == Some(b"Filespec"))
                    .count(),
                2
            );
            assert!(attachments.names.has(b"Dests"));
            let spec = doc.get_object(support).unwrap().as_dict().unwrap();
            let stream = spec
                .get(b"EF")
                .unwrap()
                .as_dict()
                .unwrap()
                .get(b"F")
                .unwrap()
                .as_reference()
                .unwrap();
            assert_eq!(
                doc.get_object(stream).unwrap().as_stream().unwrap().content,
                b"receipt"
            );
            let raw = crate::pdfa::xmp_parser::read_xmp_text(&doc).unwrap();
            assert!(raw.contains("Keep &lt;title&gt; &amp; author"));
            assert_eq!(crate::pdf::extract_xml(&bytes).unwrap(), "<Invoice/>");
        }
    }

    #[test]
    fn unrelated_filename_collision_is_rejected() {
        let mut doc = source();
        add_supporting_file(&mut doc);
        assert!(embed_xml(
            &save(doc),
            "<Invoice/>",
            EmbedOptions {
                filename: Some("support.txt".into()),
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn cyclic_attachment_tree_is_rejected() {
        let mut doc = source();
        let tree = doc.new_object_id();
        doc.objects.insert(
            tree,
            dictionary! { "Kids" => vec![Object::Reference(tree)] }.into(),
        );
        let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        doc.get_object_mut(root)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("Names", dictionary! { "EmbeddedFiles" => tree });
        assert!(embed_xml(&save(doc), "<Invoice/>", EmbedOptions::default()).is_err());
    }
    #[test]
    fn legacy_utf8_invoice_name_is_replaced_without_orphaning() {
        let filename = "factur-é.xml";
        let bytes = embed_xml(
            &save(source()),
            "<Invoice/>",
            EmbedOptions {
                filename: Some(filename.into()),
                ..Default::default()
            },
        )
        .unwrap();
        let mut doc = Document::load_mem(&bytes).unwrap();
        let catalog = doc.catalog().unwrap();
        let names = doc
            .dereference(catalog.get(b"Names").unwrap())
            .unwrap()
            .1
            .as_dict()
            .unwrap();
        let tree = names.get(b"EmbeddedFiles").unwrap().as_reference().unwrap();
        let values = doc
            .get_object_mut(tree)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .get_mut(b"Names")
            .unwrap()
            .as_array_mut()
            .unwrap();
        values[0] = Object::string_literal(filename.as_bytes());
        let bytes = embed_xml(&save(doc), "<Replacement/>", EmbedOptions::default()).unwrap();
        let doc = Document::load_mem(&bytes).unwrap();
        let attachments = Attachments::read(&doc, "factur-x.xml").unwrap();
        assert_eq!(attachments.entries.len(), 1);
        assert_eq!(attachments.associated.len(), 1);
        assert_eq!(crate::pdf::extract_xml(&bytes).unwrap(), "<Replacement/>");
    }
    fn set_xmp(doc: &mut Document, body: &str) {
        let raw = format!(
            r#"<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:fx="urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#" xmlns:c="urn:custom">{body}</rdf:RDF>"#
        );
        let metadata = doc.add_object(Stream::new(
            dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
            raw.into_bytes(),
        ));
        let root = doc.trailer.get(b"Root").unwrap().as_reference().unwrap();
        doc.get_object_mut(root)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("Metadata", metadata);
    }

    #[test]
    fn nested_filename_is_not_invoice_authority() {
        for nested in [
            r#"<c:related rdf:parseType="Resource"><fx:DocumentFileName>support.txt</fx:DocumentFileName></c:related>"#,
            r#"<c:related rdf:parseType="Resource" fx:DocumentFileName="support.txt"/>"#,
        ] {
            let mut doc = source();
            let support = add_supporting_file(&mut doc);
            let original = format!("{:?}", doc.get_object(support).unwrap());
            set_xmp(
                &mut doc,
                &format!(r#"<rdf:Description rdf:about="">{nested}</rdf:Description>"#),
            );
            let mut bytes = save(doc);
            for _ in 0..2 {
                bytes = embed_xml(&bytes, "<Invoice/>", EmbedOptions::default()).unwrap();
                let doc = Document::load_mem(&bytes).unwrap();
                assert_eq!(format!("{:?}", doc.get_object(support).unwrap()), original);
                let attachments = Attachments::read(&doc, "factur-x.xml").unwrap();
                assert_eq!(attachments.entries.len(), 2);
                assert_eq!(attachments.associated.len(), 2);
                assert!(attachments
                    .entries
                    .iter()
                    .any(|(name, id)| name.as_str().unwrap() == b"support.txt" && *id == support));
            }
        }
    }

    #[test]
    fn competing_document_filename_authorities_are_rejected() {
        for body in [
            r#"<rdf:Description rdf:about="" fx:DocumentFileName="support.txt"><fx:DocumentFileName>other.xml</fx:DocumentFileName></rdf:Description>"#,
            r#"<rdf:Description rdf:about=""><fx:DocumentFileName>support.txt</fx:DocumentFileName></rdf:Description><rdf:Description rdf:about="" fx:DocumentFileName="other.xml"/>"#,
        ] {
            let mut doc = source();
            add_supporting_file(&mut doc);
            set_xmp(&mut doc, body);
            assert!(embed_xml(&save(doc), "<Invoice/>", EmbedOptions::default()).is_err());
        }
    }
    #[test]
    fn document_filename_attribute_can_identify_existing_invoice() {
        let first = embed_xml(&save(source()), "<First/>", EmbedOptions::default()).unwrap();
        let mut doc = Document::load_mem(&first).unwrap();
        let invoice = Attachments::read(&doc, "factur-x.xml").unwrap().invoice;
        set_xmp(
            &mut doc,
            r#"<rdf:Description rdf:about="" fx:DocumentFileName="factur-x.xml"/>"#,
        );
        let output = embed_xml(&save(doc), "<Second/>", EmbedOptions::default()).unwrap();
        let doc = Document::load_mem(&output).unwrap();
        let attachments = Attachments::read(&doc, "factur-x.xml").unwrap();
        assert_eq!(attachments.invoice, invoice);
        assert_eq!(attachments.entries.len(), 1);
        assert_eq!(crate::pdf::extract_xml(&output).unwrap(), "<Second/>");
    }
}
