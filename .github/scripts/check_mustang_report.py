"""Check one independent validity result from the pinned Mustang XML report."""

import argparse
import re
import xml.etree.ElementTree as ET
from pathlib import Path


def check_report(report: str, kind: str) -> None:
    root = ET.fromstring(report)
    if root.tag != "validation":
        raise ValueError("missing validation report root")
    for child in root:
        if child.tag not in ("pdf", "xml") and any(node.get("status") == "invalid" for node in child.iter()):
            raise ValueError("report contains an invalid result outside the validity sections")
    sections = root.findall(kind)
    if len(sections) != 1:
        raise ValueError(f"expected exactly one {kind} validation result")
    section = sections[0]
    summaries = section.findall("summary")
    if len(summaries) != 1 or summaries[0].get("status") != "valid":
        raise ValueError(f"{kind} validation did not report valid")
    if any(node.get("status") == "invalid" for node in section.iter()):
        raise ValueError(f"{kind} report contains an invalid result")
    text = "".join(section.itertext())
    if kind == "pdf":
        # 2.26.0 embeds veraPDF's Java result in the PDF section. Do not accept
        # an overall valid summary or a successful CLI exit as PDF/A evidence.
        flags = re.findall(r"\bisCompliant\s*=\s*(true|false)\b", text)
        if flags != ["true"]:
            raise ValueError("PDF/A compliance is missing, false or ambiguous")
    elif "PEPPOL-EN16931-R008" in report:
        raise ValueError("XML report contains PEPPOL-EN16931-R008")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=("pdf", "xml"))
    parser.add_argument("reports", nargs="+", type=Path)
    args = parser.parse_args()
    failed = False
    for path in args.reports:
        try:
            check_report(path.read_text(encoding="utf-8"), args.kind)
        except (OSError, ValueError, ET.ParseError) as error:
            print(f"{path}: {error}")
            failed = True
    raise SystemExit(1 if failed else 0)


if __name__ == "__main__":
    main()
