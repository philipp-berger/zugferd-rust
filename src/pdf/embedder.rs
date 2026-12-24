//! PDF/A-3b XML embedding for ZUGFeRD / Factur-X.

use crate::error::EmbedError;
use crate::model::invoice::ZugferdProfile;
use crate::pdf::icc::SRGB_ICC;
use flate2::{write::ZlibEncoder, Compression};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use sha2::{Digest, Sha256};
use std::io::Write as IoWrite;

// ── Public types ──────────────────────────────────────────────────────────────

/// Options for [`embed_xml`].
#[derive(Debug, Clone, Default)]
pub struct EmbedOptions {
    /// Attachment filename (default `"factur-x.xml"`).
    pub filename: Option<String>,
    /// ZUGFeRD profile — drives `fx:ConformanceLevel`.
    pub profile: Option<ZugferdProfile>,
    /// Override `fx:ConformanceLevel` directly (profile wins if both set).
    pub conformance_level: Option<String>,
    /// `pdf:Producer` XMP field (default `"zugferd-rs"`).
    pub producer: Option<String>,
    /// `xmp:CreatorTool` XMP field.
    pub creator: Option<String>,
    /// `fx:DocumentType` XMP field (default `"INVOICE"`).
    pub document_type: Option<String>,
}

fn profile_conformance(p: ZugferdProfile) -> Option<&'static str> {
    match p {
        ZugferdProfile::Minimum => Some("MINIMUM"),
        ZugferdProfile::BasicWl => Some("BASIC WL"),
        ZugferdProfile::Basic => Some("BASIC"),
        ZugferdProfile::En16931 => Some("EN 16931"),
        ZugferdProfile::Extended => Some("EXTENDED"),
        ZugferdProfile::Xrechnung => None, // error case
    }
}

// ── Main API ──────────────────────────────────────────────────────────────────

/// Embed a ZUGFeRD/Factur-X XML string into an existing PDF and apply the
/// PDF/A-3b structural overlay (EmbeddedFiles, MarkInfo, StructTreeRoot,
/// OutputIntent, XMP metadata, trailer /ID).
/// Existing descriptive XMP (including language alternatives and extension
/// schemas) is preserved; document information supplies missing title, author,
/// subject and keywords. Explicit producer/creator options override XMP values.
/// Unreadable XMP, typed/non-document RDF subjects, and unsupported XML context
/// attributes (including `xml:base`) return `XmlEncoding` rather than silently
/// discarding metadata. Inherited `xml:lang` and `xml:space` are preserved.
/// This overlay does not certify PDF/A.
pub fn embed_xml(pdf: &[u8], xml: &str, opts: EmbedOptions) -> Result<Vec<u8>, EmbedError> {
    let filename = opts
        .filename
        .as_deref()
        .unwrap_or("factur-x.xml")
        .to_string();
    let producer = opts.producer.as_deref().unwrap_or("zugferd-rs").to_string();
    let creator = opts.creator.clone().unwrap_or_default();
    let document_type = opts
        .document_type
        .as_deref()
        .unwrap_or("INVOICE")
        .to_string();

    // Resolve fx:ConformanceLevel
    let fx_conformance: String = if let Some(p) = opts.profile {
        match profile_conformance(p) {
            Some(c) => c.to_string(),
            None => return Err(EmbedError::XRechnungProfile),
        }
    } else {
        opts.conformance_level
            .clone()
            .unwrap_or_else(|| "EN 16931".to_string())
    };

    // Step 1 — load PDF
    let mut doc = Document::load_mem(pdf).map_err(|e| EmbedError::PdfLoad(e.to_string()))?;

    let attachments = super::attachments::Attachments::read(&doc, &filename)?;

    // Step 2 — build FileSpec + embedded stream
    let xml_bytes = xml.as_bytes().to_vec();
    let xml_len = xml_bytes.len() as i64;

    // Compress with FlateDecode
    let compressed = deflate(&xml_bytes);

    let ef_stream = Stream::new(
        dictionary! {
            "Type" => Object::Name(b"EmbeddedFile".to_vec()),
            // lopdf escapes the `/` itself when writing (`/text#2Fxml`).
            "Subtype" => Object::Name(b"text/xml".to_vec()),
            "Filter" => Object::Name(b"FlateDecode".to_vec()),
            "Params" => dictionary! {
                "Size" => Object::Integer(xml_len),
            },
            "Length" => Object::Integer(compressed.len() as i64),
        },
        compressed,
    );
    let ef_id = doc.add_object(ef_stream);

    let filespec = dictionary! {
        "Type" => Object::Name(b"Filespec".to_vec()),
        "F" => Object::string_literal(filename.as_bytes()),
        "UF" => Object::string_literal(filename.as_bytes()),
        "EF" => dictionary! {
            "F" => Object::Reference(ef_id),
        },
        "Desc" => Object::string_literal(b"Factur-X"),
        "AFRelationship" => Object::Name(b"Alternative".to_vec()),
    };
    // Step 2b — register in catalog /Names /EmbeddedFiles /Names array
    // Build EmbeddedFiles name tree
    // Step 2c — /AF array in catalog
    let (names_id, af_array) = attachments.register(&mut doc, &filename, filespec);

    // Step 3 — Trailer /ID = pair of SHA-256(filename + xml_len as string) hex
    // Use filename + xml length for determinism (no wall clock).
    let id_input = format!("{}{}", filename, xml_len);
    let hash = Sha256::digest(id_input.as_bytes());
    let hex: String = hash.iter().map(|b| format!("{:02x}", b)).collect();
    let id_bytes = hex.as_bytes().to_vec();

    // Step 7 — sRGB ICC OutputIntent
    let icc_bytes = SRGB_ICC.to_vec();
    let icc_len = icc_bytes.len() as i64;
    let icc_stream = Stream::new(
        dictionary! {
            "N" => Object::Integer(3),
            "Length" => Object::Integer(icc_len),
        },
        icc_bytes,
    );
    let icc_id = doc.add_object(icc_stream);

    let output_intent = dictionary! {
        "Type" => Object::Name(b"OutputIntent".to_vec()),
        "S" => Object::Name(b"GTS_PDFA1".to_vec()),
        "OutputConditionIdentifier" => Object::string_literal(b"sRGB"),
        "DestOutputProfile" => Object::Reference(icc_id),
    };
    let output_intent_id = doc.add_object(output_intent);

    // Step 8 — XMP metadata stream
    let xmp = build_xmp(
        &filename,
        &fx_conformance,
        &document_type,
        &producer,
        &creator,
    );
    let xmp = super::metadata::merge(&doc, xmp, &opts)?;
    // Keep explicit overrides consistent with existing document information.
    if let Ok(info_id) = doc.trailer.get(b"Info").and_then(Object::as_reference) {
        if let Ok(info) = doc.get_object_mut(info_id).and_then(Object::as_dict_mut) {
            for (key, value) in [("Producer", &opts.producer), ("Creator", &opts.creator)] {
                if let Some(value) = value {
                    info.set(key, lopdf::text_string(value));
                }
            }
        }
    }
    let xmp_bytes = xmp.into_bytes();
    let xmp_len = xmp_bytes.len() as i64;
    let xmp_stream = Stream::new(
        dictionary! {
            "Type" => Object::Name(b"Metadata".to_vec()),
            "Subtype" => Object::Name(b"XML".to_vec()),
            "Length" => Object::Integer(xmp_len),
        },
        xmp_bytes,
    );
    let xmp_id = doc.add_object(xmp_stream);

    // Step 5 — StructTreeRoot
    let struct_tree = dictionary! {
        "Type" => Object::Name(b"StructTreeRoot".to_vec()),
    };
    let struct_tree_id = doc.add_object(struct_tree);

    // Now mutate the catalog — get its object ID from trailer /Root
    let catalog_id = doc
        .trailer
        .get(b"Root")
        .map_err(|e| EmbedError::PdfLoad(e.to_string()))?
        .as_reference()
        .map_err(|e| EmbedError::PdfLoad(e.to_string()))?;

    // Apply all catalog mutations via get_object_mut
    {
        let catalog = doc
            .get_object_mut(catalog_id)
            .map_err(|e| EmbedError::PdfLoad(e.to_string()))?
            .as_dict_mut()
            .map_err(|e| EmbedError::PdfLoad(e.to_string()))?;

        // Names
        catalog.set("Names", Object::Reference(names_id));

        // AF array
        catalog.set("AF", Object::Array(af_array));

        // Step 4 — MarkInfo
        catalog.set(
            "MarkInfo",
            Object::Dictionary(dictionary! {
                "Marked" => Object::Boolean(true),
            }),
        );

        // Step 5 — StructTreeRoot
        catalog.set("StructTreeRoot", Object::Reference(struct_tree_id));

        // Step 7 — OutputIntents
        catalog.set(
            "OutputIntents",
            Object::Array(vec![Object::Reference(output_intent_id)]),
        );

        // Step 8 — Metadata
        catalog.set("Metadata", Object::Reference(xmp_id));
    }

    // Step 3 — set trailer /ID
    doc.trailer.set(
        "ID",
        Object::Array(vec![
            Object::string_literal(id_bytes.clone()),
            Object::string_literal(id_bytes),
        ]),
    );

    // Step 6 — fix link annotation print flags (bit 3 = 4)
    fix_link_annot_flags(&mut doc);

    // PDF/A-3 6.1.2: the header line must be followed by a comment of at least
    // four bytes > 127. lopdf keeps the source PDF's second line here; replace
    // it when it does not qualify (lopdf refuses to save a non-binary mark).
    if doc.binary_mark.len() < 4 || doc.binary_mark.iter().any(|&b| b <= 127) {
        doc.binary_mark = vec![0xE2, 0xE3, 0xCF, 0xD3];
    }

    // Save without object streams (PDF/A forbids /ObjStm)
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| EmbedError::Io(e.to_string()))?;

    Ok(out)
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    enc.write_all(data).unwrap();
    enc.finish().unwrap()
}

fn fix_link_annot_flags(doc: &mut Document) {
    // Collect page ids first to avoid borrow issues
    let page_ids: Vec<ObjectId> = doc.page_iter().collect();
    for page_id in page_ids {
        let annot_refs: Vec<ObjectId> = {
            let page_obj = match doc.get_object(page_id) {
                Ok(o) => o,
                Err(_) => continue,
            };
            let page_dict = match page_obj.as_dict() {
                Ok(d) => d,
                Err(_) => continue,
            };
            let annots = match page_dict.get(b"Annots") {
                Ok(a) => a,
                Err(_) => continue,
            };
            match annots {
                Object::Array(arr) => arr
                    .iter()
                    .filter_map(|o| {
                        if let Object::Reference(id) = o {
                            Some(*id)
                        } else {
                            None
                        }
                    })
                    .collect(),
                _ => continue,
            }
        };

        for annot_id in annot_refs {
            let is_link = {
                match doc.get_object(annot_id) {
                    Ok(o) => o
                        .as_dict()
                        .ok()
                        .and_then(|d| d.get(b"Subtype").ok())
                        .and_then(|s| s.as_name().ok())
                        .map(|n| n == b"Link")
                        .unwrap_or(false),
                    Err(_) => false,
                }
            };
            if is_link {
                if let Ok(obj) = doc.get_object_mut(annot_id) {
                    if let Ok(dict) = obj.as_dict_mut() {
                        let f = dict
                            .get(b"F")
                            .ok()
                            .and_then(|v| v.as_i64().ok())
                            .unwrap_or(0);
                        dict.set("F", Object::Integer(f | 4));
                    }
                }
            }
        }
    }
}

// ── XMP builder ───────────────────────────────────────────────────────────────

fn build_xmp(
    filename: &str,
    fx_conformance: &str,
    document_type: &str,
    producer: &str,
    creator: &str,
) -> String {
    // Fixed date string for determinism — not wall clock.
    let date_str = "2000-01-01T00:00:00+00:00";

    format!(
        r#"<?xpacket begin="﻿" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/"><pdfaid:part>3</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance></rdf:Description><rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:format>application/pdf</dc:format></rdf:Description><rdf:Description rdf:about="" xmlns:pdf="http://ns.adobe.com/pdf/1.3/"><pdf:Producer>{producer}</pdf:Producer></rdf:Description><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/"><xmp:CreatorTool>{creator}</xmp:CreatorTool><xmp:CreateDate>{date}</xmp:CreateDate><xmp:ModifyDate>{date}</xmp:ModifyDate><xmp:MetadataDate>{date}</xmp:MetadataDate></rdf:Description><rdf:Description rdf:about="" xmlns:pdfaExtension="http://www.aiim.org/pdfa/ns/extension/" xmlns:pdfaSchema="http://www.aiim.org/pdfa/ns/schema#" xmlns:pdfaProperty="http://www.aiim.org/pdfa/ns/property#"><pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType="Resource"><pdfaSchema:schema>Factur-X PDFA Extension Schema</pdfaSchema:schema><pdfaSchema:namespaceURI>urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#</pdfaSchema:namespaceURI><pdfaSchema:prefix>fx</pdfaSchema:prefix><pdfaSchema:property><rdf:Seq><rdf:li rdf:parseType="Resource"><pdfaProperty:name>DocumentFileName</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The name of the embedded XML invoice file</pdfaProperty:description></rdf:li><rdf:li rdf:parseType="Resource"><pdfaProperty:name>DocumentType</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The type of the hybrid document in capital letters</pdfaProperty:description></rdf:li><rdf:li rdf:parseType="Resource"><pdfaProperty:name>Version</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The actual version of the ZUGFeRD data</pdfaProperty:description></rdf:li><rdf:li rdf:parseType="Resource"><pdfaProperty:name>ConformanceLevel</pdfaProperty:name><pdfaProperty:valueType>Text</pdfaProperty:valueType><pdfaProperty:category>external</pdfaProperty:category><pdfaProperty:description>The conformance level of the ZUGFeRD data</pdfaProperty:description></rdf:li></rdf:Seq></pdfaSchema:property></rdf:li></rdf:Bag></pdfaExtension:schemas></rdf:Description><rdf:Description rdf:about="" xmlns:fx="urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#"><fx:DocumentType>{doc_type}</fx:DocumentType><fx:DocumentFileName>{doc_filename}</fx:DocumentFileName><fx:Version>1.0</fx:Version><fx:ConformanceLevel>{conformance}</fx:ConformanceLevel></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#,
        producer = super::metadata::escape(producer),
        creator = super::metadata::escape(creator),
        date = date_str,
        doc_type = super::metadata::escape(document_type),
        doc_filename = super::metadata::escape(filename),
        conformance = super::metadata::escape(fx_conformance),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source_pdf() -> Document {
        let mut doc = Document::with_version("1.7");
        let pages = doc.add_object(dictionary! {
            "Type" => "Pages", "Kids" => Vec::<Object>::new(), "Count" => 0,
        });
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        doc.trailer.set("Root", catalog);
        doc
    }

    fn embed_document(mut doc: Document, opts: EmbedOptions) -> Vec<u8> {
        let mut input = Vec::new();
        doc.save_to(&mut input).unwrap();
        embed_xml(&input, "<Invoice/>", opts).unwrap()
    }

    #[test]
    fn dependency_upgrade_preserves_pdf_encoding_and_id() {
        let bytes = embed_document(source_pdf(), EmbedOptions::default());
        let doc = Document::load_mem(&bytes).unwrap();
        let id = doc.trailer.get(b"ID").unwrap().as_array().unwrap();
        assert_eq!(
            id[0].as_str().unwrap(),
            b"56ca5fd18e8f466c6fc3ec7b1e581dc5076054d3bd9839e59337ec1cdff4693b"
        );
        assert_eq!(id[0].as_str().unwrap(), id[1].as_str().unwrap());
        let catalog = doc.catalog().unwrap();
        let intent = catalog.get(b"OutputIntents").unwrap().as_array().unwrap()[0]
            .as_reference()
            .unwrap();
        let profile = doc
            .get_object(intent)
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"DestOutputProfile")
            .unwrap()
            .as_reference()
            .unwrap();
        let icc = doc.get_object(profile).unwrap().as_stream().unwrap();
        assert_eq!(icc.dict.get(b"N").unwrap().as_i64().unwrap(), 3);
        assert_eq!(icc.content, SRGB_ICC);
        let metadata = catalog.get(b"Metadata").unwrap().as_reference().unwrap();
        assert!(doc
            .get_object(metadata)
            .unwrap()
            .as_stream()
            .unwrap()
            .dict
            .get(b"Filter")
            .is_err());
        let xmp = crate::pdfa::xmp_parser::read_xmp_text(&doc).unwrap();
        assert!(roxmltree::Document::parse(&xmp).is_ok());
        assert!(bytes
            .windows(b"/text#2Fxml".len())
            .any(|w| w == b"/text#2Fxml"));
        assert_eq!(
            crate::pdf::extract::extract_xml(&bytes).unwrap(),
            "<Invoice/>"
        );
        let second_line = bytes.split(|b| *b == b'\n').nth(1).unwrap();
        assert_eq!(second_line[0], b'%');
        assert!(second_line[1..5].iter().all(|b| *b > 127));
    }
    #[test]
    fn metadata_survives_embedding_and_escapes_xml() {
        let mut source = source_pdf();
        let info = source.add_object(dictionary! {
            "Title" => lopdf::text_string("Rechnung <Müller> & Söhne"),
            "Author" => lopdf::text_string("A & B"),
            "Subject" => lopdf::text_string("Subject <2026>"),
            "Keywords" => lopdf::text_string("one & two"),
            "CreationDate" => Object::string_literal("D:20261001120000+02'00'"),
            "Producer" => lopdf::text_string("Old producer"),
        });
        source.trailer.set("Info", info);
        let result = embed_document(
            source,
            EmbedOptions {
                producer: Some("Maker <&>".into()),
                creator: Some("Creator & Co".into()),
                filename: Some("invoice&2026.xml".into()),
                ..Default::default()
            },
        );
        let doc = Document::load_mem(&result).unwrap();
        let raw = crate::pdfa::xmp_parser::read_xmp_text(&doc).unwrap();
        let xmp = roxmltree::Document::parse(&raw).unwrap();
        let values: Vec<_> = xmp
            .descendants()
            .filter_map(|n| n.text().filter(|_| n.is_text()))
            .collect();
        for expected in [
            "Rechnung <Müller> & Söhne",
            "A & B",
            "Subject <2026>",
            "one & two",
            "Maker <&>",
            "Creator & Co",
            "invoice&2026.xml",
        ] {
            assert!(values.contains(&expected), "missing {expected}: {raw}");
        }
        let info = doc
            .get_object(doc.trailer.get(b"Info").unwrap().as_reference().unwrap())
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(
            lopdf::decode_text_string(info.get(b"Producer").unwrap()).unwrap(),
            "Maker <&>"
        );
        assert!(raw.contains("2026-10-01T12:00:00+02:00"));
        assert_eq!(
            lopdf::decode_text_string(info.get(b"Title").unwrap()).unwrap(),
            "Rechnung <Müller> & Söhne"
        );
    }

    #[test]
    fn xmp_preserves_language_containers_attributes_and_custom_schema() {
        let mut source = source_pdf();
        let raw = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" xmlns:r="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:m="http://ns.adobe.com/xap/1.0/" xmlns:c="urn:custom" xmlns:e="http://www.aiim.org/pdfa/ns/extension/" xmlns:s="http://www.aiim.org/pdfa/ns/schema#"><r:RDF><r:Description r:about="" m:CreateDate="2026-10-01T12:00:00Z"><dc:title><r:Alt><r:li xml:lang="de">Titel &amp; mehr</r:li><r:li xml:lang="x-default">Title</r:li></r:Alt></dc:title><c:field>kept</c:field><e:schemas><r:Bag><r:li r:parseType="Resource"><s:namespaceURI>urn:custom</s:namespaceURI></r:li></r:Bag></e:schemas></r:Description></r:RDF></x:xmpmeta>"#;
        let metadata = source.add_object(Stream::new(
            dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
            raw.as_bytes().to_vec(),
        ));
        let catalog = source.trailer.get(b"Root").unwrap().as_reference().unwrap();
        source
            .get_object_mut(catalog)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("Metadata", metadata);
        let result = embed_document(source, EmbedOptions::default());
        let doc = Document::load_mem(&result).unwrap();
        let raw = crate::pdfa::xmp_parser::read_xmp_text(&doc).unwrap();
        let parsed = roxmltree::Document::parse(&raw).unwrap();
        assert!(parsed
            .descendants()
            .any(|n| n.text() == Some("Titel & mehr")
                && n.attribute(("http://www.w3.org/XML/1998/namespace", "lang")) == Some("de")));
        assert!(parsed
            .descendants()
            .any(|n| n.has_tag_name(("urn:custom", "field")) && n.text() == Some("kept")));
        let dates: Vec<_> = parsed
            .descendants()
            .filter(|n| n.has_tag_name(("http://ns.adobe.com/xap/1.0/", "CreateDate")))
            .collect();
        assert_eq!(dates.len(), 1);
        assert_eq!(dates[0].text(), Some("2026-10-01T12:00:00Z"));
        assert!(parsed.descendants().any(|n| n
            .has_tag_name(("http://www.aiim.org/pdfa/ns/schema#", "namespaceURI"))
            && n.text() == Some("urn:custom")));
        // Re-embedding must not duplicate the generated Factur-X schema.
        let again = embed_xml(&result, "<Invoice/>", EmbedOptions::default()).unwrap();
        let doc = Document::load_mem(&again).unwrap();
        let raw = crate::pdfa::xmp_parser::read_xmp_text(&doc).unwrap();
        let parsed = roxmltree::Document::parse(&raw).unwrap();
        assert_eq!(
            parsed
                .descendants()
                .filter(
                    |n| n.has_tag_name(("http://www.aiim.org/pdfa/ns/schema#", "namespaceURI"))
                        && n.text() == Some("urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#")
                )
                .count(),
            1
        );
    }
    #[test]
    fn malformed_existing_xmp_is_not_silently_discarded() {
        let mut source = source_pdf();
        let metadata = source.add_object(Stream::new(
            dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
            b"<broken>".to_vec(),
        ));
        let catalog = source.trailer.get(b"Root").unwrap().as_reference().unwrap();
        source
            .get_object_mut(catalog)
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("Metadata", metadata);
        let mut input = Vec::new();
        source.save_to(&mut input).unwrap();
        assert!(matches!(
            embed_xml(&input, "<Invoice/>", EmbedOptions::default()),
            Err(EmbedError::XmlEncoding(_))
        ));
    }
}
