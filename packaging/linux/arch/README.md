# Arch Linux binary package candidate
The verified upstream portable release is repackaged with normal makepkg.
`prepare.py` creates an exact-checksum PKGBUILD and source archive in a new
directory; no SKIP hash or AUR submission. Build on a non-root Arch x86_64
machine with appropriate tools, using a release that contains the native
Menrva private webview path support. Stable and ordinary prerelease versions
are admitted, nightly and ambiguous version-order labels are refused; the
native CI additionally checks prerelease ordering through vercmp. Before
installing either package, the workflow checks the complete binary pair's
names, versions, architecture and filenames against the selected release
recipe captured before makepkg. The selected tag still supplies that recipe,
including for older pre-AppStream releases.
The main menrva-bin and optional same-version menrva-webview-bin packages
own modern desktop/MIME integration and preserve the legacy artwork format.
Arch Linux ARM is a separate distribution and remains unqualified.
Sources: [PKGBUILD manual](https://man.archlinux.org/man/PKGBUILD.5),
[Arch package guidelines](https://wiki.archlinux.org/title/Arch_package_guidelines).
Manual native CI checks build, installation, optional library dependency closure
and removal; it is source-ready but has not been run. GUI, GPU, upgrade, AUR
publication, signatures and OBS are not claimed.
