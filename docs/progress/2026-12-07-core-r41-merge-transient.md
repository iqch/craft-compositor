# Craft Compositor CORE-R41 — Merge Transient

## Contract

`NodeOp::Merge` accepts `operation: "transient"` in its existing serialized format. Other operations are unchanged. Transient is a two-input side-effect gate: incoming A is the complete output packet (raster, crop, alpha, named Point/Matrix, curves and any auxiliary channels). Incoming B is evaluated at the requested frame, and its returned packet is discarded immediately without blending into or adding channels to A. Errors from B propagate rather than silently hiding a failed side effect. If B is not connected, the node passes A. A is required.

`Swap A/B`, `Mix` and `Output Format From` do not affect Transient. The source is always physical socket A, even if those previously saved fields contain other values. The node advertises A's output channels and raster dimensions; runtime canvas selection also follows A. No image conversion, copy of pixel contents or curve merge occurs in this mode. B is requested before A; if B is smaller or non-raster, a valid minimal ROI is used when the requested A region is not inside B. B may be evaluated once per requested render tile, as in the general ROI scheduler. The core executor may retain upstream caches independent of Merge; Transient does not store a B packet of its own.

## Validation

Added kernel tests for B evaluation, frame and ROI, transparent packet passthrough including Point and Matrix, and propagation of B failures. Added Viewer path tests for differing A/B dimensions and a Push on B followed by Pull of the cached previous frame. Verified static source consistency only: Cargo/rustc and GUI runtime were unavailable in this environment. Run `cargo check --workspace --all-targets --jobs 8`, `cargo test --workspace --jobs 8` before publication.
