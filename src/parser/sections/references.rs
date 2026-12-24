use crate::error::ParseError;
use crate::model::document::{EmbeddedDocument, ObjectReference, SupportingDocument};
use crate::parser::shared::{child_text, first_child_by_local_name, unqualified_attribute};
use roxmltree::Node;

pub(crate) fn object_reference(node: Node<'_, '_>) -> Result<ObjectReference, ParseError> {
    Ok(ObjectReference {
        id: child_text(node, "IssuerAssignedID")
            .ok_or(ParseError::MissingField("ObjectReference/IssuerAssignedID"))?,
        scheme: child_text(node, "ReferenceTypeCode"),
    })
}

pub(crate) fn supporting_document(node: Node<'_, '_>) -> Result<SupportingDocument, ParseError> {
    let attachment = first_child_by_local_name(node, "AttachmentBinaryObject")
        .map(|a| {
            Ok::<_, ParseError>(EmbeddedDocument {
                base64_data: a.text().unwrap_or("").to_owned(),
                mime_code: unqualified_attribute(a, "mimeCode")
                    .ok_or(ParseError::MissingField("AttachmentBinaryObject/@mimeCode"))?
                    .to_owned(),
                filename: unqualified_attribute(a, "filename")
                    .ok_or(ParseError::MissingField("AttachmentBinaryObject/@filename"))?
                    .to_owned(),
            })
        })
        .transpose()?;
    Ok(SupportingDocument {
        id: child_text(node, "IssuerAssignedID").ok_or(ParseError::MissingField(
            "SupportingDocument/IssuerAssignedID",
        ))?,
        description: child_text(node, "Name"),
        uri: child_text(node, "URIID"),
        attachment,
    })
}
