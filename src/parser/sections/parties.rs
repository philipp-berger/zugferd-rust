//! CII parties section parser (seller + buyer).

use crate::error::ParseError;
use crate::model::party::{Contact, ElectronicAddress, PostalAddress, TradeParty};
use crate::parser::shared::{
    child_text, children_by_local_name, first_child_by_local_name, get_attr, get_text,
};
use roxmltree::Node;

pub(crate) fn parse_parties(
    agreement: Node<'_, '_>,
) -> Result<(TradeParty, TradeParty), ParseError> {
    let seller_node = first_child_by_local_name(agreement, "SellerTradeParty")
        .ok_or(ParseError::MissingElement("SellerTradeParty"))?;
    let buyer_node = first_child_by_local_name(agreement, "BuyerTradeParty")
        .ok_or(ParseError::MissingElement("BuyerTradeParty"))?;

    Ok((
        parse_trade_party(seller_node)?,
        parse_trade_party(buyer_node)?,
    ))
}

pub(crate) fn parse_trade_party(node: Node<'_, '_>) -> Result<TradeParty, ParseError> {
    let name = child_text(node, "Name").ok_or(ParseError::MissingElement("TradeParty/Name"))?;

    // Postal address
    let address = parse_postal_address(node)?;

    // VAT id: SpecifiedTaxRegistration/ID where @schemeID == "VA"
    let tax_id = |scheme: &str| {
        children_by_local_name(node, "SpecifiedTaxRegistration")
            .into_iter()
            .filter_map(|r| first_child_by_local_name(r, "ID"))
            .find(|id| get_attr(*id, "schemeID").as_deref() == Some(scheme))
            .and_then(get_text)
    };
    let vat_id = tax_id("VA");
    let tax_registration_id = tax_id("FC");

    // Legal registration: SpecifiedLegalOrganization/ID
    let (legal_registration_id, legal_registration_scheme) =
        first_child_by_local_name(node, "SpecifiedLegalOrganization")
            .and_then(|org| first_child_by_local_name(org, "ID"))
            .map(|id_node| (get_text(id_node), get_attr(id_node, "schemeID")))
            .unwrap_or((None, None));

    // Contact: only if at least one of name/phone/email present
    let contact = parse_contact(node);

    // Electronic address: URIUniversalCommunication/URIID
    let electronic_address = first_child_by_local_name(node, "URIUniversalCommunication")
        .and_then(|uc| first_child_by_local_name(uc, "URIID"))
        .and_then(|uriid| {
            get_text(uriid).map(|value| ElectronicAddress {
                value,
                scheme: get_attr(uriid, "schemeID"),
            })
        });

    Ok(TradeParty {
        trading_name: first_child_by_local_name(node, "SpecifiedLegalOrganization")
            .and_then(|org| child_text(org, "TradingBusinessName")),
        description: child_text(node, "Description"),
        tax_registration_id,
        name,
        address,
        vat_id,
        legal_registration_id,
        legal_registration_scheme,
        contact,
        electronic_address,
        bank_details: None, // filled by settlement if needed
    })
}

fn parse_postal_address(party: Node<'_, '_>) -> Result<PostalAddress, ParseError> {
    let addr = first_child_by_local_name(party, "PostalTradeAddress");

    // Missing address fields fall back to empty string per spec note
    let get = |local: &str| -> String {
        addr.and_then(|a| first_child_by_local_name(a, local))
            .and_then(get_text)
            .unwrap_or_default()
    };
    let get_opt = |local: &str| -> Option<String> {
        addr.and_then(|a| first_child_by_local_name(a, local))
            .and_then(get_text)
    };

    Ok(PostalAddress {
        street: get("LineOne"),
        additional_street: get_opt("LineTwo"),
        third_line: get_opt("LineThree"),
        city: get("CityName"),
        zip: get("PostcodeCode"),
        country_code: get("CountryID"),
        country_subdivision: get_opt("CountrySubDivisionName"),
    })
}

fn parse_contact(party: Node<'_, '_>) -> Option<Contact> {
    let contact_node = first_child_by_local_name(party, "DefinedTradeContact")?;

    let name = child_text(contact_node, "PersonName");
    let phone = first_child_by_local_name(contact_node, "TelephoneUniversalCommunication")
        .and_then(|t| child_text(t, "CompleteNumber"));
    let email = first_child_by_local_name(contact_node, "EmailURIUniversalCommunication")
        .and_then(|e| child_text(e, "URIID"));

    if name.is_none() && phone.is_none() && email.is_none() {
        return None;
    }

    Some(Contact { name, phone, email })
}
