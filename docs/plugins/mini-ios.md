# Menrva Mini for iPhone: plugin integration

Mini uses the same existing v1/v2 plugin store, Wasm ABI, app identifier, Restricted mode,
per-plugin network switch, import warning and folder-grant model as iPad. Plugin code and IDs
are not changed to make a phone UI. The normal iPad panel layout is retained.

On iPhone, native plugin row panels use a bounded bottom card with half/expanded room.
Multi-item rows scroll without renumbering plugin choices. A ring stays a ring when its touch
targets fit; otherwise its same row/index actions become a scrollable card. Drawn panels
reuse the existing native painter and send actual content size in points; web panels reuse
the existing isolated WKWebView policy and bridge. Plugin colour controls use the existing
plugin colour owner, distinct from the canvas brush.

Mini also supports the native Files chooser, selected Photos chooser, and the system
save-a-copy chooser for a plugin-owned file. No library-wide Photos permission, arbitrary
folder write, automatic upload, or silent pasteboard access is added. Clipboard pickup
remains unsupported pending an explicit system paste control. For mobile resource custody,
picks are bounded to 64 files and 1 GiB total; the app refuses a requested decoded image side
above 4096 pixels (the ordinary reference-picture plugin requests 2048), and refuses decoded source metadata exceeding 120 million pixels. A sampled photo is
upright PNG in sRGB, with its original dimensions reported, and no large undecodable image
is silently passed through because sampling failed. Unsupported/cancelled/read failures are
reported through the existing request contract; the ordinary iPad's unsupported file pick/save
status is unchanged.

## Native qualification

The iPhone test target must run PocketPluginTests and PocketPluginFileTests. These are
source fixtures until run on a real Apple toolchain. In addition, verify on a physical iPhone:

- Import an existing v1 plugin through the actual warning; disable/enable Restricted mode
  only through its original confirmation. Open each of the v1/v2 row/colour/brush/key/ring
  panels; verify every original index dispatches once, and underlying document/brush edits
  only occur through the plugin's original action. Try a dense three-ring panel, a short
  landscape safe region, sideways scrolling, and explicit Done.
- Open a v2 drawn panel, rotate, then drag and cancel: plugin observes bounds, down/move/up
  or cancel, not canvas strokes. Open a web panel in the same session, check local asset,
  policy-blocked remote navigation, and the existing post bridge. Close each without changing
  the document outside the plugin's own effects.
- On Mini, use the actual reference-picture plugin to choose a 50MP portrait photo via
  Photos and Files; confirm upright bounded sRGB data, original dimensions, and temp cleanup.
  Test cancellation, competing picker requests, malformed/oversized selections and a
  successful save plus a cancellation, preserving the original plugin-owned file.
- Test denied/removed folder access and existing network allow/deny. The phone must never
  bypass the plugin permission model. Re-run iPad's existing plugin UI and import flow.
