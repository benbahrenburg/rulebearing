# Copyright (c) 2026 Ben Bahrenburg. MIT License.
"""publish.sh against a stand-in for Maven Central, with a signing key made for the run.

Plan: docs/plans/pending/0006-java-archunit.md, Step 10 (6F). Needs bash, gpg, curl, jq and zip.
"""

from __future__ import annotations

import base64
import hashlib
import io
import json
import os
import re
import subprocess
import threading
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import TYPE_CHECKING

import pytest

if TYPE_CHECKING:
    from collections.abc import Iterator

SCRIPT = Path(__file__).resolve().parents[1] / "publish.sh"
GROUP = "io/github/benbahrenburg"
PASSPHRASE = "a passphrase"  # noqa: S105 - of a key made for one test run
CLASSIFIERS = (
    "linux-x64",
    "linux-x64-musl",
    "linux-arm64",
    "macos-arm64",
    "macos-x64",
    "windows-x64",
)


class Central:
    """A stand-in for the publisher API and the repository, which records what it was sent."""

    def __init__(self) -> None:
        """Start serving on a free port."""
        self.published = False
        self.states = ["PENDING", "PUBLISHING", "PUBLISHED"]
        self.calls: list[str] = []
        self.tokens: set[str] = set()
        self.bundle = b""
        central = self

        class Handler(BaseHTTPRequestHandler):
            def do_GET(self) -> None:
                central.calls.append(f"GET {self.path}")
                self.answer(200 if central.published else 404, b"")

            def do_POST(self) -> None:
                body = self.rfile.read(int(self.headers["Content-Length"] or 0))
                central.calls.append(f"POST {self.path}")
                central.tokens.add(self.headers["Authorization"])
                if self.path.startswith("/upload"):
                    start = body.index(b"\r\n\r\n") + 4
                    central.bundle = body[start : body.rindex(b"\r\n--")]
                    self.answer(201, b"deployment-1")
                    return
                state = {"deploymentState": central.states.pop(0), "errors": {"pom": ["no name"]}}
                self.answer(200, json.dumps(state).encode())

            def answer(self, status: int, body: bytes) -> None:
                self.send_response(status)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_: object) -> None:
                """Keep the test output clean."""

        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        threading.Thread(target=self.server.serve_forever, daemon=True).start()


@pytest.fixture
def central() -> Iterator[Central]:
    """Serve a stand-in for the length of a test."""
    stand_in = Central()
    yield stand_in
    stand_in.server.shutdown()


@pytest.fixture(scope="session")
def key(tmp_path_factory: pytest.TempPathFactory) -> str:
    """Make a signing key with a passphrase, armoured as the secret holds it."""
    home = tmp_path_factory.mktemp("gpg")
    home.chmod(0o700)
    gpg = ["gpg", "--homedir", str(home), "--batch", "--pinentry-mode", "loopback"]
    secret = ["--passphrase", PASSPHRASE]
    subprocess.run(  # noqa: S603 - a fixed command over a directory this test created
        [*gpg, *secret, "--quick-generate-key", "test@example.invalid", "ed25519", "sign"],
        check=True,
        capture_output=True,
    )
    exported = subprocess.run(  # noqa: S603 - the same
        [*gpg, *secret, "--armor", "--export-secret-keys"], check=True, capture_output=True
    )
    return exported.stdout.decode()


@pytest.fixture
def packed(tmp_path: Path) -> Path:
    """Write the files pack.sh writes for a release, with stand-in contents."""
    root = tmp_path / "repository"
    for package in ("rulebearing", "rulebearing-maven-plugin", "rulebearing-junit5"):
        directory = root / GROUP / package / "1.2.3"
        directory.mkdir(parents=True)
        (directory.parent / "maven-metadata.xml").write_text("<metadata/>")
        suffixes = [".pom", ".jar", "-sources.jar", "-javadoc.jar"]
        if package == "rulebearing":
            suffixes += [f"-{classifier}.jar" for classifier in CLASSIFIERS]
        for suffix in suffixes:
            file = directory / f"{package}-1.2.3{suffix}"
            file.write_text(suffix)
            digest = hashlib.sha1(file.read_bytes(), usedforsecurity=False)
            file.with_name(f"{file.name}.sha1").write_text(digest.hexdigest())
    return root


def publish(central: Central, key: str, *arguments: object) -> subprocess.CompletedProcess[str]:
    """Run the script against the stand-in."""
    environment = {
        "PATH": os.environ["PATH"],
        "MAVEN_GPG_PRIVATE_KEY": key,
        "MAVEN_GPG_PASSPHRASE": PASSPHRASE,
        "MAVEN_CENTRAL_USERNAME": "name",
        "MAVEN_CENTRAL_PASSWORD": "pass:word",
        "CENTRAL_API": central.url,
        "CENTRAL_FILES": central.url,
        "CENTRAL_POLL_SECONDS": "0",
    }
    return subprocess.run(  # noqa: S603 - the script under test over this test's own files
        [str(SCRIPT), *map(str, arguments)],
        check=False,
        capture_output=True,
        text=True,
        env=environment,
    )


def test_every_file_is_uploaded_signed_as_one_deployment(
    central: Central, key: str, packed: Path
) -> None:
    """The bundle holds each jar and pom with its checksum and signature, and nothing else."""
    result = publish(central, key, packed, "1.2.3")
    assert result.returncode == 0, result.stderr
    assert "rulebearing 1.2.3 is published" in result.stdout
    names = zipfile.ZipFile(io.BytesIO(central.bundle)).namelist()
    files = sorted(n for n in names if re.search(r"\.(jar|pom)$", n))
    assert len(files) == 3 * 4 + len(CLASSIFIERS)
    assert sorted(names) == sorted(f + suffix for f in files for suffix in ("", ".asc", ".sha1"))
    assert all(f.startswith(f"{GROUP}/rulebearing") for f in files)
    assert central.tokens == {"Bearer " + base64.b64encode(b"name:pass:word").decode()}
    assert central.calls == [
        f"GET /{GROUP}/rulebearing/1.2.3/rulebearing-1.2.3.pom",
        "POST /upload?publishingType=AUTOMATIC&name=rulebearing-1.2.3",
        *["POST /status?id=deployment-1"] * 3,
    ]


def test_a_published_version_is_left_alone(central: Central, key: str, packed: Path) -> None:
    """A release job that runs again uploads nothing."""
    central.published = True
    result = publish(central, key, packed, "1.2.3")
    assert result.returncode == 0, result.stderr
    assert "already has 1.2.3" in result.stdout
    assert [c.split()[0] for c in central.calls] == ["GET"]


def test_a_refused_deployment_fails_with_centrals_reason(
    central: Central, key: str, packed: Path
) -> None:
    """The job is red and says what Central said."""
    central.states = ["VALIDATING", "FAILED"]
    result = publish(central, key, packed, "1.2.3")
    assert result.returncode == 1
    assert "no name" in result.stderr


def test_a_missing_platform_stops_the_release(central: Central, key: str, packed: Path) -> None:
    """A version is published whole or not at all, because Central never lets it change."""
    (packed / GROUP / "rulebearing/1.2.3/rulebearing-1.2.3-macos-x64.jar").unlink()
    result = publish(central, key, packed, "1.2.3")
    assert result.returncode == 1
    assert "macos-x64.jar is not packed" in result.stderr
    assert central.calls == []


def test_the_bundle_alone_needs_no_token(
    central: Central, key: str, packed: Path, tmp_path: Path
) -> None:
    """--bundle-only writes the signed bundle and calls nobody."""
    bundle = tmp_path / "bundle.zip"
    result = publish(central, key, "--bundle-only", bundle, packed, "1.2.3")
    assert result.returncode == 0, result.stderr
    assert zipfile.ZipFile(bundle).testzip() is None
    assert central.calls == []


def test_a_missing_key_is_named(central: Central, packed: Path) -> None:
    """Without the signing key nothing is uploaded."""
    result = publish(central, "", packed, "1.2.3")
    assert result.returncode == 1
    assert "MAVEN_GPG_PRIVATE_KEY is not set" in result.stderr
