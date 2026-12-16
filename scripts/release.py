"""Build local Windows x64 release candidates; never create a tag or upload."""
import argparse
from hashlib import sha256
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

from check import ROOT, Blocked, BLOCK, checks, git, history, policy, prep, repository, run, versions

SYSTEM = set("""advapi32 bcrypt bcryptprimitives cabinet cfgmgr32 combase comctl32 comdlg32 crypt32 d2d1 d3d11 dcomp dwmapi dwrite dxgi gdi32 imm32 kernel32 kernelbase mf mfplat mfreadwrite msvcrt ntdll ole32 oleaut32 powrprof propsys psapi rpcrt4 secur32 shcore shell32 shlwapi user32 userenv uxtheme version windowscodecs winmm ws2_32""".split())


def pe_validate(data, version, is_setup=False):
    def word(offset):
        return struct.unpack_from("<H", data, offset)[0]

    def dword(offset):
        return struct.unpack_from("<I", data, offset)[0]

    if data[:2] != b"MZ":
        raise Blocked("Missing Windows executable header.")
    pe = dword(0x3c)
    if data[pe:pe + 4] != b"PE\0\0":
        raise Blocked("Missing Windows PE header.")
    machine, n = struct.unpack_from("<HH", data, pe + 4)
    opt = pe + 24
    if (machine, word(opt), word(opt + 68)) != ((0x14c, 0x10b, 2) if is_setup else (0x8664, 0x20b, 2)):
        raise Blocked("Unexpected executable architecture or subsystem.")
    table = opt + word(pe + 20)
    directory = opt + (96 if is_setup else 112)
    sections = [struct.unpack_from("<IIII", data, table + i * 40 + 8) for i in range(n)]

    def off(rva):
        for _, start, size, raw in sections:
            if start <= rva < start + size:
                pos = raw + (rva - start)
                if 0 <= pos < len(data):
                    return pos
        raise Blocked("Invalid PE section mapping.")

    def zero(p):
        return data[p:data.index(b"\0", p)].decode("ascii").lower()

    imp = off(dword(directory + 8))
    imports = set()
    for i in range(1024):
        base = imp + 20 * i
        name = dword(base + 12)
        if not name:
            break
        lib = zero(off(name))
        if not lib.endswith(".dll"):
            raise Blocked("Unexpected PE import.")
        stem = lib[:-4]
        if not stem.startswith(("api-ms-win-", "ext-ms-win-")) and stem not in SYSTEM:
            raise Blocked(f"Non-system import needs review: {lib}.")
        imports.add(stem)
    else:
        raise Blocked("Unterminated PE import table.")
    if not imports:
        raise Blocked("Application import table is empty.")

    res = off(dword(directory + 16))

    def entries(relative):
        total = word(res + relative + 12) + word(res + relative + 14)
        return [struct.unpack_from("<II", data, res + relative + 16 + i * 8) for i in range(total)]

    def resource(type_id, item_id=None):
        first = dict(entries(0))[type_id]
        ids = dict(entries(first & 0x7fffffff))
        second = ids[item_id] if item_id is not None else next(iter(ids.values()))
        leaf = entries(second & 0x7fffffff)[0][1]
        rva, count = struct.unpack_from("<II", data, res + leaf)
        p = off(rva)
        return data[p:p + count]

    version_info = resource(16)
    if version.encode("utf-16le") not in version_info:
        raise Blocked("Executable version resource disagrees with Cargo.")
    if not is_setup:
        for gid, min_count in [(1, 13), (2, 13), (3, 13), (101, 7), (102, 7)]:
            group = resource(14, gid)
            if len(group) < 6 or word_for_group(group) < min_count:
                raise Blocked(f"Missing required Windows icon images in group {gid}.")
    else:
        manifest = resource(24)
        if b"asInvoker" not in manifest or b"requireAdministrator" in manifest:
            raise Blocked("Setup must request current-user execution, not elevation.")
    for rule in ("personal Windows path", "workstation path"):
        if BLOCK[rule].search(data):
            raise Blocked("Executable contains a local machine path.")
    return imports


def word_for_group(group):
    reserved, kind, count = struct.unpack_from("<HHH", group)
    if reserved != 0 or kind != 1 or len(group) != 6 + 14 * count:
        raise Blocked("Malformed group icon resource.")
    return count


def versioned_zip(path, payload):
    with ZipFile(path, "w", compression=ZIP_DEFLATED, compresslevel=9) as z:
        for name, data in sorted(payload.items()):
            zi = ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            zi.compress_type = ZIP_DEFLATED
            z.writestr(zi, data)
    with ZipFile(path) as z:
        if z.testzip() or set(z.namelist()) != set(payload) or any(z.read(n) != d for n, d in payload.items()):
            raise Blocked("Portable ZIP differs from release inputs.")


def manifest(payload):
    return "".join(f"{sha256(data).hexdigest()}  {name}\n" for name, data in sorted(payload.items())).encode()


def build(target, offline):
    env = os.environ.copy()
    if target.endswith("-msvc"):
        if not shutil.which("rc.exe"):
            raise Blocked("Start the x64 VS Developer Command Prompt (Windows SDK rc.exe is required).")
        # Pass arguments without shell splitting (profile and checkout paths may
        # contain spaces). Cargo applies flags to the named target, not host tools.
        flags = ["-C", "target-feature=+crt-static"]
        cargo_home = Path(env.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
        remaps = {
            (str(root), name)
            for path, name in ((ROOT, "."), (cargo_home, "cargo"))
            for root in (path, path.as_posix())
        }
        flags.extend(f"--remap-path-prefix={root}={name}" for root, name in sorted(remaps))
        env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(flags)
    run("cargo", "build", "--locked", "--release", "--target", target, *(["--offline"] if offline else []), env=env)
    base = Path(env.get("CARGO_TARGET_DIR", ROOT / "target"))
    return ROOT / base / target / "release/luma.exe"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--target", choices=["x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu"], default="x86_64-pc-windows-msvc")
    ap.add_argument("--offline", action="store_true")
    ap.add_argument("--windows-build-only", action="store_true", help="Only compile and attest the binary after the check workflow.")
    ap.add_argument("--makensis", default="makensis")
    ap.add_argument("--sevenzip", default="7z")
    args = ap.parse_args()
    repository()
    if args.windows_build_only:
        pe_validate(build(args.target, args.offline).read_bytes(), versions())
        print("Windows x64 executable: architecture, icons, version and system imports verified.")
        return
    allow, assets = policy()
    prep(allow, assets, True)
    if git("diff", "--quiet", check=False) or git("diff", "--cached", "--quiet", check=False) or git("ls-files", "--others", "--exclude-standard"):
        raise Blocked("Release requires a clean committed tree.")
    history(git("rev-parse", "HEAD").decode().strip(), "", allow, assets, set())
    checks(args.offline)
    version = versions()
    app = build(args.target, args.offline)
    app_data = app.read_bytes()
    pe_validate(app_data, version)

    # Keep failed builds from overwriting or appearing in a previous candidate.
    dest = ROOT / "dist" / "release-candidate"
    if dest.exists():
        raise Blocked("Move or remove the previous dist/release-candidate before starting a build.")
    dest.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="release-check-", dir=dest.parent) as temp:
        stage = Path(temp)
        pack = stage / f"Luma-{version}-Windows-x64-portable.zip"
        installer = stage / f"Luma-{version}-Setup.exe"
        payload = {"Luma.exe": app_data}
        for item in sorted(allow):
            if item.startswith("notices/") or item in {"README.md", "Register-Open-With.cmd", "Unregister-Open-With.cmd"}:
                payload[item] = (ROOT / item).read_bytes()
        payload["SHA256SUMS.txt"] = manifest(payload)
        versioned_zip(pack, payload)
        prefix = "/" if os.name == "nt" else "-"
        run(args.makensis, prefix+"WX", prefix+f"DAPP_EXE={app}", prefix+f"DSETUP_OUT={installer}", prefix+"DLUMA_SETUP_ZLIB", "Luma.nsi", cwd=ROOT / "installer")
        pe_validate(installer.read_bytes(), version, True)
        run(args.sevenzip, "t", str(installer))
        inner = subprocess.check_output([args.sevenzip, "e", "-so", str(installer), "Luma.stage"])
        if inner != app_data:
            raise Blocked("NSIS payload differs from the portable application.")
        notice = stage / "INSTALLER-NOTICES.md"
        shutil.copyfile(ROOT / "notices/INSTALLER-NOTICES.md", notice)
        # Build provenance and license file are shipped alongside the executable.
        summary = stage / "BUILD.txt"
        nsis_version = subprocess.check_output([args.makensis, prefix+"VERSION"], text=True).strip()
        summary.write_text(
            "commit " + git("rev-parse", "HEAD").decode() + "target " + args.target + "\n"
            + subprocess.check_output(["rustc", "--version"], text=True) + "NSIS " + nsis_version + " (zlib)\n",
            encoding="utf-8",
        )
        files = [pack, installer, notice, summary]
        (stage / "SHA256SUMS.txt").write_bytes(manifest({p.name: p.read_bytes() for p in files}))
        stage.rename(dest)
    print(f"Validated {version} candidates: portable and Setup contain identical application data.")


if __name__ == "__main__":
    try:
        main()
    except (AssertionError, Blocked, ValueError, KeyError, OSError, struct.error, subprocess.CalledProcessError) as exc:
        print(f"Release candidate blocked: {exc or 'invalid package configuration'}", file=sys.stderr)
        sys.exit(1)
