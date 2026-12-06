# Core R40 — Push / Pull (volatile frame packet cache)

- Push: Source, Fallback, max_frames=8 (1..512), optional fallback_frame.
- Pull: zero inputs, exact Push name, frame offset (default 1).
- Shared process-memory cache is keyed by the Push dependency subgraph fingerprint, its node ID, frame, render ROI and dimensions. Maximum 256 MiB process-wide.
- Push passes the incoming packet and stores its channels; Pull reads previously evaluated frames or uses Push Fallback if missing. It does not retroactively compute the source on an absent frame.
- The forced fallback frame bypasses the buffer and returns Fallback; no persistent JSON of frame cache.
- Packet channels can include RGBA raster, points, matrices and native curves.
- Temporal recursive evaluations are guarded.
- Manual checks: produce Push frames 1,2,3; Pull frame 3 with offset=1 uses Push frame 2. Inspect fallback for frame 0 or evicted frame.
- Caveat: cache identity is based on producer graph content; identical graphs in the same process can share a buffer. A future session/document identity channel will improve isolation.
- Rust compilation/tests were not run in this packaging environment.
