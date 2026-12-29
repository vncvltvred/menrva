#!/usr/bin/env python3
"""Exercise actual distro admission run blocks with real temporary Git refs and stub gh."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent.parent
STEPS = {
    "linux-arch": "Validate release and exact archive",
    "linux-rpm": "Validate release identity and download exact payload",
    "linux-flatpak": "Admit pinned release payload",
    "linux-snap": "Admit pinned release payload",
}


def admission(name, step):
    text = (ROOT / f".github/workflows/{name}.yml").read_text()
    assert '          ref: refs/tags/${{ inputs.tag }}\n' in text
    marker = f"      - name: {step}\n"
    assert text.count(marker) == 1, name
    start = text.index("        run: |\n", text.index(marker)) + len("        run: |\n")
    lines = []
    for line in text[start:].splitlines():
        if not line.strip():
            lines.append("")
        elif line.startswith("          "):
            lines.append(line[10:])
        else:
            break
    assert any(line.startswith("gh release download ") for line in lines), name
    return "\n".join(lines) + "\n"


def main():
    blocks = {name: admission(name, step) for name, step in STEPS.items()}
    host_arch = os.uname().machine
    arch = "aarch64" if host_arch in ("aarch64", "arm64") else "x86_64"
    with tempfile.TemporaryDirectory(prefix="menrva-distro-refs-") as temporary:
        root = Path(temporary)
        home = root / "home"; home.mkdir()
        scratch = root / "tmp"; scratch.mkdir()
        bin_dir = root / "bin"; bin_dir.mkdir()
        marker = root / "download-arguments"
        mock = bin_dir / "gh"
        mock.write_text('#!/bin/sh\nprintf "%s\\n" "$@" >"$MOCK_GH_MARKER"\nexit 97\n')
        mock.chmod(0o755)
        if host_arch != arch:
            # The workflow models a Linux runner even when this offline test
            # is invoked from a developer machine with another uname spelling.
            uname = bin_dir / "uname"
            uname.write_text(f'#!/bin/sh\n[ "$1" = -m ] || exit 96\nprintf "%s\\n" "{arch}"\n')
            uname.chmod(0o755)
        env = {
            "HOME": str(home), "TMPDIR": str(scratch), "RUNNER_TEMP": str(scratch), "PATH": str(bin_dir) + os.pathsep + os.defpath,
            "LC_ALL": "C", "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_AUTHOR_NAME": "Fixture", "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
            "GIT_COMMITTER_NAME": "Fixture", "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
            "GIT_AUTHOR_DATE": "2026-01-01T00:00:00+00:00",
            "GIT_COMMITTER_DATE": "2026-01-01T00:00:00+00:00",
            "GIT_TERMINAL_PROMPT": "0", "MOCK_GH_MARKER": str(marker),
            "GITHUB_REPOSITORY": "fixture/repo", "GITHUB_ENV": str(root / "workflow-env"),
            "ARCH": arch,
        }
        def git(repo, *args):
            return subprocess.check_output(["git", "-C", str(repo), *args], env=env, text=True).strip()
        def init(repo, with_files=False):
            repo.mkdir()
            git(repo, "init", "-q", "-b", "main")
            if with_files:
                for file in ("packaging/release-name.sh", "desktop/src/web_view/loader.rs"):
                    p = repo / file; p.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(ROOT / file, p)

        source = root / "source"
        init(source, with_files=True)
        git(source, "add", ".")
        git(source, "commit", "-q", "-m", "first")
        first = git(source, "rev-parse", "HEAD")
        stable, annotated = "v1.2.3", "v1.2.3-beta"
        git(source, "tag", stable)
        git(source, "tag", "-a", annotated, "-m", "annotated alias")
        # Concrete witness of the old exact-match bug: describe prefers an
        # annotated alias even though the requested lightweight tag is valid.
        assert git(source, "describe", "--tags", "--exact-match", "HEAD") == annotated
        git(source, "commit", "-q", "--allow-empty", "-m", "other")
        second = git(source, "rev-parse", "HEAD")
        git(source, "branch", stable, second)  # same-named branch, different commit
        git(source, "branch", "v3.0.0", second)  # no such tag
        git(source, "branch", "refs/tags/v3.0.1", second)  # DWIM spelling, not a tag
        blob = git(source, "rev-parse", "HEAD:desktop/src/web_view/loader.rs")
        git(source, "tag", "v4.0.0", blob)  # ref exists but does not peel to commit

        # Model checkout v4's explicit, shallow, tag-only refspec with an
        # actual *local* fetch (no network or GitHub action invocation).
        def shallow(tag):
            checkout = root / ("shallow-" + tag)
            init(checkout)
            ref = "refs/tags/" + tag
            git(checkout, "fetch", "-q", "--depth=1", "--no-tags", str(source), f"+{ref}:{ref}")
            git(checkout, "checkout", "-q", "--detach", ref)
            assert git(checkout, "rev-parse", "--is-shallow-repository") == "true"
            assert git(checkout, "rev-parse", "--verify", "HEAD^{commit}") == first
            return checkout
        shallow_stable, shallow_annotated = shallow(stable), shallow(annotated)
        unborn = root / "unborn"
        init(unborn, with_files=True)

        count = 0
        def attempt(repo, tag, allowed):
            nonlocal count
            for name, block in blocks.items():
                marker.unlink(missing_ok=True)
                for folder in ("input", "artifacts"):
                    assert not (repo / folder).exists()
                result = subprocess.run(["bash", "-c", block], cwd=repo, env=dict(env, TAG=tag),
                                        capture_output=True, text=True, timeout=15)
                if allowed:
                    # Our stub exits before any archive admission, container
                    # creation, native build or publishing. Verify actual args.
                    assert result.returncode == 97 and marker.is_file(), (name, tag, result.stderr)
                    wanted_arch = "x86_64" if name == "linux-arch" else arch
                    arguments = marker.read_text().splitlines()
                    input_dir = arguments[6]
                    if name == "linux-arch":
                        actual = Path(input_dir)
                        assert actual.parent == scratch and actual.name.startswith("menrva-arch-input.")
                        assert actual.is_dir()
                    else:
                        assert input_dir == "input"
                    assert arguments == [
                        "release", "download", tag, "--repo", "fixture/repo", "--dir", input_dir,
                        "--pattern", f"menrva-{tag[1:]}-linux-{wanted_arch}.tar.gz",
                        "--pattern", "SHA256SUMS.txt",
                    ]
                    if name != "linux-arch":
                        for folder in ("input", "artifacts"):
                            shutil.rmtree(repo / folder)
                else:
                    assert result.returncode != 0 and not marker.exists(), (name, tag, result.stdout, result.stderr)
                    assert not (repo / "input").exists() and not (repo / "artifacts").exists()
                assert not Path(env["GITHUB_ENV"]).exists()
                count += 1

        git(source, "checkout", "-q", "--detach", "refs/tags/" + stable)
        assert git(source, "rev-parse", "HEAD") == first
        attempt(source, stable, True)
        attempt(source, annotated, True)
        attempt(shallow_stable, stable, True)
        attempt(shallow_annotated, annotated, True)

        git(source, "checkout", "-q", "--detach", second)
        for tag in (stable, "v3.0.0", "v3.0.1", "v4.0.0", "v1.2"):
            attempt(source, tag, False)
        attempt(unborn, stable, False)
        print(f"Explicit distro release refs: {count} actual admission-block cases; qualified local shallow fetch, aliases, branch conflicts and refusal controls passed (stub gh only).")


def rpm_native_verifier_owner():
    """Run the actual native workflow block against a stub container runner."""
    text = (ROOT / ".github/workflows/linux-rpm.yml").read_text()
    assert 'ref: refs/tags/${{ inputs.tag }}' in text
    assert 'ref: ${{ github.workflow_sha }}' in text
    for path in ("rpm/native-test.sh", "rpm/removal-inventory.py", "rpm/identity.sh",
                 "verify-installed-release.sh"):
        assert f"            packaging/linux/{path}\n" in text
    marker = "      - name: Native package build and disposable installation"
    start = text.index("        run: |\n", text.index(marker)) + len("        run: |\n")
    block = []
    for line in text[start:].splitlines():
        if not line.strip():
            block.append("")
        elif line.startswith("          "):
            block.append(line[10:])
        else:
            break
    with tempfile.TemporaryDirectory(prefix="menrva-rpm-verifier-owner-") as td:
        root = Path(td)
        (root / "input").mkdir()
        (root / "artifacts").mkdir()
        bin_dir = root / "bin"
        bin_dir.mkdir()
        relative = Path("packaging/linux/rpm/native-test.sh")
        old = root / relative
        current = root / ".menrva-workflow-admission" / relative
        for path, label in ((old, "old-selected"), (current, "current-workflow")):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(f'#!/bin/sh\nprintf "%s\\n" "{label}" > "$RECEIPT"\n'
                            '[ "$MODE" != refuse ]\n')
        docker = bin_dir / "docker"
        docker.write_text("""#!/usr/bin/env python3
import os, pathlib, sys, subprocess
args = sys.argv[1:]
if args[0] == "pull":
    sys.exit(0)
if args[:2] == ["image", "inspect"]:
    print("fixture@sha256:"+"a"*64); sys.exit(0)
assert args[:3] == ["run", "--rm", "--pull=never"]
where = args.index("/bin/bash")
assert args[where-1] == "fixture@sha256:"+"a"*64
selected = args[where + 1]
assert selected.startswith("/src/")
root = pathlib.Path(os.environ["GITHUB_WORKSPACE"])
source = root / selected.removeprefix("/src/")
sys.exit(subprocess.run(["bash", str(source), *args[where+2:]]).returncode)
""")
        docker.chmod(0o755)
        receipt = root / "native-receipt"
        env = dict(os.environ, PATH=str(bin_dir)+os.pathsep+os.defpath,
                   GITHUB_WORKSPACE=str(root), IMAGE="fixture:stable", ARCH="x86_64",
                   MENRVA_RPM_VERSION="1.2.3", RECEIPT=str(receipt))
        for mode in ("accept", "refuse"):
            result = subprocess.run(["bash", "-c", "\n".join(block)], cwd=root,
                                    env=dict(env, MODE=mode), capture_output=True, text=True)
            assert (result.returncode == 0) == (mode == "accept"), result.stderr
            assert receipt.read_text().strip() == "current-workflow"
        current.unlink()
        receipt.unlink()
        result = subprocess.run(["bash", "-c", "\n".join(block)], cwd=root,
                                env=dict(env, MODE="accept"), capture_output=True, text=True)
        assert result.returncode and not receipt.exists()
        assert old.is_file()
    print("RPM workflow: current native verifier, current refusal, and missing-current failure "
          "passed (stub container, selected harness never invoked).")



def pinned_container_owner():
    """Run exact native blocks against a mutable-tag/immutable-digest mock."""
    for workflow, title in (("linux-arch", "Native makepkg and disposable installation"),
                            ("linux-rpm", "Native package build and disposable installation")):
        text=(ROOT/f".github/workflows/{workflow}.yml").read_text()
        marker=f"      - name: {title}"
        start=text.index("        run: |\n",text.index(marker))+len("        run: |\n")
        lines=[]
        for line in text[start:].splitlines():
            if not line.strip(): lines.append("")
            elif line.startswith("          "): lines.append(line[10:])
            else: break
        block="\n".join(lines)
        with tempfile.TemporaryDirectory() as td:
            base=Path(td)
            for mode in ("steady","retagged","blank","failed","wrong-repository"):
                root=base/mode;root.mkdir()
                for name in ("input","artifacts","bin"):(root/name).mkdir()
                docker=root/"bin/docker"
                docker.write_text("""#!/usr/bin/env python3
import os, pathlib,sys
a=sys.argv[1:]
mode=os.environ["MODE"]; repo=os.environ["REPO"]
if a[0]=="pull": sys.exit(0)
if a[:2]==["image","inspect"]:
    if mode=="failed": sys.exit(7)
    if mode=="blank": sys.exit(0)
    print(("foreign/repo" if mode=="wrong-repository" else repo)+"@sha256:"+"1"*64)
    sys.exit(0)
assert a[:3]==["run","--rm","--pull=never"]
pinned=a[a.index("/bin/bash")-1]
assert pinned==repo+"@sha256:"+"1"*64, (mode,pinned)
# The tag would now resolve to a different digest in the retagged case.
assert os.environ["MOCK_TAG_DIGEST"]==("2"*64 if mode=="retagged" else "1"*64)
pathlib.Path(os.environ["RUN_RECEIPT"]).write_text(pinned)
""")
                docker.chmod(0o755)
                repo="archlinux" if workflow=="linux-arch" else "registry.fedoraproject.org/fedora"
                env=dict(os.environ,PATH=str(root/"bin")+os.pathsep+os.defpath,
                         GITHUB_WORKSPACE=str(root),IMAGE=repo+":44",ARCH="x86_64",
                         MENRVA_ARCH_VERSION="1.2.3",MENRVA_RPM_VERSION="1.2.3",
                         MENRVA_ARCH_INPUT=str(root/"input"),MENRVA_ARCH_ARTIFACTS=str(root/"artifacts"),
                         MENRVA_ARCH_NATIVE_LOG=str(root/"native.log"),MODE=mode,REPO=repo,
                         MOCK_TAG_DIGEST=("2" if mode=="retagged" else "1")*64,
                         RUN_RECEIPT=str(root/"run"))
                result=subprocess.run(["bash","-c",block],env=env,cwd=root,capture_output=True,text=True)
                allowed=mode in ("steady","retagged")
                assert (result.returncode==0)==allowed,(workflow,mode,result.stdout,result.stderr)
                assert (root/"run").exists()==allowed
                receipt=root/"artifacts/container-image.txt"
                assert receipt.exists()==allowed
                if allowed:assert receipt.read_text().strip()==(root/"run").read_text()
    print("Arch and RPM exact native blocks: ten immutable container-reference controls passed.")

if __name__ == "__main__":
    main()
    rpm_native_verifier_owner()
    pinned_container_owner()
