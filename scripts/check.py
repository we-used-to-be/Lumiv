"""Repository safety and shared verification, Python 3.11+, stdlib only."""
import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
OID = re.compile(r"(?:[0-9a-f]{40}|[0-9a-f]{64})\Z")
PATH = re.compile(r"(?:[a-zA-Z0-9_.-]+/)*[a-zA-Z0-9_.-]+\Z")
HEX = re.compile(r"[0-9a-f]{64}\Z")
BINARY_ASSETS = {".ico", ".png", ".jpg"}
BLOCK = {
    "private key": re.compile(rb"-----BEGIN (?:RSA |EC |DSA |OPENSSH |ENCRYPTED )?PRIVATE KEY-----"),
    "GitHub token": re.compile(rb"(?:gh[pousr]_[A-Za-z0-9]{30,255}|github_pat_[A-Za-z0-9_]{60,255})"),
    "AWS key": re.compile(rb"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b"),
    "other token": re.compile(rb"\b(?:xox[bpars]-[A-Za-z0-9-]{12,}|sk-(?:proj-)?[A-Za-z0-9_-]{24,})"),
    "credential assignment": re.compile(
        rb"""(?im)^\s*(?:api[_-]?key|password|access[_-]?token|client[_-]?secret)\s*[:=]\s*["']?[a-z\d_+./=-]{12,}"""
    ),
    "personal Windows path": re.compile(rb"(?i)[a-z]:[\\/]+(?:users|documents and settings)[\\/]+[a-z\d_\x80-\xff]"),
    "workstation path": re.compile(rb"(?i)/(?:workspa[c]e/scratc[h]|hom[e]/agen[t]|User[s]/[a-z\d_])"),
    "private material pointer": re.compile(rb"\blibfil[e]_[a-f0-9]{24,}"),
}


class Blocked(Exception):
    pass


def git(*args, check=True):
    run = subprocess.run(["git", *args], cwd=ROOT, capture_output=True)
    if check and run.returncode:
        raise Blocked(f"Git {args[0]} failed. Check repository and available commit history.")
    return run.stdout if check else run.returncode


def repository():
    if Path(git("rev-parse", "--show-toplevel").decode().strip()).resolve() != ROOT:
        raise Blocked("Run inside the Lumiv repository, not a parent Git checkout.")


def clean_path(value):
    if not PATH.fullmatch(value) or any(p in (".", "..") for p in value.split("/")):
        raise Blocked("Invalid or nonstandard path in upload set.")
    return value


def policy(*, historical=False):
    current = set()
    retired = set()
    for line in (ROOT / "scripts/files.txt").read_text(encoding="utf-8").splitlines():
        kind = line.startswith("retired ")
        name = clean_path(line.removeprefix("retired "))
        if name in current or name in retired:
            raise Blocked("Duplicate upload or retired path.")
        (retired if kind else current).add(name)
    if len({p.casefold() for p in current}) != len(current):
        raise Blocked("Case-conflicting current upload paths.")

    assets = {}
    archived = {}
    for line in (ROOT / "scripts/assets.sha256").read_text(encoding="utf-8").splitlines():
        kind = line.startswith("retired ")
        digest, name = line.removeprefix("retired ").split("  ", 1)
        if (
            not HEX.fullmatch(digest)
            or name not in (current | retired if kind else current)
            or not name.startswith("assets/")
            or Path(name).suffix not in (BINARY_ASSETS | {".svg"})
            or digest in assets.get(name, ())
            or digest in archived.get(name, ())
            or (not kind and name in assets)
        ):
            raise Blocked("Invalid fixed asset SHA-256 manifest.")
        (archived if kind else assets).setdefault(name, set()).add(digest)
    if any(Path(name).suffix in BINARY_ASSETS and name not in assets for name in current):
        raise Blocked("Current binary artwork requires a current approved SHA-256.")
    if any(Path(name).suffix in BINARY_ASSETS and name not in archived for name in retired):
        raise Blocked("Retired binary artwork requires an archived approved SHA-256.")
    if historical:
        for name, digests in archived.items():
            assets.setdefault(name, set()).update(digests)
        return current | retired, assets
    return current, assets


def limit(name):
    return (2 if name in {"notices/COPYRIGHT-library.html", "notices/COPYRIGHT-library.txt"} else 1) * 1024 ** 2


def inspect(name, blob, assets):
    if len(blob) > limit(name):
        raise Blocked(f"{name}: too large for this source repository.")
    if name in assets:
        if sha256(blob).hexdigest() not in assets[name]:
            raise Blocked(f"{name}: asset hash changed; review artwork before updating its digest.")
        if Path(name).suffix in BINARY_ASSETS:
            return
        # SVGs are pinned, but still scan the actual text for secrets/paths.
    try:
        blob.decode("utf-8")
    except UnicodeDecodeError:
        raise Blocked(f"{name}: unexpected binary file.") from None
    if b"\0" in blob or blob.startswith(b"version https://git-lfs"):
        raise Blocked(f"{name}: unexpected binary data or LFS pointer.")
    for rule, pattern in BLOCK.items():
        m = pattern.search(blob)
        if m:
            lineno = blob.count(b"\n", 0, m.start()) + 1
            raise Blocked(f"{name}:{lineno}: rejected ({rule}); value not printed.")


def prep(allowed, assets, initial=False):
    names = {clean_path(x.decode()) for x in git("ls-files", "-z", "--cached", "--others", "--exclude-standard").split(b"\0") if x}
    # An unstaged rename leaves its old path in Git's index. Only ignore
    # explicitly retired paths that are actually absent from the working tree.
    if names - allowed:
        historical, _ = policy(historical=True)
        names -= {n for n in (names - allowed) & historical if not os.path.lexists(ROOT / n)}
    if names != allowed:
        raise Blocked(f"Upload set mismatch: {len(names - allowed)} extra, {len(allowed - names)} missing. Check scripts/files.txt and Git status.")
    for name in sorted(names):
        p = ROOT / name
        if not p.is_file() or p.is_symlink():
            raise Blocked(f"{name}: missing or symlink in source snapshot.")
        if not p.resolve().is_relative_to(ROOT) or any((ROOT / part).is_symlink() for part in p.relative_to(ROOT).parents):
            raise Blocked(f"{name}: parent path resolves outside the audited tree.")
        if p.stat().st_size > limit(name):
            raise Blocked(f"{name}: file exceeds source size limit.")
        inspect(name, p.read_bytes(), assets)
    if initial:
        print(f"Upload allowlist and source contents checked: {len(names)} files.")


def commit(arg):
    if not OID.fullmatch(arg):
        raise Blocked("Unexpected Git commit ID.")
    return git("rev-parse", "--verify", f"{arg}^{{commit}}").decode().strip()


def history(tip, base, allowed, assets, seen):
    # Include old commits reachable from a newly published ref, even if a later
    # commit deletes the offending file. Also recheck the complete tip.
    if git("rev-parse", "--is-shallow-repository").strip() != b"false":
        raise Blocked("A shallow checkout cannot audit push history.")
    tip = commit(tip)
    revs = [tip] + ([f"^{commit(base)}"] if base and base.strip("0") else [])
    revs = set(git("rev-list", *revs).decode().splitlines()) | {tip}
    past_paths, past_assets = policy(historical=True)
    for rev in revs:
        is_tip = rev == tip
        paths, digests = (allowed, assets) if is_tip else (past_paths, past_assets)
        inspect(f"commit {rev[:12]} message", git("show", "-s", "--format=%B", rev), digests)
        names = set()
        for entry in git("ls-tree", "-r", "-z", rev).split(b"\0"):
            if not entry:
                continue
            info, name = entry.split(b"\t", 1)
            mode, kind, oid = info.decode().split()
            name = clean_path(name.decode())
            names.add(name)
            if name not in paths or mode not in ("100644", "100755") or kind != "blob":
                raise Blocked(f"{rev[:12]} contains a non-allowlisted path or mode. Review Git history before uploading.")
            # A historic match is not necessarily a match under today's stricter policy.
            file_version = (is_tip, name, oid)
            if file_version not in seen:
                length = int(git("cat-file", "-s", oid))
                if length > limit(name):
                    raise Blocked(f"{name}: history blob exceeds source size limit.")
                inspect(name, git("cat-file", "blob", oid), digests)
                seen.add(file_version)
        if is_tip and names != allowed:
            raise Blocked("Candidate commit does not contain the complete approved file set.")


def versions():
    if not __debug__:
        raise Blocked("Run with normal Python, not -O/PYTHONOPTIMIZE.")
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    if cargo["package"].get("license") != "GPL-3.0-only":
        raise Blocked("Cargo license must match the Lumiv GPLv3 notice.")
    license_digest = sha256((ROOT / "LICENSE").read_bytes()).hexdigest()
    if license_digest != "3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986":
        raise Blocked("LICENSE differs from the GNU GPLv3 text.")
    version = cargo["package"]["version"]
    assert re.fullmatch(r"\d+\.\d+\.\d+", version)
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
    assert [p["version"] for p in lock["package"] if p["name"] == "lumiv"] == [version]
    rc = (ROOT / "assets/win.rc").read_text(encoding="utf-8")
    dotted = re.escape(version)
    numbers = version.replace(".", ",") + ",0"
    assert all(re.search(rf"(?mi)^\s*{key}\s+{numbers}\s*$", rc) for key in ("FILEVERSION", "PRODUCTVERSION"))
    assert all(re.search(rf'VALUE "{key}", "{dotted}"', rc) for key in ("FileVersion", "ProductVersion"))
    assert f'!define VERSION "{version}"' in (ROOT / "installer/Lumiv.nsi").read_text(encoding="utf-8")
    return version


def run(*args, env=None, cwd=ROOT):
    subprocess.run(args, env=env, cwd=cwd, check=True)


def checks(offline):
    print(f"Version agreement: {versions()}.", flush=True)
    run(sys.executable, "installer/sync_associations.py", "--check")
    run("cargo", "fmt", "--check")
    run("cargo", "test", "--locked", *(["--offline"] if offline else []))


def install_hook():
    if git("config", "--get", "core.hooksPath", check=False) == 0:
        raise Blocked("A custom core.hooksPath is already configured; keep it and integrate the prepared hook yourself.")
    dest = ROOT / git("rev-parse", "--git-path", "hooks/pre-push").decode().strip()
    source = ROOT / ".githooks/pre-push"
    if dest.is_symlink() or (dest.exists() and (not dest.is_file() or dest.read_bytes() != source.read_bytes())):
        raise Blocked("Existing pre-push hook was not changed; integrate the prepared hook yourself.")
    dest.parent.mkdir(parents=True, exist_ok=True)
    if not dest.exists():
        # Exclusive creation so another hook cannot be overwritten.
        with dest.open("xb") as hook:
            hook.write(source.read_bytes())
    dest.chmod(dest.stat().st_mode | 0o111)
    print("Installed this repository's pre-push hook.")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--offline", action="store_true")
    modes = ap.add_mutually_exclusive_group()
    modes.add_argument("--scan-only", action="store_true")
    modes.add_argument("--install-hook", action="store_true")
    modes.add_argument("--pre-push", action="store_true")
    modes.add_argument("--ci", action="store_true")
    args = ap.parse_args()
    repository()
    if args.install_hook:
        install_hook()
        return
    allowed, assets = policy()
    prep(allowed, assets, True)
    if args.pre_push or args.ci:
        if git("diff", "--quiet", check=False) or git("diff", "--cached", "--quiet", check=False):
            raise Blocked("Commit tracked changes before checking an exact push candidate.")
        head = git("rev-parse", "HEAD").decode().strip()
        seen = set()
        if args.pre_push:
            for line in sys.stdin:
                _, local, _, remote = line.split()
                if OID.fullmatch(local) and not local.strip("0"):  # ref deletion publishes no object
                    continue
                if commit(local) != head:
                    raise Blocked("Check out the exact branch/tag you are pushing; only the verified HEAD can be published.")
                history(local, remote, allowed, assets, seen)
        else:
            payload = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
            base = (payload.get("pull_request") or {}).get("base", {}).get("sha") or payload.get("before", "")
            history(head, base, allowed, assets, seen)
        print(f"Outgoing history checked: {len({(n, o) for _, n, o in seen})} distinct file versions.", flush=True)
    if not args.scan_only:
        checks(args.offline)


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, Blocked, ValueError, KeyError, OSError, subprocess.CalledProcessError) as exc:
        print(f"Verification blocked: {exc or 'inconsistent or invalid package/asset configuration'}", file=sys.stderr)
        sys.exit(1)
