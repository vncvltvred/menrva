# Installed plugin callback ownership

This module is a worker-bound continuation of the inspector's actual weak
registered menu receipt, not a second plugin command catalogue or executor. It
does not create a plugin, enable one, resolve a command name, or obtain a
platform capability. Manifest actions and registered menu rows whose target
registration is zero (application commands or missing targets) stay on their
respective dedicated ownership routes. In particular, a catalogue source is
not a trust proof.

## Integration contract

1. On the current studio document, present the inventory from the exact
   existing manager. The inspector's existing one-shot Gate, Capture and
   BoundReceipt provide the original menu and command registration; do not
   duplicate a callback or reconstruct it from a label.
2. Bind that receipt to the reviewed document Stamp via Invocation. The
   compile-time Send condition is asserted for the original object in a
   core-enabled build. The actual worker admission stays non-Send.
3. The DocumentWorker's dedicated action route must obtain its own current
   CanvasSession and attached Plugins manager, not frame_source(); that
   weak accessor is renderer-only. The core attaches the manager via
   CanvasSession::use_plugins; do not attach a new manager on click. Worker
   setup/teardown and manager mutation must be serialized with this route.
   The current DocumentSession has no dedicated plugin action route or
   manager attachment; this module does not invent those.
4. Use the precisely current worker Snapshot. Current stamp and owner, active
   phase, settled input, no editor/export/error, exact weak identities,
   restriction and safe-mode checks are required. The actual platform host
   must affirm it owns the callback lifecycle. The core exposes the original
   weak receipt and performs its own exact current artwork/host/registry
   checks; it does not expose public plugin-idle or completion proof.
5. Call only run_owned_menu_action with the original receipt. A true bool
   means accepted for queueing, not applied (the plugin might defer work or
   stop). The Pending barrier is installed before dispatch. Combine
   Admission::work with the worker host's own HostWork for close, save,
   replacement, and subsequent actions. Never replay a queue-accepted action.
   Only a genuine terminal witness for the exact Pending may clear it; no
   false completion from a redraw, queue boolean, timer, or generation change.

The current experimental bridge has no qualified plugin lifecycle host.
Host::qualify and Host::restricted_qualified default to refusal;
Host::completed defaults false. Thus no installed plugin action is ready in
that bridge today. A real platform integration must establish exact restricted
source **and target** qualification plus lifecycle completion before exposing
this route. A plugin registry generation bracket is not an atomic global
execution lock. Runtime stop/reregistration are still checked by the core.

The source-declaration fixture exercises the real inspector model/gate and
candidate worker module against a deliberately inert core signature/test
boundary with call counts. It proves representative admission/refusal and
pending-barrier behavior; it does not run an installed plugin or prove native
core compilation. A real core-enabled compile must still satisfy the Send
constraint above, and runtime lifecycle tests are required before enabling any
host. No external plugin file, installation, network, or user artwork belongs
to this experiment.
