# Native RPM package candidate
Use a verified release archive built **after** the Menrva private library-path
change. Run on each native architecture with RPM tools installed:
```
python3 packaging/linux/rpm/build.py --version 1.2.3 --arch x86_64 \
  --archive menrva-1.2.3-linux-x86_64.tar.gz --checksums SHA256SUMS.txt --out rpms
```
`--check` validates metadata and payload without compiling or installing.
Before the build, RPM's spec query resolves the exact native distribution release
suffix, and before output publication both binary headers and standard filenames
must match that version, release and architecture, with the recipe's zero
epoch (omitted and explicit zero are equivalent). Unexpected or incomplete pairs
are refused. The main app and optional same-version WebKit adapter are separate packages;
restart Menrva after installing the adapter. The RPM owns neither the historical
`procraft` executable nor its old desktop file. Existing artwork format remains.
The explicit runtime SONAME/file dependencies complement RPM's native automatic
ELF dependency generation. References: [RPM dependency generators](https://rpm.org/docs/6.0.x/manual/dependency_generators.html),
[spec syntax](https://rpm.org/docs/latest/manual/spec.html),
[openSUSE dependency guidance](https://en.opensuse.org/Package_Dependencies).
The source and offline admission fixtures are not native Fedora/openSUSE
qualification; native install/upgrade/remove, actual launch and web panel tests,
distribution macros and dependency closure must be tested on both architectures.
OBS publication and signing remain deferred. No claim of official distro acceptance.

The manual Native Linux RPM qualification workflow uses the selected release tag,
checks exact SHA-256, records the resolved container digest and uses native
x86_64/aarch64 runners. It tests installation, optional library dependency
closure, release version and removal in disposable Fedora and openSUSE
containers. It does not publish a release or contact OBS. Native GUI, tablet,
Vulkan and upgrade tests remain separate; this workflow has not been run.
