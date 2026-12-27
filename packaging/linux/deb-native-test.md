# Manual native Debian removal and purge qualification

Use a disposable Debian or Ubuntu container on the package's **native**
architecture. The published .deb and its exact SHA256SUMS.txt must already
be available. Do not run this on your normal workstation, use a reused
container, or bind the host's system or home directories into the container.
It changes the container's package database and installs dependencies.

Example on an x86_64 host (replace the paths and selected version; output
subdirectory `deb` must not exist):

```sh
docker run --rm \
  --mount "type=bind,src=$PWD,dst=/src,readonly" \
  --mount "type=bind,src=$INPUT,dst=/input,readonly" \
  --mount "type=bind,src=$OUTPUT,dst=/out" \
  debian:13-slim /bin/sh -ec '
    apt-get update
    apt-get install -y --no-install-recommends python3
    bash /src/packaging/linux/deb-native-test.sh --disposable-container \
      1.2.3 x86_64 /input/menrva-1.2.3-linux-x86_64.deb /input/SHA256SUMS.txt /out/deb
  '
```

For ARM64 use a native aarch64 host, `aarch64` and the corresponding asset.
The script verifies filename, checksum, exact Debian header and native
architecture before installing, then checks the stable `procraft` package
identity, both command names' release identity, package file ownership,
removal and purge. It seeds distinct synthetic ordinary user files and
unowned files inside shared installation directories; their SHA-256,
inode, mode, ownership, length and modification time must remain unchanged
after install, remove and purge. The test retains the exact input identity,
package-owned paths and per-stage foreign-file receipts in the fresh output
directory. Only a completely passing run writes `qualification.txt`.

This does not authenticate a release beyond the selected checksum manifest,
qualify a GUI/GPU/tablet device, or test an upgrade. The normal release and
CI workflows are unchanged; run the test manually in a disposable container.
