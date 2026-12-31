"""Release notes and versions, from CHANGELOG.md.

`prepare BUMP` moves what is under "Unreleased" under the next version, and prints it.
`notes VERSION` prints what a version has. BUMP is patch, minor, major or current.
"""

import datetime
import re
import sys

LOG, MANIFEST = "CHANGELOG.md", "Cargo.toml"


def read(path):
    with open(path, encoding="utf-8") as file:
        return file.read()


def write(path, text):
    with open(path, "w", encoding="utf-8", newline="\n") as file:
        file.write(text)


def current():
    return re.search(r'^version = "(\d+)\.(\d+)\.(\d+)"', read(MANIFEST), re.M)


def section(heading):
    found = re.search(rf"^## {re.escape(heading)}(?: - [^\n]*)?$\n(.*?)(?=^## |\Z)", read(LOG), re.M | re.S)
    return found.group(1).strip() if found else ""


def prepare(bump):
    major, minor, patch = map(int, current().groups())
    version = {
        "major": f"{major + 1}.0.0",
        "minor": f"{major}.{minor + 1}.0",
        "patch": f"{major}.{minor}.{patch + 1}",
        "current": f"{major}.{minor}.{patch}",
    }[bump]
    if not section("Unreleased"):
        sys.exit(f"Nothing is under Unreleased in {LOG}.")
    if section(version):
        sys.exit(f"{LOG} has {version} already.")
    heading = f"## Unreleased\n\n## {version} - {datetime.date.today()}\n"
    write(LOG, read(LOG).replace("## Unreleased\n", heading, 1))
    write(MANIFEST, read(MANIFEST).replace(current().group(0), f'version = "{version}"', 1))
    return version


if __name__ == "__main__":
    command, argument = sys.argv[1:]
    print(prepare(argument) if command == "prepare" else section(argument))
