import unittest
import xml.etree.ElementTree as ET

from check_mustang_report import check_report


VALID = '''<validation>
<pdf>ValidationResult [isCompliant=true]<summary status="valid"/></pdf>
<xml><summary status="valid"/></xml><summary status="valid"/>
</validation>'''


class ReportTests(unittest.TestCase):
    def test_both_valid(self):
        for kind in ("pdf", "xml"):
            check_report(VALID, kind)

    def test_pdf_failure_with_overall_valid_does_not_hide_xml_success(self):
        report = VALID.replace("isCompliant=true", "isCompliant=false")
        check_report(report, "xml")
        with self.assertRaises(ValueError):
            check_report(report, "pdf")

    def test_xml_failure_does_not_hide_pdf_success(self):
        report = VALID.replace('<xml><summary status="valid"', '<xml><summary status="invalid"')
        check_report(report, "pdf")
        with self.assertRaises(ValueError):
            check_report(report, "xml")

    def test_missing_false_or_ambiguous_compliance(self):
        for value in ("", "isCompliant=false", "isCompliant=true isCompliant=false"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                check_report(VALID.replace("isCompliant=true", value), "pdf")

    def test_missing_duplicate_and_malformed_reports(self):
        for report in ("", "<validation/>", "<other/>", VALID.replace("</validation>", '<pdf/><xml/></validation>')):
            for kind in ("pdf", "xml"):
                with self.subTest(report=report, kind=kind), self.assertRaises((ValueError, ET.ParseError)):
                    check_report(report, kind)

    def test_invalid_overall_status_is_not_ignored(self):
        report = VALID.replace('</xml><summary status="valid"', '</xml><summary status="invalid"')
        for kind in ("pdf", "xml"):
            with self.subTest(kind=kind), self.assertRaises(ValueError):
                check_report(report, kind)

    def test_invalid_nested_status_and_r008(self):
        for failure in ('<error status="invalid"/>', '<error type="PEPPOL-EN16931-R008"/>'):
            with self.subTest(failure=failure), self.assertRaises(ValueError):
                check_report(VALID.replace("<xml>", f"<xml>{failure}"), "xml")


if __name__ == "__main__":
    unittest.main()
