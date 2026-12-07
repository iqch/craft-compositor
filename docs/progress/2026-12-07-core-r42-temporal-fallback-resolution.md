# Craft Compositor CORE-R42 — Temporal feedback image size

## Problem

When Pull refers to a Push whose Source depends on that Pull (a frame-delayed feedback graph), previous size resolution detected the logical loop and silently replaced the output dimensions with project dimensions. The actual fallback may have completely different dimensions. The supplied graph has project resolution 640×360, with a Ramp fallback and Vector Field configured at 1920×1080. At frame 2, Pull reads frame 1 and that frame is explicitly assigned to Fallback.

## Change

- Push output sizing checks its forced fallback frame and chooses Fallback dimensions for that frame.
- Pull output sizing tries the producing Push and uses its Fallback dimensions if the source resolution leads through a temporal feedback cycle. Non-cycle errors are preserved rather than silently hidden.
- A missing Push still yields the project-resolution transparent output; a cycle without Fallback uses project resolution as the transparent default.
- No render/cached pixel format, graph JSON or public data types change.

## Verification

- Added size tests for `Pull → Invert → Push` feedback with Fallback canvas 192×108 and a project canvas of 64×36, including a forced Fallback frame.
- Added Core Runtime render test through `Merge Transient → Viewer` to assert pixels and full-size output.
- Static review only: Rust/Cargo was unavailable; compilation and tests must be run in the operator's checkout.
- Intended source application: CORE-R42 over CORE-R41, update dependent Git revision, then ComposeCraft CC-R123 over CC-R122.

## Known limits

Push Source and Fallback should have matching canvas dimensions for consistent temporal buffers. For differently sized sources use an explicit Fit/resize operation. The global memory cache remains process-local, and temporal frames not yet computed still read Fallback.
