# CORE-R78

Pan and Transform attach composable 3x3 spatial metadata to selected channels and individual curves. Raw samples and coordinates remain unchanged. Identity is implicit. Graph rendering does not consume these matrices yet. Three basis points define an affine map. Existing Pan filtering is removed from the evaluation path.

Validation: source checks and independent numerical checks only; Rust and Windows tests not executed.
