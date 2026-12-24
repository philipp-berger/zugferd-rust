//! Profile ⇄ GuidelineID URN mapping (shared by serializer + parser).

use crate::error::ParseError;
use crate::model::invoice::ZugferdProfile;

/// XRechnung UBL CustomizationID.
pub const UBL_CUSTOMIZATION_ID: &str =
    "urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0";
/// Peppol billing business-process ID (UBL ProfileID + CII BusinessProcess).
pub const UBL_PROFILE_ID: &str = "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0";

/// CII GuidelineSpecifiedDocumentContextParameter ID for a profile.
pub fn profile_urn(profile: ZugferdProfile) -> &'static str {
    match profile {
        ZugferdProfile::Minimum => "urn:factur-x.eu:1p0:minimum",
        ZugferdProfile::BasicWl => "urn:factur-x.eu:1p0:basicwl",
        ZugferdProfile::Basic => "urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic",
        ZugferdProfile::En16931 => "urn:cen.eu:en16931:2017",
        ZugferdProfile::Extended => {
            "urn:cen.eu:en16931:2017#conformant#urn:factur-x.eu:1p0:extended"
        }
        ZugferdProfile::Xrechnung => UBL_CUSTOMIZATION_ID,
    }
}

/// Resolve a GuidelineID URN back to a profile.
pub fn reverse_profile_urn(urn: &str) -> Result<ZugferdProfile, ParseError> {
    match urn {
        "urn:factur-x.eu:1p0:minimum" => Ok(ZugferdProfile::Minimum),
        "urn:factur-x.eu:1p0:basicwl" => Ok(ZugferdProfile::BasicWl),
        "urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic" => Ok(ZugferdProfile::Basic),
        "urn:cen.eu:en16931:2017" => Ok(ZugferdProfile::En16931),
        "urn:cen.eu:en16931:2017#conformant#urn:factur-x.eu:1p0:extended" => {
            Ok(ZugferdProfile::Extended)
        }
        u if u == UBL_CUSTOMIZATION_ID => Ok(ZugferdProfile::Xrechnung),
        other => Err(ParseError::UnknownProfileUrn(other.to_string())),
    }
}
