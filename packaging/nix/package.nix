# The desktop app for Nix and NixOS: a release's own .tar.gz (release.json says which; update.sh
# writes it), its libraries found among Nix's instead of in /usr/lib, which NixOS doesn't have.
# What it loads and runs is the .deb's list (packaging/linux/nfpm.yaml).
{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  wrapGAppsHook3,
  curl,
  dbus,
  ffmpeg-headless,
  glib-networking,
  gtk3,
  libGL,
  libsoup_3,
  libx11,
  libxcb,
  libxcursor,
  libxi,
  libxkbcommon,
  poppler-utils,
  pulseaudio,
  vulkan-loader,
  wayland,
  webkitgtk_4_1,
  xdg-utils,
  zenity,
}:
let
  release = lib.importJSON ./release.json;
  inherit (release) version;
  assetStem = release.assetStem or "procraft";
  repository = release.repository or "bearcraft-studios/procraft";
  arch = stdenv.hostPlatform.parsed.cpu.name;
in
assert builtins.elem assetStem [ "procraft" "menrva" ];
assert builtins.match "[A-Za-z0-9][A-Za-z0-9_.-]{0,99}/[A-Za-z0-9][A-Za-z0-9_.-]{0,99}" repository != null;
stdenv.mkDerivation {
  pname = assetStem;
  inherit version;

  src = fetchurl {
    url = "https://github.com/${repository}/releases/download/v${version}/${assetStem}-${version}-linux-${arch}.tar.gz";
    sha256 = release.sha256.${arch} or (throw "${assetStem} has no Linux release for ${arch}");
  };

  nativeBuildInputs = [
    autoPatchelfHook
    wrapGAppsHook3
  ];

  # linked: the app's C runtime, and the web view library's WebKitGTK (a plugin's web panel), with
  # what its pages need for https
  buildInputs = [
    stdenv.cc.cc.lib
    glib-networking
    gtk3
    libsoup_3
    webkitgtk_4_1
  ];

  # loaded while it runs, by name: the window (Wayland or X11), the GPU (Vulkan, or OpenGL where
  # there is none) and the system's file dialogs (D-Bus). On the files' own search path, so the
  # programs the app starts don't get them
  appendRunpaths = [
    (lib.makeLibraryPath [
      dbus
      libGL
      libx11
      libxcb
      libxcursor
      libxi
      libxkbcommon
      vulkan-loader
      wayland
    ])
  ];

  # stripped as released
  dontStrip = true;

  installPhase = ''
    runHook preInstall
    mkdir -p $out
    cp -r bin lib share $out/
    runHook postInstall
  '';

  # run when used: videos, PDFs, sounds, the plugin store's downloads, dialogs and folders opened.
  # After the system's own, which are taken first
  preFixup = ''
    gappsWrapperArgs+=(
      --suffix PATH : ${
        lib.makeBinPath [
          curl
          ffmpeg-headless
          poppler-utils
          pulseaudio
          xdg-utils
          zenity
        ]
      }
    )
  '';

  meta = {
    description = "Painting app with brushes, layers, adjustments, text and animation";
    homepage = "https://github.com/${repository}";
    changelog = "https://github.com/${repository}/releases/tag/v${version}";
    license = with lib.licenses; [
      mit
      asl20
    ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
    platforms = [
      "x86_64-linux"
      "aarch64-linux"
    ];
    mainProgram = assetStem;
  };
}
